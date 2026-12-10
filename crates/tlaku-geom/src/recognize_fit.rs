//! Ajustes numéricos de [`crate::recognize`]: recta, círculo, elipse, rectángulo girado y polígono
//! sobre una nube de puntos ya normalizada (caja de diagonal 1, centrada en el origen).
//!
//! Código propio (sala limpia): el círculo parte del ajuste algebraico de Kasa; la elipse, del
//! ajuste directo de Halíř y Flusser (con un respaldo por momentos); el rectángulo, del rectángulo
//! de área mínima de la envolvente convexa; el polígono, de una simplificación voraz tipo
//! Douglas-Peucker. Los tres últimos se refinan con Levenberg-Marquardt sobre la **distancia
//! geométrica con signo** a la forma, de modo que los errores de todas las candidatas son
//! comparables entre sí. Nada entra en pánico: todo lo que puede degenerar devuelve `None`.

// `!(x > c)` es a propósito: un NaN también debe contar como «no pasa».
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::hull::convex_hull;
use tlaku_core::Point;

pub(crate) type P = [f64; 2];

// ---------------------------------------------------------------------------
// Álgebra pequeña
// ---------------------------------------------------------------------------

type M3 = [[f64; 3]; 3];

/// Resuelve `a x = b` por eliminación gaussiana con pivoteo parcial.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[piv][c].abs() <= 1e-14 || !a[piv][c].is_finite() {
            return None;
        }
        a.swap(c, piv);
        b.swap(c, piv);
        let pivot_row = a[c].clone();
        for r in c + 1..n {
            let f = a[r][c] / pivot_row[c];
            for (v, p) in a[r].iter_mut().zip(&pivot_row).skip(c) {
                *v -= f * p;
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|k| a[r][k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

fn mul3(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for (i, row) in o.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

fn transpose3(a: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for (i, row) in o.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = a[j][i];
        }
    }
    o
}

fn det3(a: &M3) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

fn inv3(a: &M3) -> Option<M3> {
    let d = det3(a);
    if !d.is_finite() || d.abs() < 1e-18 {
        return None;
    }
    let c =
        |r0: usize, r1: usize, c0: usize, c1: usize| a[r0][c0] * a[r1][c1] - a[r0][c1] * a[r1][c0];
    let adj = [
        [c(1, 2, 1, 2), -c(0, 2, 1, 2), c(0, 1, 1, 2)],
        [-c(1, 2, 0, 2), c(0, 2, 0, 2), -c(0, 1, 0, 2)],
        [c(1, 2, 0, 1), -c(0, 2, 0, 1), c(0, 1, 0, 1)],
    ];
    let mut o = adj;
    for row in o.iter_mut() {
        for v in row.iter_mut() {
            *v /= d;
        }
    }
    Some(o)
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Raíces reales de `t³ + a2 t² + a1 t + a0` (1 o 3), pulidas con Newton.
fn cubic_real_roots(a2: f64, a1: f64, a0: f64) -> Vec<f64> {
    let p = a1 - a2 * a2 / 3.0;
    let q = 2.0 * a2 * a2 * a2 / 27.0 - a2 * a1 / 3.0 + a0;
    let disc = (q / 2.0).powi(2) + (p / 3.0).powi(3);
    let mut ts: Vec<f64> = Vec::new();
    if disc > 0.0 {
        let s = disc.sqrt();
        ts.push((-q / 2.0 + s).cbrt() + (-q / 2.0 - s).cbrt());
    } else if p == 0.0 {
        ts.push((-q).cbrt());
    } else {
        let r = 2.0 * (-p / 3.0).sqrt();
        let arg = (3.0 * q / (2.0 * p) * (-3.0 / p).sqrt()).clamp(-1.0, 1.0);
        let phi = arg.acos() / 3.0;
        for k in 0..3 {
            ts.push(r * (phi - 2.0 * std::f64::consts::PI * k as f64 / 3.0).cos());
        }
    }
    let f = |t: f64| ((t + a2) * t + a1) * t + a0;
    let df = |t: f64| (3.0 * t + 2.0 * a2) * t + a1;
    ts.into_iter()
        .map(|mut t| {
            for _ in 0..3 {
                let d = df(t);
                if d.abs() > 1e-300 {
                    let n = t - f(t) / d;
                    if n.is_finite() {
                        t = n;
                    }
                }
            }
            t - a2 / 3.0
        })
        .filter(|t| t.is_finite())
        .collect()
}

// ---------------------------------------------------------------------------
// Levenberg-Marquardt con jacobiano numérico
// ---------------------------------------------------------------------------

/// Minimiza la suma de cuadrados de `resid(params, salida)`. Si algo se vuelve no finito se queda
/// con el mejor punto visto.
pub(crate) fn levenberg_marquardt(
    start: Vec<f64>,
    resid: &dyn Fn(&[f64], &mut Vec<f64>),
    iters: usize,
) -> Vec<f64> {
    const H: f64 = 1e-6;
    let n = start.len();
    let mut p = start;
    let mut r = Vec::new();
    resid(&p, &mut r);
    let mut cost: f64 = r.iter().map(|v| v * v).sum();
    if !cost.is_finite() || r.is_empty() {
        return p;
    }
    let m = r.len();
    let mut lambda = 1e-3;
    let mut jac = vec![0.0; m * n];
    let mut tmp = Vec::new();
    for _ in 0..iters {
        for j in 0..n {
            let mut q = p.clone();
            q[j] += H;
            resid(&q, &mut tmp);
            if tmp.len() != m {
                return p;
            }
            for i in 0..m {
                jac[i * n + j] = (tmp[i] - r[i]) / H;
            }
        }
        let mut jtj = vec![vec![0.0; n]; n];
        let mut jtr = vec![0.0; n];
        for i in 0..m {
            for a in 0..n {
                let ja = jac[i * n + a];
                jtr[a] += ja * r[i];
                for b in 0..n {
                    jtj[a][b] += ja * jac[i * n + b];
                }
            }
        }
        let mut accepted = false;
        for _ in 0..12 {
            let mut a = jtj.clone();
            for (k, row) in a.iter_mut().enumerate() {
                row[k] += lambda * (jtj[k][k] + 1e-9);
            }
            let rhs: Vec<f64> = jtr.iter().map(|v| -v).collect();
            if let Some(delta) = solve(a, rhs) {
                let q: Vec<f64> = p.iter().zip(&delta).map(|(a, d)| a + d).collect();
                resid(&q, &mut tmp);
                let c: f64 = tmp.iter().map(|v| v * v).sum();
                if c.is_finite() && c < cost {
                    let gain = cost - c;
                    p = q;
                    std::mem::swap(&mut r, &mut tmp);
                    cost = c;
                    lambda = (lambda / 3.0).max(1e-10);
                    accepted = true;
                    if gain < 1e-14 * (1.0 + cost) {
                        return p;
                    }
                    break;
                }
            }
            lambda *= 4.0;
        }
        if !accepted {
            break;
        }
    }
    p
}

fn rms(res: &[f64]) -> f64 {
    if res.is_empty() {
        return f64::INFINITY;
    }
    (res.iter().map(|v| v * v).sum::<f64>() / res.len() as f64).sqrt()
}

// ---------------------------------------------------------------------------
// Recta
// ---------------------------------------------------------------------------

pub(crate) struct LineFit {
    pub a: P,
    pub b: P,
    pub rms: f64,
}

/// Recta por mínimos cuadrados totales (PCA). Los extremos son las proyecciones extremas.
pub(crate) fn fit_line(pts: &[P]) -> Option<LineFit> {
    let n = pts.len() as f64;
    let (mx, my) = (
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    let th = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (c, s) = (th.cos(), th.sin());
    let (mut lo, mut hi, mut sq) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
    for p in pts {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        let t = dx * c + dy * s;
        let d = -dx * s + dy * c;
        lo = lo.min(t);
        hi = hi.max(t);
        sq += d * d;
    }
    if !(hi - lo > 1e-9) {
        return None;
    }
    let err = (sq / n).sqrt();
    Some(LineFit {
        a: [mx + lo * c, my + lo * s],
        b: [mx + hi * c, my + hi * s],
        rms: err,
    })
}

// ---------------------------------------------------------------------------
// Círculo
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub(crate) struct CircleFit {
    pub c: P,
    pub r: f64,
    pub rms: f64,
}

fn circle_resid(pts: &[P]) -> impl Fn(&[f64], &mut Vec<f64>) + '_ {
    move |q: &[f64], out: &mut Vec<f64>| {
        out.clear();
        out.extend(
            pts.iter()
                .map(|p| (p[0] - q[0]).hypot(p[1] - q[1]) - q[2].abs()),
        );
    }
}

/// Kasa (mínimos cuadrados algebraicos) y refinado de Gauss-Newton sobre la distancia.
pub(crate) fn fit_circle(pts: &[P]) -> Option<CircleFit> {
    let n = pts.len() as f64;
    let (mx, my) = (
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut sz = 0.0;
    for p in pts {
        let (x, y) = (p[0] - mx, p[1] - my);
        let z = x * x + y * y;
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
        sxz += x * z;
        syz += y * z;
        sz += z;
    }
    // Con los datos centrados, Σx = Σy = 0 y las ecuaciones normales se reducen a un 2x2.
    let sol = solve(vec![vec![sxx, sxy], vec![sxy, syy]], vec![-sxz, -syz])?;
    let (cx, cy) = (-sol[0] / 2.0, -sol[1] / 2.0);
    let f = -sz / n;
    let r2 = cx * cx + cy * cy - f;
    if !(r2 > 1e-18) {
        return None;
    }
    let start = vec![mx + cx, my + cy, r2.sqrt()];
    let resid = circle_resid(pts);
    let q = levenberg_marquardt(start, &resid, 30);
    let mut res = Vec::new();
    resid(&q, &mut res);
    let r = q[2].abs();
    (r > 1e-9 && q.iter().all(|v| v.is_finite())).then(|| CircleFit {
        c: [q[0], q[1]],
        r,
        rms: rms(&res),
    })
}

// ---------------------------------------------------------------------------
// Elipse
// ---------------------------------------------------------------------------

pub(crate) struct EllipseFit {
    pub c: P,
    /// Semieje mayor.
    pub rx: f64,
    /// Semieje menor.
    pub ry: f64,
    /// Giro del eje mayor, radianes en [0, π).
    pub theta: f64,
    pub rms: f64,
}

/// Distancia de `(u, v)` al borde de la elipse de semiejes `a` y `b` (bisección sobre la raíz de
/// la ecuación de los multiplicadores, trabajando en el primer cuadrante).
pub(crate) fn ellipse_distance(a: f64, b: f64, u: f64, v: f64) -> f64 {
    let (mut e0, mut e1, mut y0, mut y1) = (a.abs(), b.abs(), u.abs(), v.abs());
    if e0 < e1 {
        std::mem::swap(&mut e0, &mut e1);
        std::mem::swap(&mut y0, &mut y1);
    }
    if y1 > 0.0 {
        if y0 > 0.0 {
            let (z0, z1) = (y0 / e0, y1 / e1);
            let g = z0 * z0 + z1 * z1 - 1.0;
            if g == 0.0 {
                return 0.0;
            }
            let r0 = (e0 / e1).powi(2);
            let n0 = r0 * z0;
            let mut s0 = z1 - 1.0;
            let mut s1 = if g < 0.0 { 0.0 } else { n0.hypot(z1) - 1.0 };
            let mut s = 0.0;
            for _ in 0..200 {
                s = (s0 + s1) / 2.0;
                if s == s0 || s == s1 {
                    break;
                }
                let (q0, q1) = (n0 / (s + r0), z1 / (s + 1.0));
                let gg = q0 * q0 + q1 * q1 - 1.0;
                if gg > 0.0 {
                    s0 = s;
                } else if gg < 0.0 {
                    s1 = s;
                } else {
                    break;
                }
            }
            let (x0, x1) = (r0 * y0 / (s + r0), y1 / (s + 1.0));
            (x0 - y0).hypot(x1 - y1)
        } else {
            (y1 - e1).abs()
        }
    } else {
        let numer0 = e0 * y0;
        let denom0 = e0 * e0 - e1 * e1;
        if numer0 < denom0 {
            let xde0 = numer0 / denom0;
            let x0 = e0 * xde0;
            let x1 = e1 * (1.0 - xde0 * xde0).max(0.0).sqrt();
            (x0 - y0).hypot(x1)
        } else {
            (y0 - e0).abs()
        }
    }
}

fn ellipse_resid(pts: &[P]) -> impl Fn(&[f64], &mut Vec<f64>) + '_ {
    move |q: &[f64], out: &mut Vec<f64>| {
        let (a, b) = (q[2].abs().max(1e-9), q[3].abs().max(1e-9));
        let (c, s) = (q[4].cos(), q[4].sin());
        out.clear();
        out.extend(pts.iter().map(|p| {
            let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
            let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
            let d = ellipse_distance(a, b, u, v);
            if (u / a).powi(2) + (v / b).powi(2) < 1.0 {
                -d
            } else {
                d
            }
        }));
    }
}

/// Ajuste directo de Halíř-Flusser: los coeficientes del cónico `[A, B, C, D, E, F]`.
fn ellipse_conic_direct(pts: &[P]) -> Option<[f64; 6]> {
    let (mut s1, mut s2, mut s3) = ([[0.0; 3]; 3], [[0.0; 3]; 3], [[0.0; 3]; 3]);
    for p in pts {
        let (x, y) = (p[0], p[1]);
        let d1 = [x * x, x * y, y * y];
        let d2 = [x, y, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                s1[i][j] += d1[i] * d1[j];
                s2[i][j] += d1[i] * d2[j];
                s3[i][j] += d2[i] * d2[j];
            }
        }
    }
    let t = {
        let m = mul3(&inv3(&s3)?, &transpose3(&s2));
        m.map(|row| row.map(|v| -v))
    };
    let st = mul3(&s2, &t);
    let mut m0 = s1;
    for i in 0..3 {
        for j in 0..3 {
            m0[i][j] += st[i][j];
        }
    }
    // C1⁻¹ · M0 con C1 = [[0,0,2],[0,-1,0],[2,0,0]].
    let m = [
        [m0[2][0] / 2.0, m0[2][1] / 2.0, m0[2][2] / 2.0],
        [-m0[1][0], -m0[1][1], -m0[1][2]],
        [m0[0][0] / 2.0, m0[0][1] / 2.0, m0[0][2] / 2.0],
    ];
    let tr = m[0][0] + m[1][1] + m[2][2];
    let minors = (m[0][0] * m[1][1] - m[0][1] * m[1][0])
        + (m[0][0] * m[2][2] - m[0][2] * m[2][0])
        + (m[1][1] * m[2][2] - m[1][2] * m[2][1]);
    let roots = cubic_real_roots(-tr, minors, -det3(&m));
    let mut best: Option<([f64; 3], f64)> = None;
    for lam in roots {
        let rows = [
            [m[0][0] - lam, m[0][1], m[0][2]],
            [m[1][0], m[1][1] - lam, m[1][2]],
            [m[2][0], m[2][1], m[2][2] - lam],
        ];
        let cands = [
            cross3(rows[0], rows[1]),
            cross3(rows[0], rows[2]),
            cross3(rows[1], rows[2]),
        ];
        let Some(v) = cands
            .into_iter()
            .max_by(|a, b| norm3(*a).total_cmp(&norm3(*b)))
        else {
            continue;
        };
        let len = norm3(v);
        if !(len > 1e-300) {
            continue;
        }
        let a1 = [v[0] / len, v[1] / len, v[2] / len];
        let cond = 4.0 * a1[0] * a1[2] - a1[1] * a1[1];
        if cond > 0.0 && best.is_none_or(|(_, c)| cond > c) {
            best = Some((a1, cond));
        }
    }
    let (a1, _) = best?;
    let a2 = [
        t[0][0] * a1[0] + t[0][1] * a1[1] + t[0][2] * a1[2],
        t[1][0] * a1[0] + t[1][1] * a1[1] + t[1][2] * a1[2],
        t[2][0] * a1[0] + t[2][1] * a1[1] + t[2][2] * a1[2],
    ];
    Some([a1[0], a1[1], a1[2], a2[0], a2[1], a2[2]])
}

/// Del cónico a `(cx, cy, a, b, θ)`, solo si es una elipse real.
fn conic_to_ellipse(k: [f64; 6]) -> Option<[f64; 5]> {
    let [a, b, c, d, e, f] = k;
    let det = 4.0 * a * c - b * b;
    if !(det > 1e-12) {
        return None;
    }
    let cx = (b * e - 2.0 * c * d) / det;
    let cy = (b * d - 2.0 * a * e) / det;
    let f0 = f + 0.5 * (d * cx + e * cy);
    let th = 0.5 * b.atan2(a - c);
    let (cs, sn) = (th.cos(), th.sin());
    let lu = a * cs * cs + b * cs * sn + c * sn * sn;
    let lv = a * sn * sn - b * cs * sn + c * cs * cs;
    let (ru2, rv2) = (-f0 / lu, -f0 / lv);
    (ru2 > 1e-18 && rv2 > 1e-18 && cx.is_finite() && cy.is_finite())
        .then(|| [cx, cy, ru2.sqrt(), rv2.sqrt(), th])
}

/// Respaldo: elipse con los momentos de segundo orden de los puntos.
fn ellipse_by_moments(pts: &[P]) -> Option<[f64; 5]> {
    let n = pts.len() as f64;
    let (mx, my) = (
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        sxx += dx * dx / n;
        sxy += dx * dy / n;
        syy += dy * dy / n;
    }
    let th = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (c, s) = (th.cos(), th.sin());
    let l1 = sxx * c * c + 2.0 * sxy * c * s + syy * s * s;
    let l2 = sxx * s * s - 2.0 * sxy * c * s + syy * c * c;
    (l1 > 1e-18 && l2 > 1e-18).then(|| [mx, my, (2.0 * l1).sqrt(), (2.0 * l2).sqrt(), th])
}

/// Ajusta una elipse (Halíř-Flusser, o momentos si falla) y la refina sobre la distancia.
pub(crate) fn fit_ellipse(pts: &[P]) -> Option<EllipseFit> {
    let init = ellipse_conic_direct(pts)
        .and_then(conic_to_ellipse)
        .filter(|e| e.iter().all(|v| v.is_finite()))
        .or_else(|| ellipse_by_moments(pts))?;
    let resid = ellipse_resid(pts);
    let q = levenberg_marquardt(init.to_vec(), &resid, 40);
    let mut res = Vec::new();
    resid(&q, &mut res);
    if !q.iter().all(|v| v.is_finite()) {
        return None;
    }
    let (mut rx, mut ry, mut th) = (q[2].abs(), q[3].abs(), q[4]);
    if ry > rx {
        std::mem::swap(&mut rx, &mut ry);
        th += std::f64::consts::FRAC_PI_2;
    }
    (ry > 1e-9).then(|| EllipseFit {
        c: [q[0], q[1]],
        rx,
        ry,
        theta: th.rem_euclid(std::f64::consts::PI),
        rms: rms(&res),
    })
}

// ---------------------------------------------------------------------------
// Rectángulo girado
// ---------------------------------------------------------------------------

pub(crate) struct RectFit {
    pub c: P,
    /// Semilados a lo largo del eje local x (giro `theta`) y del y.
    pub hw: f64,
    pub hh: f64,
    /// Giro en radianes, en [0, π/2).
    pub theta: f64,
    /// Error del rectángulo ya enderezado (el que se informa).
    pub rms: f64,
    /// Error del rectángulo antes de enderezarlo (el que se usa para elegir entre candidatas).
    pub free_rms: f64,
}

fn rect_resid(pts: &[P], fixed_theta: Option<f64>) -> impl Fn(&[f64], &mut Vec<f64>) + '_ {
    move |q: &[f64], out: &mut Vec<f64>| {
        let th = fixed_theta.unwrap_or(q[4]);
        let (hw, hh) = (q[2].abs(), q[3].abs());
        let (c, s) = (th.cos(), th.sin());
        out.clear();
        out.extend(pts.iter().map(|p| {
            let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
            let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
            let (ex, ey) = (u.abs() - hw, v.abs() - hh);
            if ex > 0.0 || ey > 0.0 {
                ex.max(0.0).hypot(ey.max(0.0))
            } else {
                ex.max(ey)
            }
        }));
    }
}

/// Rectángulo de área mínima de la envolvente convexa: `(cx, cy, hw, hh, θ)`.
fn min_area_rect(pts: &[P]) -> Option<[f64; 5]> {
    let cloud: Vec<Point> = pts.iter().map(|p| Point::new(p[0], p[1])).collect();
    let hull = convex_hull(&cloud);
    let n = hull.len();
    if n < 3 {
        return None;
    }
    let mut best: Option<(f64, [f64; 5])> = None;
    for i in 0..n {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        let len = a.dist(b);
        if !(len > 1e-12) {
            continue;
        }
        let (c, s) = ((b.x - a.x) / len, (b.y - a.y) / len);
        let (mut u0, mut u1, mut v0, mut v1) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for h in &hull {
            let u = h.x * c + h.y * s;
            let v = -h.x * s + h.y * c;
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        let area = (u1 - u0) * (v1 - v0);
        if best.is_none_or(|(a0, _)| area < a0) {
            let (mu, mv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            let (cx, cy) = (mu * c - mv * s, mu * s + mv * c);
            best = Some((area, [cx, cy, (u1 - u0) / 2.0, (v1 - v0) / 2.0, s.atan2(c)]));
        }
    }
    best.map(|(_, r)| r)
}

/// Ajusta un rectángulo girado y lo endereza si queda a menos de `snap_deg` de un múltiplo de 90°.
/// El giro sale en [0, 90°) y `hw`/`hh` son los semilados a lo largo de ese eje y del perpendicular
/// (por eso `hw` puede ser menor que `hh`).
pub(crate) fn fit_rect(pts: &[P], snap_deg: f64) -> Option<RectFit> {
    let init = min_area_rect(pts)?;
    let resid = rect_resid(pts, None);
    let q = levenberg_marquardt(init.to_vec(), &resid, 40);
    if !q.iter().all(|v| v.is_finite()) {
        return None;
    }
    let half_pi = std::f64::consts::FRAC_PI_2;
    let (mut hw, mut hh) = (q[2].abs(), q[3].abs());
    let mut th = q[4].rem_euclid(std::f64::consts::PI);
    if th >= half_pi {
        th -= half_pi;
        std::mem::swap(&mut hw, &mut hh);
    }
    let snap = snap_deg.to_radians();
    let mut center = [q[0], q[1]];
    let mut free = Vec::new();
    resid(&q, &mut free);
    let free_rms = rms(&free);
    if th < snap || th > half_pi - snap {
        if th > half_pi - snap {
            std::mem::swap(&mut hw, &mut hh);
        }
        th = 0.0;
        let fixed = rect_resid(pts, Some(0.0));
        let s = levenberg_marquardt(vec![center[0], center[1], hw, hh, 0.0], &fixed, 30);
        if s.iter().all(|v| v.is_finite()) {
            center = [s[0], s[1]];
            hw = s[2].abs();
            hh = s[3].abs();
        }
    }
    let mut res = Vec::new();
    rect_resid(pts, Some(th))(&[center[0], center[1], hw, hh, th], &mut res);
    (hw.min(hh) > 1e-9).then(|| RectFit {
        c: center,
        hw,
        hh,
        theta: th,
        rms: rms(&res),
        free_rms,
    })
}

// ---------------------------------------------------------------------------
// Polígono
// ---------------------------------------------------------------------------

pub(crate) struct PolyFit {
    pub verts: Vec<P>,
    pub rms: f64,
}

pub(crate) fn point_segment_distance(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Distancia con signo (negativa dentro) de `p` al contorno del polígono cerrado `v`.
fn poly_signed_distance(p: P, v: &[P]) -> f64 {
    let n = v.len();
    let mut d = f64::INFINITY;
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (v[i], v[(i + 1) % n]);
        d = d.min(point_segment_distance(p, a, b));
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}

fn orient(a: P, b: P, c: P) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// ¿Algún par de aristas no contiguas se cruza?
fn self_intersects(v: &[P]) -> bool {
    let n = v.len();
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (a, b, c, d) = (v[i], v[(i + 1) % n], v[j], v[(j + 1) % n]);
            let (d1, d2, d3, d4) = (
                orient(a, b, c),
                orient(a, b, d),
                orient(c, d, a),
                orient(c, d, b),
            );
            if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
                return true;
            }
        }
    }
    false
}

/// Conjuntos de índices del anillo `ring` para 3..=`kmax` vértices (simplificación voraz: se
/// parte de los dos puntos más separados y se agrega siempre el punto más lejano de su cuerda).
fn greedy_vertices(ring: &[P], kmax: usize) -> Vec<Vec<usize>> {
    let n = ring.len();
    if n < kmax + 1 {
        return Vec::new();
    }
    let (cx, cy) = (
        ring.iter().map(|p| p[0]).sum::<f64>() / n as f64,
        ring.iter().map(|p| p[1]).sum::<f64>() / n as f64,
    );
    let far = |from: P| {
        (0..n)
            .max_by(|&i, &j| {
                (ring[i][0] - from[0])
                    .hypot(ring[i][1] - from[1])
                    .total_cmp(&(ring[j][0] - from[0]).hypot(ring[j][1] - from[1]))
            })
            .unwrap_or(0)
    };
    let a = far([cx, cy]);
    let b = far(ring[a]);
    if a == b {
        return Vec::new();
    }
    let mut idx = vec![a, b];
    idx.sort_unstable();
    let mut out = Vec::new();
    while idx.len() < kmax {
        let mut best: Option<(f64, usize)> = None;
        for w in 0..idx.len() {
            let (i0, i1) = (idx[w], idx[(w + 1) % idx.len()]);
            let span = (i1 + n - i0) % n;
            for s in 1..span {
                let k = (i0 + s) % n;
                let d = point_segment_distance(ring[k], ring[i0], ring[i1]);
                if best.is_none_or(|(bd, _)| d > bd) {
                    best = Some((d, k));
                }
            }
        }
        let Some((_, k)) = best else { break };
        idx.push(k);
        idx.sort_unstable();
        if idx.len() >= 3 {
            out.push(idx.clone());
        }
    }
    out
}

/// Candidatos de polígono con 3 a `kmax` vértices (los que no son válidos se omiten), cada uno
/// refinado sobre la distancia. Devuelve `(k, ajuste)`, antihorarios.
pub(crate) fn fit_polygons(ring: &[P], kmax: usize) -> Vec<(usize, PolyFit)> {
    const MIN_EDGE: f64 = 0.03;
    let mut out = Vec::new();
    for idx in greedy_vertices(ring, kmax) {
        let start: Vec<f64> = idx.iter().flat_map(|&i| ring[i]).collect();
        let resid = |q: &[f64], o: &mut Vec<f64>| {
            let v: Vec<P> = q.chunks(2).map(|c| [c[0], c[1]]).collect();
            o.clear();
            o.extend(ring.iter().map(|&p| poly_signed_distance(p, &v)));
        };
        let q = levenberg_marquardt(start, &resid, 30);
        if !q.iter().all(|v| v.is_finite()) {
            continue;
        }
        let mut verts: Vec<P> = q.chunks(2).map(|c| [c[0], c[1]]).collect();
        let k = verts.len();
        let short = (0..k).any(|i| {
            let (a, b) = (verts[i], verts[(i + 1) % k]);
            (a[0] - b[0]).hypot(a[1] - b[1]) < MIN_EDGE
        });
        if short || self_intersects(&verts) {
            continue;
        }
        let mut res = Vec::new();
        resid(&q, &mut res);
        let area: f64 = (0..k)
            .map(|i| {
                let (a, b) = (verts[i], verts[(i + 1) % k]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        if area < 0.0 {
            verts.reverse();
        }
        out.push((
            k,
            PolyFit {
                verts,
                rms: rms(&res),
            },
        ));
    }
    out
}
