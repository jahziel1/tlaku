//! Dibujo a mano: de los puntos de un trazo (lápiz, ratón o dedo) a un camino limpio de línea
//! central, listo para cortar o grabar.
//!
//! Tubería (todo en mm, Y hacia arriba; la presión del lápiz no entra: solo sirve para la tinta en
//! pantalla):
//! 1. Quita puntos no finitos y los que repiten (o casi) al anterior.
//! 2. Cierra el trazo si el final queda a `close_tolerance` o menos del inicio (reutiliza
//!    [`close_paths`]).
//! 3. Remuestrea a paso fijo (la tolerancia) para que el ruido de la mano no mande sobre las
//!    esquinas: un vértice es esquina si el trazo gira más de [`CORNER_DEG`] grados a una escala de
//!    unas cinco tolerancias.
//! 4. Ajusta cúbicas de Bézier por mínimos cuadrados (Schneider, el mismo ajuste de
//!    [`optimize_polyline`]) a cada tramo entre esquinas; un tramo recto queda en una recta.
//! 5. Comprueba el error contra los puntos del trazo; si pasa de `tolerance` repite el ajuste con
//!    una tolerancia más estricta, y como último recurso devuelve la polilínea simplificada con
//!    Douglas-Peucker (que respeta la tolerancia por construcción). Así ningún punto del trazo
//!    queda a más de `tolerance` del resultado.
//! 6. Si queda una sola recta y `snap_angles`, la gira sobre su punto medio al múltiplo de 45° más
//!    cercano cuando está a menos de [`ANGLE_SNAP_DEG`] grados.
//! 7. Con `join_tolerance`, pega los extremos de un trazo abierto al extremo más cercano de otro
//!    camino abierto si está a esa distancia o menos (el extremo pasa a coincidir exactamente,
//!    sin tocar el otro camino; «Unir» del motor puede fundirlos después).
//!
//! `kurbo::fit_to_bezpath` se descartó: ajusta una curva paramétrica ya conocida, no una nube de
//! puntos muestreados, y aquí ya existe el ajuste de Schneider con error acotado.

use crate::join::close_paths;
use crate::simplify::{OptimizeOptions, fit_cubics, node_count, optimize_polyline};
use tlaku_core::bezpath::{BezPath, PathSeg};
use tlaku_core::{Point, Polyline};

/// Una recta casi alineada con 0, 45, 90... se endereza si el desvío es menor que esto (grados).
pub const ANGLE_SNAP_DEG: f64 = 6.0;
/// Giro (grados) a partir del cual un vértice del trazo se conserva como esquina.
pub const CORNER_DEG: f64 = 40.0;
/// Escala (en tolerancias) a la que se mide el giro de una esquina.
const CORNER_SCALE: f64 = 5.0;
/// Un trazo con menos recorrido que esto, en múltiplos de la tolerancia, es un punto, no un trazo.
const MIN_LENGTH_TOLERANCES: f64 = 2.0;
/// Un trazo debe recorrer al menos esto (en múltiplos de la tolerancia de cierre) para cerrarse.
const MIN_CLOSE_LENGTH: f64 = 3.0;
/// Paso mínimo (mm) del remuestreo, para que una tolerancia diminuta no cree millones de puntos.
const MIN_STEP: f64 = 0.02;

/// Opciones del ajuste. Todas las distancias en mm; la interfaz calcula `tolerance` según el zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreehandOptions {
    /// Error máximo permitido entre el trazo y el camino resultante.
    pub tolerance: f64,
    /// Cierra si el final queda a esta distancia o menos del inicio (0 o menos: no cierra).
    pub close_tolerance: f64,
    /// Une cada extremo al extremo más cercano de otro camino abierto a esta distancia o menos
    /// (0 o menos: no une).
    pub join_tolerance: f64,
    /// Endereza a 0, 45 o 90° los trazos casi rectos.
    pub snap_angles: bool,
}

impl Default for FreehandOptions {
    fn default() -> Self {
        Self {
            tolerance: 0.1,
            close_tolerance: 0.0,
            join_tolerance: 0.0,
            snap_angles: false,
        }
    }
}

/// Resultado de [`fit_freehand`].
#[derive(Debug, Clone, PartialEq)]
pub struct FreehandResult {
    /// Un solo subtrayecto: rectas y cúbicas (y `Close` si se cerró).
    pub path: BezPath,
    pub closed: bool,
    /// El inicio quedó pegado al extremo de otro camino.
    pub joined_start: bool,
    /// El final quedó pegado al extremo de otro camino.
    pub joined_end: bool,
    /// Nodos del camino (ver [`node_count`]).
    pub nodes: usize,
}

fn valid(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn unit(v: Point) -> Point {
    let l = v.x.hypot(v.y);
    if l < 1e-12 {
        Point::new(1.0, 0.0)
    } else {
        Point::new(v.x / l, v.y / l)
    }
}

/// Longitud recorrida por la polilínea abierta.
fn run_length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| w[0].dist(w[1])).sum()
}

fn dist_to_seg(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / l2).clamp(0.0, 1.0);
    p.dist(Point::new(a.x + t * dx, a.y + t * dy))
}

/// Mayor distancia de `raw` al camino `path` (aplanado a una décima de `tol`).
fn max_error(raw: &[Point], path: &BezPath, tol: f64) -> f64 {
    let flat = path.flatten((tol * 0.1).max(1e-4));
    let Some(f) = flat.first() else {
        return f64::INFINITY;
    };
    let n = f.points.len();
    let segs = if f.closed { n } else { n - 1 };
    raw.iter()
        .map(|&p| {
            (0..segs)
                .map(|i| dist_to_seg(p, f.points[i], f.points[(i + 1) % n]))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

/// Muestras a paso igual a lo largo del trazo (con el segmento de cierre si es cerrado). Las
/// abiertas conservan exactos el primer y el último punto; las cerradas no repiten el primero.
fn resample(pts: &[Point], closed: bool, step: f64) -> Vec<Point> {
    let n = pts.len();
    let segs = if closed { n } else { n - 1 };
    let mut cum = Vec::with_capacity(segs + 1);
    cum.push(0.0);
    for i in 0..segs {
        cum.push(cum[i] + pts[i].dist(pts[(i + 1) % n]));
    }
    let total = cum[segs];
    if total <= 0.0 {
        return vec![pts[0]];
    }
    let intervals = ((total / step).round() as usize).max(if closed { 3 } else { 1 });
    let each = total / intervals as f64;
    let samples = if closed { intervals } else { intervals + 1 };
    let mut out = Vec::with_capacity(samples);
    let mut seg = 0;
    for j in 0..samples {
        let d = j as f64 * each;
        while seg + 1 < segs && cum[seg + 1] < d {
            seg += 1;
        }
        let (a, b) = (pts[seg], pts[(seg + 1) % n]);
        let len = cum[seg + 1] - cum[seg];
        let t = if len > 0.0 {
            ((d - cum[seg]) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
    }
    if !closed {
        out[samples - 1] = pts[n - 1];
    }
    out
}

/// Giro (grados) del trazo en cada muestra a una escala de `k` muestras; 0 donde no cabe la ventana.
fn turning_angles(q: &[Point], closed: bool, k: usize) -> Vec<f64> {
    let m = q.len();
    (0..m)
        .map(|i| {
            let (prev, next) = if closed {
                let kk = k.min(m / 3);
                if kk < 3 {
                    return 0.0;
                }
                (q[(i + m - kk) % m], q[(i + kk) % m])
            } else {
                let kk = k.min(i).min(m - 1 - i);
                if kk < 3 {
                    return 0.0;
                }
                (q[i - kk], q[i + kk])
            };
            let (a, b) = (unit(sub(q[i], prev)), unit(sub(next, q[i])));
            (a.x * b.x + a.y * b.y).clamp(-1.0, 1.0).acos().to_degrees()
        })
        .collect()
}

/// Muestras que son esquinas: giro mayor que `CORNER_DEG` y máximo en su vecindad de `k` muestras.
fn corner_indices(q: &[Point], closed: bool, k: usize) -> Vec<usize> {
    let m = q.len();
    let ang = turning_angles(q, closed, k);
    let at = |i: isize| -> Option<f64> {
        if closed {
            Some(ang[i.rem_euclid(m as isize) as usize])
        } else if (0..m as isize).contains(&i) {
            Some(ang[i as usize])
        } else {
            None
        }
    };
    (0..m)
        .filter(|&i| {
            if ang[i] <= CORNER_DEG {
                return false;
            }
            let i = i as isize;
            let k = k as isize;
            (i - k..i).all(|j| at(j).is_none_or(|a| a < ang[i as usize]))
                && (i + 1..=i + k).all(|j| at(j).is_none_or(|a| a <= ang[i as usize]))
        })
        .collect()
}

/// Un tramo de muestras `a..=b` (cíclico; `b == a` da la vuelta entera si es cerrado).
fn span_points(q: &[Point], a: usize, b: usize, closed: bool) -> Vec<Point> {
    let m = q.len();
    if !closed {
        return q[a..=b].to_vec();
    }
    let mut len = (b + m - a) % m;
    if len == 0 {
        len = m;
    }
    (0..=len).map(|j| q[(a + j) % m]).collect()
}

/// Promedia cada muestra con sus 2 vecinas de cada lado para quitar el temblor de la mano. Las
/// esquinas, sus vecinas y los extremos de un trazo abierto se dejan tal cual para no redondearlas.
fn denoise(q: &[Point], closed: bool, corners: &[usize]) -> Vec<Point> {
    const HALF: isize = 2;
    let m = q.len() as isize;
    let near_corner = |i: isize| {
        corners.iter().any(|&c| {
            let d = (i - c as isize).abs();
            d <= HALF || (closed && m - d <= HALF)
        })
    };
    (0..m)
        .map(|i| {
            if (!closed && (i < HALF || i >= m - HALF)) || near_corner(i) {
                return q[i as usize];
            }
            let (mut x, mut y) = (0.0, 0.0);
            for j in i - HALF..=i + HALF {
                let p = q[j.rem_euclid(m) as usize];
                x += p.x;
                y += p.y;
            }
            let n = (2 * HALF + 1) as f64;
            Point::new(x / n, y / n)
        })
        .collect()
}

/// Rectas y cúbicas por los tramos entre las anclas. `smooth_anchor[i]` dice si la ancla `i` no es
/// una esquina ni un extremo (su tangente es la central).
fn fit_spans(q: &[Point], closed: bool, k: usize, anchors: &[(usize, bool)], tol: f64) -> BezPath {
    let m = q.len();
    let tangent_fwd = |idx: usize, smooth: bool, pts_len: usize| -> Point {
        let kk = k.min(pts_len.saturating_sub(1)).max(1);
        if smooth && closed {
            unit(sub(q[(idx + kk) % m], q[(idx + m - kk % m) % m]))
        } else if closed {
            unit(sub(q[(idx + kk) % m], q[idx]))
        } else {
            unit(sub(q[(idx + kk).min(m - 1)], q[idx]))
        }
    };
    let tangent_back = |idx: usize, smooth: bool, pts_len: usize| -> Point {
        let kk = k.min(pts_len.saturating_sub(1)).max(1);
        if smooth && closed {
            unit(sub(q[(idx + m - kk % m) % m], q[(idx + kk) % m]))
        } else if closed {
            unit(sub(q[(idx + m - kk % m) % m], q[idx]))
        } else {
            unit(sub(q[idx.saturating_sub(kk)], q[idx]))
        }
    };

    let spans: Vec<((usize, bool), (usize, bool))> = if closed {
        (0..anchors.len())
            .map(|i| (anchors[i], anchors[(i + 1) % anchors.len()]))
            .collect()
    } else {
        anchors.windows(2).map(|w| (w[0], w[1])).collect()
    };

    let mut segs = vec![PathSeg::MoveTo {
        to: q[anchors[0].0],
    }];
    for ((a, a_smooth), (b, b_smooth)) in spans {
        let pts = span_points(q, a, b, closed);
        let end = pts[pts.len() - 1];
        let chord_start = pts[0];
        let straight = pts.iter().all(|&p| dist_to_seg(p, chord_start, end) <= tol);
        if pts.len() == 2 || straight {
            segs.push(PathSeg::LineTo { to: end });
            continue;
        }
        let t1 = tangent_fwd(a, a_smooth, pts.len());
        let t2 = tangent_back(b, b_smooth, pts.len());
        for c in fit_cubics(&pts, t1, t2, tol) {
            segs.push(PathSeg::CubicTo {
                ctrl1: c[1],
                ctrl2: c[2],
                to: c[3],
            });
        }
    }
    if closed {
        // El último tramo termina en el inicio: el cierre lo dibuja `Close`.
        if let Some(PathSeg::LineTo { .. }) = segs.last() {
            segs.pop();
        }
        segs.push(PathSeg::Close);
    }
    BezPath(segs)
}

/// Ajuste de curvas a una polilínea ya limpia; `None` si no se pudo dentro de la tolerancia.
fn fit_curves(stroke: &Polyline, tol: f64) -> Option<BezPath> {
    let closed = stroke.closed;
    let step = tol.max(MIN_STEP);
    let q = resample(&stroke.points, closed, step);
    let m = q.len();
    if m < if closed { 6 } else { 3 } {
        return None;
    }
    let k = (CORNER_SCALE * tol / step).round().max(3.0) as usize;
    let corners = corner_indices(&q, closed, k);
    let q = denoise(&q, closed, &corners);

    let anchors: Vec<(usize, bool)> = if closed {
        match corners.len() {
            0 => vec![(0, true), (m / 2, true)],
            _ => corners.iter().map(|&c| (c, false)).collect(),
        }
    } else {
        let mut v = vec![(0, false)];
        v.extend(
            corners
                .iter()
                .filter(|&&c| c > 0 && c < m - 1)
                .map(|&c| (c, false)),
        );
        v.push((m - 1, false));
        v
    };

    let mut fit_tol = tol * 0.7;
    for _ in 0..5 {
        let path = fit_spans(&q, closed, k, &anchors, fit_tol);
        if max_error(&stroke.points, &path, tol) <= tol * 0.95 {
            return Some(path);
        }
        fit_tol *= 0.6;
    }
    None
}

/// Enderezado a múltiplos de 45° de una recta de `a` a `b`, girando sobre el punto medio.
fn snap_segment(a: Point, b: Point) -> Option<(Point, Point)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    if len < 1e-9 {
        return None;
    }
    let deg = dy.atan2(dx).to_degrees();
    let nearest = (deg / 45.0).round() * 45.0;
    if (deg - nearest).abs() > ANGLE_SNAP_DEG {
        return None;
    }
    let mid = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let half = len / 2.0;
    // Con los ejes exactos no se arrastra el error de `sin`/`cos` (p. ej. cos 90° ≈ 6e-17).
    let (ux, uy) = match nearest.rem_euclid(360.0) as i64 {
        0 => (1.0, 0.0),
        90 => (0.0, 1.0),
        180 => (-1.0, 0.0),
        270 => (0.0, -1.0),
        _ => {
            let (s, c) = nearest.to_radians().sin_cos();
            (c, s)
        }
    };
    Some((
        Point::new(mid.x - ux * half, mid.y - uy * half),
        Point::new(mid.x + ux * half, mid.y + uy * half),
    ))
}

/// Puntos de un camino de solo rectas.
fn line_points(path: &BezPath) -> Option<Polyline> {
    path.flatten(0.01).into_iter().next()
}

fn move_end(segs: &mut [PathSeg], to: Point) {
    match segs.last_mut() {
        Some(PathSeg::LineTo { to: t }) => *t = to,
        Some(PathSeg::CubicTo { ctrl2, to: t, .. }) => {
            // El control viaja con el nodo para que la tangente se conserve.
            ctrl2.x += to.x - t.x;
            ctrl2.y += to.y - t.y;
            *t = to;
        }
        Some(PathSeg::QuadTo { to: t, .. }) => *t = to,
        _ => {}
    }
}

fn move_start(segs: &mut [PathSeg], to: Point) {
    let old = match segs.first() {
        Some(PathSeg::MoveTo { to }) => *to,
        _ => return,
    };
    segs[0] = PathSeg::MoveTo { to };
    if let Some(PathSeg::CubicTo { ctrl1, .. }) = segs.get_mut(1) {
        ctrl1.x += to.x - old.x;
        ctrl1.y += to.y - old.y;
    }
}

/// Extremo más cercano a `p` entre los de los caminos abiertos, a `tol` o menos.
fn nearest_end(p: Point, neighbors: &[Polyline], tol: f64) -> Option<Point> {
    let mut best: Option<(f64, Point)> = None;
    for n in neighbors {
        if n.closed || n.points.len() < 2 {
            continue;
        }
        for e in [n.points[0], n.points[n.points.len() - 1]] {
            if !valid(e) {
                continue;
            }
            let d = p.dist(e);
            if d <= tol && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, e));
            }
        }
    }
    best.map(|(_, e)| e)
}

/// Convierte los puntos de un trazo a mano en un camino limpio. `None` si el trazo es un punto
/// (menos de 2 puntos distintos o recorrido menor que dos tolerancias).
///
/// `neighbors` son los caminos del dibujo (ya aplanados, en mm) a los que se puede unir; solo se
/// miran los abiertos y solo si `opts.join_tolerance > 0`.
pub fn fit_freehand(
    points: &[Point],
    neighbors: &[Polyline],
    opts: &FreehandOptions,
) -> Option<FreehandResult> {
    let tol = if opts.tolerance.is_finite() && opts.tolerance > 0.0 {
        opts.tolerance
    } else {
        0.1
    };

    // 1. Limpieza de entrada: finitos y sin repetidos casi idénticos.
    let min_gap = tol * 0.2;
    let mut pts: Vec<Point> = Vec::with_capacity(points.len());
    for &p in points.iter().filter(|p| valid(**p)) {
        match pts.last() {
            Some(last) if last.dist(p) < min_gap => {}
            _ => pts.push(p),
        }
    }
    if pts.len() < 2 || run_length(&pts) < tol * MIN_LENGTH_TOLERANCES {
        return None;
    }

    // 2. Cierre.
    let mut stroke = Polyline {
        points: pts,
        closed: false,
    };
    let close_tol = if opts.close_tolerance.is_finite() {
        opts.close_tolerance
    } else {
        0.0
    };
    if close_tol > 0.0 && run_length(&stroke.points) >= close_tol * MIN_CLOSE_LENGTH {
        stroke = close_paths(std::slice::from_ref(&stroke), close_tol).remove(0);
    }
    let closed = stroke.closed;

    // 3-5. Curvas, con la polilínea simplificada como red de seguridad.
    let mut path = fit_curves(&stroke, tol).unwrap_or_else(|| {
        optimize_polyline(
            &stroke,
            &OptimizeOptions {
                tolerance: tol * 0.95,
                smooth: false,
                corner_angle_deg: CORNER_DEG,
            },
        )
    });

    // 6. Enderezado de rectas: un solo segmento recto.
    if opts.snap_angles
        && !closed
        && path.0.len() == 2
        && let Some(line) = line_points(&path)
        && line.points.len() == 2
        && let Some((a, b)) = snap_segment(line.points[0], line.points[1])
    {
        path = BezPath(vec![PathSeg::MoveTo { to: a }, PathSeg::LineTo { to: b }]);
    }

    // 7. Unión de extremos.
    let (mut joined_start, mut joined_end) = (false, false);
    if !closed && opts.join_tolerance.is_finite() && opts.join_tolerance > 0.0 {
        let first = stroke.points[0];
        let last = stroke.points[stroke.points.len() - 1];
        let start = nearest_end(first, neighbors, opts.join_tolerance);
        let end = nearest_end(last, neighbors, opts.join_tolerance);
        // Si los dos extremos eligen el mismo punto el trazo quedaría de longitud cero: solo el
        // más cercano se une.
        let (start, end) = match (start, end) {
            (Some(s), Some(e)) if s.dist(e) < 1e-9 => {
                if first.dist(s) <= last.dist(e) {
                    (Some(s), None)
                } else {
                    (None, Some(e))
                }
            }
            other => other,
        };
        if let Some(s) = start {
            move_start(&mut path.0, s);
            joined_start = true;
        }
        if let Some(e) = end {
            move_end(&mut path.0, e);
            joined_end = true;
        }
    }

    let nodes = node_count(&path);
    Some(FreehandResult {
        path,
        closed,
        joined_start,
        joined_end,
        nodes,
    })
}
