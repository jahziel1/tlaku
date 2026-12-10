//! Reconocer formas: de un trazo a mano (lápiz, ratón o dedo) a la forma limpia que quiso dibujar
//! (recta, círculo, elipse, rectángulo girado o polígono de 3 a 8 vértices). Cálculo puro, sin
//! estado; lo usa la herramienta de dibujo al sostener el lápiz quieto al final del trazo.
//!
//! Tubería (mm, Y hacia arriba; ver `docs/diseno-tablet-t4.md`):
//! 1. Quita puntos no finitos. Con menos de [`MIN_POINTS`] puntos o una caja de diagonal menor de
//!    [`MIN_DIAGONAL_MM`] no hay nada que reconocer.
//! 2. El trazo está **cerrado** si el final queda a menos del [`CLOSE_FRACTION`] de la diagonal de
//!    su caja del inicio. Un trazo abierto solo puede ser recta (o nada).
//! 3. Normaliza (caja de diagonal 1, centrada) y remuestrea a paso de arco fijo
//!    ([`RESAMPLE`] puntos): el ritmo de la mano no pesa en el ajuste.
//! 4. Ajusta todas las candidatas (ver `recognize_fit`) y mide el error RMS de distancia
//!    geométrica, relativo a la diagonal.
//! 5. Descarta las que pasan de `max_rel_error`. De las que quedan, de simple a compleja (recta,
//!    círculo, elipse, rectángulo, polígono), una más compleja solo gana si su error es menor que
//!    [`COMPLEXITY_GAIN`] veces el de la mejor más simple.
//! 6. Posprocesa: elipse casi circular pasa a círculo; el rectángulo casi recto se endereza.

use crate::recognize_fit::{
    CircleFit, EllipseFit, LineFit, P, PolyFit, RectFit, fit_circle, fit_ellipse, fit_line,
    fit_polygons, fit_rect, point_segment_distance,
};
use tlaku_core::Point;

/// Menos puntos que esto no se reconocen.
pub const MIN_POINTS: usize = 8;
/// Una caja con diagonal menor que esto (mm) no se reconoce.
pub const MIN_DIAGONAL_MM: f64 = 2.0;
/// Fracción de la diagonal bajo la cual el final cuenta como «junto» al inicio.
pub const CLOSE_FRACTION: f64 = 0.15;
/// Error relativo máximo por omisión.
pub const DEFAULT_MAX_REL_ERROR: f64 = 0.06;
/// Cuánto debe mejorar el error una forma más compleja para ganarle a la más simple.
pub const COMPLEXITY_GAIN: f64 = 0.75;
/// Una elipse con `ry / rx` por encima de esto pasa a círculo.
pub const CIRCLE_RATIO: f64 = 0.9;
/// Un rectángulo a menos de estos grados de un múltiplo de 90° se endereza.
pub const RECT_SNAP_DEG: f64 = 4.0;
/// Máximo de vértices de un polígono.
pub const MAX_POLYGON_VERTICES: usize = 8;
/// Puntos tras el remuestreo.
const RESAMPLE: usize = 128;
/// Elipses y rectángulos más delgados que esto (lado menor / mayor) son rectas, no formas.
const MIN_ASPECT: f64 = 0.1;

/// Opciones de [`recognize_shape`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecognizeOptions {
    /// Error RMS (dividido entre la diagonal de la caja del trazo) por encima del cual no se
    /// reconoce nada.
    pub max_rel_error: f64,
}

impl Default for RecognizeOptions {
    fn default() -> Self {
        Self {
            max_rel_error: DEFAULT_MAX_REL_ERROR,
        }
    }
}

/// Tipo de forma reconocida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Line,
    Circle,
    Ellipse,
    Rect,
    Polygon,
}

/// Forma reconocida (todo en mm de documento).
#[derive(Debug, Clone, PartialEq)]
pub struct RecognizedShape {
    pub kind: ShapeKind,
    /// Error RMS en mm de los puntos a la forma.
    pub error_mm: f64,
    /// `error_mm` entre la diagonal de la caja del trazo.
    pub rel_error: f64,
    /// circle, ellipse y rect: centro. line y polygon: centroide de los vértices.
    pub center: Point,
    /// circle: `rx = ry` = radio. ellipse: semiejes (`rx` el mayor). rect: semilados a lo largo
    /// del eje girado `rotation_deg` y del perpendicular. 0 en line y polygon.
    pub rx: f64,
    pub ry: f64,
    /// ellipse: giro del eje mayor, en [0, 180). rect: en [0, 90). 0 en lo demás. Antihorario.
    pub rotation_deg: f64,
    /// line: los 2 extremos. rect: las 4 esquinas. polygon: los vértices, antihorarios.
    pub vertices: Vec<Point>,
    /// El trazo estaba cerrado. Recta siempre `false`; círculo, elipse y rectángulo `true`.
    pub closed: bool,
}

/// Candidata ya ajustada (en coordenadas normalizadas).
enum Fit {
    Line(LineFit),
    Circle(CircleFit),
    Ellipse(EllipseFit),
    Rect(RectFit),
    Poly(PolyFit),
}

impl Fit {
    /// Error del resultado que se informa.
    fn rms(&self) -> f64 {
        match self {
            Fit::Line(f) => f.rms,
            Fit::Circle(f) => f.rms,
            Fit::Ellipse(f) => f.rms,
            Fit::Rect(f) => f.rms,
            Fit::Poly(f) => f.rms,
        }
    }

    /// Error con el que compite al elegir: el rectángulo no pierde por enderezarse.
    fn selection_rms(&self) -> f64 {
        match self {
            Fit::Rect(f) => f.free_rms.min(f.rms),
            other => other.rms(),
        }
    }
}

/// Reconoce la forma que quiso dibujar un trazo, o `None` si ninguna queda bajo el umbral, si el
/// trazo es demasiado corto o si está abierto y no es una recta. Nunca entra en pánico.
pub fn recognize_shape(points: &[Point], opts: RecognizeOptions) -> Option<RecognizedShape> {
    let max_rel = if opts.max_rel_error.is_finite() {
        opts.max_rel_error.clamp(0.0, 0.5)
    } else {
        DEFAULT_MAX_REL_ERROR
    };
    let pts: Vec<Point> = points
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    if pts.len() < MIN_POINTS || max_rel <= 0.0 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (pts[0].x, pts[0].y, pts[0].x, pts[0].y);
    for p in &pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let diag = (x1 - x0).hypot(y1 - y0);
    if !(diag.is_finite() && diag >= MIN_DIAGONAL_MM) {
        return None;
    }
    let (ox, oy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let closed = pts[0].dist(pts[pts.len() - 1]) < CLOSE_FRACTION * diag;
    let norm: Vec<P> = pts
        .iter()
        .map(|p| [(p.x - ox) / diag, (p.y - oy) / diag])
        .collect();
    let samples = resample(&norm, closed)?;

    let mut cands: Vec<Fit> = Vec::new();
    cands.extend(fit_line(&samples).map(Fit::Line));
    let circle = closed.then(|| fit_circle(&samples)).flatten();
    if closed {
        if let Some(c) = &circle {
            cands.push(Fit::Circle(c.clone()));
        }
        cands.extend(
            fit_ellipse(&samples)
                .filter(|e| e.ry >= MIN_ASPECT * e.rx)
                .map(Fit::Ellipse),
        );
        cands.extend(
            fit_rect(&samples, RECT_SNAP_DEG)
                .filter(|r| r.hw.min(r.hh) >= MIN_ASPECT * r.hw.max(r.hh))
                .map(Fit::Rect),
        );
        cands.extend(pick_polygon(&samples).map(Fit::Poly));
    }

    let mut best: Option<Fit> = None;
    for c in cands {
        // Además del error del trazo a la forma, la forma no puede quedar lejos del trazo (un
        // ocho no es un rectángulo aunque todos sus puntos queden cerca de uno).
        let covered = boundary(&c).is_none_or(|b| coverage_rms(&b, &samples) <= max_rel);
        if c.rms().is_nan() || c.rms() > max_rel || !covered {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|b| c.selection_rms() < COMPLEXITY_GAIN * b.selection_rms())
        {
            best = Some(c);
        }
    }
    let best = match best? {
        Fit::Ellipse(e) if e.ry / e.rx >= CIRCLE_RATIO => match circle {
            Some(c) if c.rms <= max_rel => Fit::Circle(c),
            _ => Fit::Ellipse(e),
        },
        other => other,
    };
    to_output(best, diag, (ox, oy))
}

/// Remuestrea a [`RESAMPLE`] puntos a paso de arco fijo (el anillo incluye el cierre si `closed`).
fn resample(pts: &[P], closed: bool) -> Option<Vec<P>> {
    let n = pts.len();
    let segs = if closed { n } else { n - 1 };
    let seg_len = |i: usize| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    let total: f64 = (0..segs).map(seg_len).sum();
    if total.is_nan() || total <= 1e-9 {
        return None;
    }
    let step = if closed {
        total / RESAMPLE as f64
    } else {
        total / (RESAMPLE - 1) as f64
    };
    let mut out = Vec::with_capacity(RESAMPLE);
    let (mut seg, mut walked) = (0usize, 0.0);
    for k in 0..RESAMPLE {
        let target = step * k as f64;
        while seg + 1 < segs && walked + seg_len(seg) < target {
            walked += seg_len(seg);
            seg += 1;
        }
        let l = seg_len(seg);
        let t = if l > 0.0 {
            ((target - walked) / l).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (pts[seg], pts[(seg + 1) % n]);
        out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
    }
    Some(out)
}

/// Puntos del contorno de una forma cerrada (normalizados), o `None` para la recta.
fn boundary(fit: &Fit) -> Option<Vec<P>> {
    const M: usize = 128;
    let ring = |v: &[P]| -> Vec<P> {
        let n = v.len();
        let per_edge = M / n + 1;
        (0..n)
            .flat_map(|i| {
                let (a, b) = (v[i], v[(i + 1) % n]);
                (0..per_edge).map(move |k| {
                    let t = k as f64 / per_edge as f64;
                    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
                })
            })
            .collect()
    };
    match fit {
        Fit::Line(_) => None,
        Fit::Circle(c) => Some(
            (0..M)
                .map(|i| {
                    let a = 2.0 * std::f64::consts::PI * i as f64 / M as f64;
                    [c.c[0] + c.r * a.cos(), c.c[1] + c.r * a.sin()]
                })
                .collect(),
        ),
        Fit::Ellipse(e) => Some(
            (0..M)
                .map(|i| {
                    let t = 2.0 * std::f64::consts::PI * i as f64 / M as f64;
                    let (u, v) = (e.rx * t.cos(), e.ry * t.sin());
                    let (c, s) = (e.theta.cos(), e.theta.sin());
                    [e.c[0] + u * c - v * s, e.c[1] + u * s + v * c]
                })
                .collect(),
        ),
        Fit::Rect(r) => {
            let (c, s) = (r.theta.cos(), r.theta.sin());
            let corners: Vec<P> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|&(sx, sy)| {
                    let (u, v) = (sx * r.hw, sy * r.hh);
                    [r.c[0] + u * c - v * s, r.c[1] + u * s + v * c]
                })
                .collect();
            Some(ring(&corners))
        }
        Fit::Poly(p) => Some(ring(&p.verts)),
    }
}

/// Error RMS de distancia de los puntos `boundary` al anillo cerrado de muestras del trazo.
fn coverage_rms(boundary: &[P], stroke: &[P]) -> f64 {
    let n = stroke.len();
    let sq: f64 = boundary
        .iter()
        .map(|&p| {
            let d = (0..n)
                .map(|i| point_segment_distance(p, stroke[i], stroke[(i + 1) % n]))
                .fold(f64::INFINITY, f64::min);
            d * d
        })
        .sum();
    (sq / boundary.len().max(1) as f64).sqrt()
}

/// De los polígonos de 3 a 8 vértices, el de menos vértices cuyo error no pasa mucho del mejor
/// (el error casi no baja al agregar vértices que solo siguen el ruido de la mano).
fn pick_polygon(samples: &[P]) -> Option<PolyFit> {
    let all = fit_polygons(samples, MAX_POLYGON_VERTICES);
    let best = all.iter().map(|(_, f)| f.rms).fold(f64::INFINITY, f64::min);
    if !best.is_finite() {
        return None;
    }
    let limit = (best * 1.6).max(best + 0.006);
    all.into_iter()
        .filter(|(_, f)| f.rms <= limit)
        .min_by_key(|(k, _)| *k)
        .map(|(_, f)| f)
}

fn to_output(fit: Fit, diag: f64, origin: (f64, f64)) -> Option<RecognizedShape> {
    let rel = fit.rms();
    let pt = |p: P| Point::new(p[0] * diag + origin.0, p[1] * diag + origin.1);
    let mut out = RecognizedShape {
        kind: ShapeKind::Line,
        error_mm: rel * diag,
        rel_error: rel,
        center: Point::new(0.0, 0.0),
        rx: 0.0,
        ry: 0.0,
        rotation_deg: 0.0,
        vertices: Vec::new(),
        closed: true,
    };
    match fit {
        Fit::Line(l) => {
            out.kind = ShapeKind::Line;
            out.vertices = vec![pt(l.a), pt(l.b)];
            out.center = pt([(l.a[0] + l.b[0]) / 2.0, (l.a[1] + l.b[1]) / 2.0]);
            out.closed = false;
        }
        Fit::Circle(c) => {
            out.kind = ShapeKind::Circle;
            out.center = pt(c.c);
            out.rx = c.r * diag;
            out.ry = out.rx;
        }
        Fit::Ellipse(e) => {
            out.kind = ShapeKind::Ellipse;
            out.center = pt(e.c);
            out.rx = e.rx * diag;
            out.ry = e.ry * diag;
            out.rotation_deg = e.theta.to_degrees().rem_euclid(180.0);
        }
        Fit::Rect(r) => {
            out.kind = ShapeKind::Rect;
            out.center = pt(r.c);
            out.rx = r.hw * diag;
            out.ry = r.hh * diag;
            out.rotation_deg = r.theta.to_degrees().rem_euclid(180.0);
            let (c, s) = (r.theta.cos(), r.theta.sin());
            out.vertices = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|&(sx, sy)| {
                    let (u, v) = (sx * r.hw, sy * r.hh);
                    pt([r.c[0] + u * c - v * s, r.c[1] + u * s + v * c])
                })
                .collect();
        }
        Fit::Poly(p) => {
            out.kind = ShapeKind::Polygon;
            let n = p.verts.len() as f64;
            let (cx, cy) = (
                p.verts.iter().map(|v| v[0]).sum::<f64>() / n,
                p.verts.iter().map(|v| v[1]).sum::<f64>() / n,
            );
            out.center = pt([cx, cy]);
            out.vertices = p.verts.iter().map(|&v| pt(v)).collect();
        }
    }
    let finite = out.error_mm.is_finite()
        && out.center.x.is_finite()
        && out.center.y.is_finite()
        && out.rx.is_finite()
        && out.ry.is_finite()
        && out.rotation_deg.is_finite()
        && out
            .vertices
            .iter()
            .all(|v| v.x.is_finite() && v.y.is_finite());
    finite.then_some(out)
}
