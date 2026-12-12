//! Uniones en la arista de un objeto que ya existe en el diseño.
//!
//! Los generadores de `joints.rs` crean piezas nuevas; aquí se aplica la misma idea a una
//! **arista recta** de un contorno cerrado cualquiera: se le ponen dedos, colas de milano o
//! pestañas (lado «macho») o se le abren los huecos que los reciben (lado «hembra»), y la
//! arista de otro objeto (o del mismo) con la misma longitud lleva la contraparte.
//!
//! # Geometría
//!
//! Todo se calcula en el marco de la arista: `s` a lo largo (de su inicio a su fin) y `h`
//! perpendicular, positivo hacia **afuera** del contorno. El macho sale hacia `h > 0` y la hembra
//! se mete hacia `h < 0`. Como los perfiles son simétricos respecto al centro de la arista, no
//! importa en qué sentido se recorra cada arista al juntarlas.
//!
//! - **Dedos** (`Fingers`): se reparte la arista con [`Cells`] (el mismo reparto de las cajas:
//!   número impar de celdas iguales, al menos 3). Las celdas impares son los dedos (macho) o las
//!   ranuras que los reciben (hembra); las pares, incluidas las de los extremos, quedan a ras, así
//!   que las esquinas del contorno no se mueven y las aristas vecinas no cambian.
//! - **Cola de milano** (`Dovetail`): `count` trapecios con el mismo trapecio y la misma holgura
//!   que `joints.rs` ([`JointsParams::dovetail_shape`]).
//! - **Pestaña-ranura** (`TabSlot`): el macho lleva `count` pestañas de `width_mm` por `depth_mm`
//!   (el grosor del material de la otra pieza); la hembra no cambia su arista: abre `count`
//!   ranuras pasantes a `offset_mm` de ella, para una pieza perpendicular.
//!
//! La holgura `fit_mm` va solo del lado hembra (ranura menos diente, positivo = más flojo): la
//! hembra se ensancha `fit_mm / 2` por cada lado y se profundiza `fit_mm / 2`. Con 0 las dos
//! piezas, juntas por sus aristas, rellenan el mismo espacio sin huecos ni traslapes.
//!
//! # Contornos
//!
//! Un contorno es un subtrayecto `MoveTo … Close` de un [`BezPath`] (las curvas de las demás
//! aristas se conservan). La arista `i` es el `i`-ésimo segmento dibujado: cada `LineTo`, curva o
//! cierre con longitud. Solo las rectas (`LineTo` o el cierre) admiten unión.

use crate::error::PartsError;
use crate::fingers::Cells;
use crate::joints::{JointsParams, MIN_LAND_MM};
use crate::rectilinear::signed_area;
use serde::{Deserialize, Serialize};
use tlaku_core::bezpath::{BezPath, PathSeg};
use tlaku_core::{Point, Polyline};
use tlaku_i18n::tr;
use ts_rs::TS;

/// Error máximo (mm) al aplanar el contorno para revisar cruces.
const FLATTEN_MM: f64 = 0.01;
/// Largo mínimo de una arista para ponerle una unión.
pub const MIN_EDGE_MM: f64 = 6.0;
/// Diferencia máxima (mm) entre las longitudes de dos aristas que se juntan.
pub const LENGTH_TOLERANCE_MM: f64 = 0.05;
/// Ancho mínimo de un dedo o de una ranura.
const MIN_FINGER_MM: f64 = 1.5;

/// Tipo de unión.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EdgeJointKind {
    /// Dedos y ranuras iguales (reparto de las cajas), en el mismo plano.
    Fingers,
    /// Colas de milano y sus ranuras, en el mismo plano.
    Dovetail,
    /// Pestañas y ranuras pasantes, para una pieza perpendicular.
    TabSlot,
}

/// Qué lleva la arista: lo que sale (macho) o lo que lo recibe (hembra).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EdgeRole {
    /// Dedos, colas o pestañas que salen de la arista.
    Male,
    /// Ranuras (o huecos) que reciben a las del macho.
    Female,
}

impl EdgeRole {
    /// El papel de la arista de enfrente.
    pub fn opposite(self) -> Self {
        match self {
            Self::Male => Self::Female,
            Self::Female => Self::Male,
        }
    }
}

/// Parámetros de la unión (los mismos para las dos aristas).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct EdgeJointParams {
    pub kind: EdgeJointKind,
    /// Cuánto sale cada diente: profundidad de dedos y colas, o grosor del material de la pieza
    /// perpendicular en pestaña-ranura.
    pub depth_mm: f64,
    /// Dedos: ancho deseado (se reparte la arista en celdas iguales lo más cercanas posible).
    /// Cola de milano: ancho del cuello. Pestaña-ranura: ancho de cada pestaña.
    pub width_mm: f64,
    /// Cola de milano y pestaña-ranura: cuántas. En dedos no se usa (sale del ancho).
    pub count: i32,
    /// Cola de milano: ángulo de cada lado respecto a la perpendicular de la arista.
    pub angle_deg: f64,
    /// Pestaña-ranura (hembra): distancia de la ranura a la arista.
    pub offset_mm: f64,
    /// Ranura menos diente, en mm: positivo = más flojo. Solo lo aplica la hembra.
    pub fit_mm: f64,
}

impl Default for EdgeJointParams {
    fn default() -> Self {
        Self {
            kind: EdgeJointKind::Fingers,
            depth_mm: 3.0,
            width_mm: 10.0,
            count: 3,
            angle_deg: 12.0,
            offset_mm: 10.0,
            fit_mm: 0.0,
        }
    }
}

fn range(field: &str, v: f64, lo: f64, hi: f64) -> Result<(), PartsError> {
    if v.is_nan() || !(lo..=hi).contains(&v) {
        return Err(PartsError::field(
            field,
            tr!("parts.edge.range", min = lo, max = hi),
        ));
    }
    Ok(())
}

impl EdgeJointParams {
    fn validate(&self) -> Result<(), PartsError> {
        range("depth_mm", self.depth_mm, 0.5, 100.0)?;
        range("width_mm", self.width_mm, 2.0, 200.0)?;
        range("fit_mm", self.fit_mm, -0.5, 1.0)?;
        if self.kind != EdgeJointKind::Fingers {
            range("count", f64::from(self.count), 1.0, 30.0)?;
        }
        match self.kind {
            EdgeJointKind::Fingers => {}
            EdgeJointKind::Dovetail => range("angle_deg", self.angle_deg, 1.0, 45.0)?,
            EdgeJointKind::TabSlot => range("offset_mm", self.offset_mm, 2.0, 500.0)?,
        }
        Ok(())
    }
}

/// Una arista de un contorno.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeInfo {
    /// `LineTo` o cierre; las curvas no admiten unión.
    pub straight: bool,
    pub from: Point,
    pub to: Point,
    /// Largo de la recta (o de la cuerda, si es curva).
    pub length: f64,
}

/// Las aristas de un contorno cerrado (`MoveTo … Close`), en el orden en que se dibujan. El
/// cierre cuenta como arista solo si el último punto no coincide con el inicio.
pub fn contour_edges(sub: &BezPath) -> Result<Vec<EdgeInfo>, PartsError> {
    let open = || PartsError::general(tr!("parts.edge.open"));
    let mut it = sub.0.iter();
    let Some(&PathSeg::MoveTo { to: start }) = it.next() else {
        return Err(open());
    };
    let mut cur = start;
    let mut edges = Vec::new();
    let mut closed = false;
    let mut push = |straight: bool, from: Point, to: Point| {
        edges.push(EdgeInfo {
            straight,
            from,
            to,
            length: from.dist(to),
        });
    };
    for seg in it {
        match *seg {
            PathSeg::MoveTo { .. } => return Err(open()),
            PathSeg::LineTo { to } => {
                push(true, cur, to);
                cur = to;
            }
            PathSeg::QuadTo { to, .. } | PathSeg::CubicTo { to, .. } => {
                push(false, cur, to);
                cur = to;
            }
            PathSeg::Close => {
                if cur.dist(start) > 1e-9 {
                    push(true, cur, start);
                }
                closed = true;
                break;
            }
        }
    }
    if closed { Ok(edges) } else { Err(open()) }
}

/// Largo de la arista `edge` de un contorno.
pub fn edge_length(sub: &BezPath, edge: usize) -> Result<f64, PartsError> {
    let edges = contour_edges(sub)?;
    edges
        .get(edge)
        .map(|e| e.length)
        .ok_or_else(|| missing(edge, edges.len()))
}

fn missing(edge: usize, count: usize) -> PartsError {
    PartsError::general(tr!("parts.edge.missing", index = edge + 1, count = count))
}

/// Las dos aristas que se juntan deben medir lo mismo (dentro de [`LENGTH_TOLERANCE_MM`]).
pub fn check_same_length(a: f64, b: f64) -> Result<(), PartsError> {
    if (a - b).abs() > LENGTH_TOLERANCE_MM {
        return Err(PartsError::general(tr!(
            "parts.edge.length_mismatch",
            a = format!("{a:.2}"),
            b = format!("{b:.2}")
        )));
    }
    Ok(())
}

/// Perfil de una arista en su marco `(s, h)`: puntos desde justo después del inicio hasta el final
/// (`s = len`, `h = 0`), y los huecos pasantes (rectángulos de cuatro esquinas).
struct Profile {
    pts: Vec<(f64, f64)>,
    holes: Vec<[(f64, f64); 4]>,
}

fn profile(len: f64, p: &EdgeJointParams, role: EdgeRole) -> Result<Profile, PartsError> {
    let male = role == EdgeRole::Male;
    let e = p.fit_mm / 2.0;
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let mut holes = Vec::new();
    match p.kind {
        EdgeJointKind::Fingers => {
            let cells = Cells::plan(0.0, len, p.width_mm);
            if cells.width() < MIN_FINGER_MM {
                return Err(PartsError::field(
                    "width_mm",
                    tr!("parts.edge.fingers_small", min = MIN_FINGER_MM),
                ));
            }
            for k in (1..cells.n).step_by(2) {
                let (a, b) = cells.cell(k);
                if male {
                    pts.extend([(a, 0.0), (a, p.depth_mm), (b, p.depth_mm), (b, 0.0)]);
                } else {
                    if b - a + p.fit_mm < 0.5 {
                        return Err(PartsError::field(
                            "fit_mm",
                            tr!("parts.edge.fit_tight", width = format!("{:.2}", b - a)),
                        ));
                    }
                    let floor = -(p.depth_mm + e);
                    pts.extend([(a - e, 0.0), (a - e, floor), (b + e, floor), (b + e, 0.0)]);
                }
            }
        }
        EdgeJointKind::Dovetail => {
            let joint = JointsParams {
                neck_mm: p.width_mm,
                depth_mm: p.depth_mm,
                angle_deg: p.angle_deg,
                fit_mm: p.fit_mm,
                count: p.count,
                length_mm: len,
                ..JointsParams::default()
            };
            let s = joint.dovetail_shape();
            let pitch = joint.pitch();
            let widest = 2.0 * s.tip_half.max(s.slot_tip_half);
            if widest > pitch - MIN_LAND_MM {
                return Err(PartsError::field(
                    "count",
                    tr!(
                        "parts.edge.too_wide",
                        max = format!("{:.1}", (pitch - MIN_LAND_MM).max(0.0))
                    ),
                ));
            }
            for i in 0..p.count {
                let c = joint.center(i);
                if male {
                    pts.extend([
                        (c - s.neck_half, 0.0),
                        (c - s.tip_half, s.depth),
                        (c + s.tip_half, s.depth),
                        (c + s.neck_half, 0.0),
                    ]);
                } else {
                    pts.extend([
                        (c - s.slot_neck_half, 0.0),
                        (c - s.slot_tip_half, -s.slot_depth),
                        (c + s.slot_tip_half, -s.slot_depth),
                        (c + s.slot_neck_half, 0.0),
                    ]);
                }
            }
        }
        EdgeJointKind::TabSlot => {
            let pitch = len / f64::from(p.count);
            let (slot_w, slot_h) = (p.width_mm + p.fit_mm, p.depth_mm + p.fit_mm);
            if p.width_mm.max(slot_w) > pitch - MIN_LAND_MM {
                return Err(PartsError::field(
                    "width_mm",
                    tr!(
                        "parts.edge.tab_too_wide",
                        max = format!("{:.1}", (pitch - MIN_LAND_MM - p.fit_mm.max(0.0)).max(0.0))
                    ),
                ));
            }
            if !male && p.offset_mm - slot_h / 2.0 < MIN_LAND_MM {
                return Err(PartsError::field(
                    "offset_mm",
                    tr!(
                        "parts.edge.offset_min",
                        min = format!("{:.1}", MIN_LAND_MM + slot_h / 2.0)
                    ),
                ));
            }
            for i in 0..p.count {
                let c = (f64::from(i) + 0.5) * pitch;
                if male {
                    let (x0, x1) = (c - p.width_mm / 2.0, c + p.width_mm / 2.0);
                    pts.extend([(x0, 0.0), (x0, p.depth_mm), (x1, p.depth_mm), (x1, 0.0)]);
                } else {
                    let (x0, x1) = (c - slot_w / 2.0, c + slot_w / 2.0);
                    let (y0, y1) = (-p.offset_mm - slot_h / 2.0, -p.offset_mm + slot_h / 2.0);
                    holes.push([(x0, y0), (x0, y1), (x1, y1), (x1, y0)]);
                }
            }
        }
    }
    pts.push((len, 0.0));
    Ok(Profile { pts, holes })
}

/// Resultado de poner uniones en un contorno.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeJointOutcome {
    /// El contorno con sus aristas ya dentadas (las demás intactas, curvas incluidas).
    pub path: BezPath,
    /// Contornos nuevos: las ranuras pasantes de una pestaña-ranura (lado hembra).
    pub holes: Vec<BezPath>,
    /// Avisos ya traducidos.
    pub warnings: Vec<String>,
}

/// Cuántos pares de segmentos no vecinos se cruzan o se tocan en un contorno cerrado.
fn crossings(poly: &Polyline) -> usize {
    let n = poly.points.len();
    let seg = |i: usize| (poly.points[i], poly.points[(i + 1) % n]);
    let mut count = 0;
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let ((a, b), (c, d)) = (seg(i), seg(j));
            if segments_touch(a, b, c, d) {
                count += 1;
            }
        }
    }
    count
}

fn orient(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn segments_touch(a: Point, b: Point, c: Point, d: Point) -> bool {
    let eps = 1e-9;
    let (o1, o2, o3, o4) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    if ((o1 > eps && o2 < -eps) || (o1 < -eps && o2 > eps))
        && ((o3 > eps && o4 < -eps) || (o3 < -eps && o4 > eps))
    {
        return true;
    }
    let on = |p: Point, q: Point, r: Point| {
        orient(p, q, r).abs() <= eps
            && r.x >= p.x.min(q.x) - eps
            && r.x <= p.x.max(q.x) + eps
            && r.y >= p.y.min(q.y) - eps
            && r.y <= p.y.max(q.y) + eps
    };
    on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)
}

fn point_seg_dist(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 <= 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / l2).clamp(0.0, 1.0)
    };
    (p.x - (a.x + t * dx)).hypot(p.y - (a.y + t * dy))
}

/// Distancia mínima entre dos segmentos.
fn seg_seg_dist(a: Point, b: Point, c: Point, d: Point) -> f64 {
    if segments_touch(a, b, c, d) {
        return 0.0;
    }
    point_seg_dist(a, c, d)
        .min(point_seg_dist(b, c, d))
        .min(point_seg_dist(c, a, b))
        .min(point_seg_dist(d, a, b))
}

fn inside(poly: &Polyline, p: Point) -> bool {
    let n = poly.points.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (poly.points[i], poly.points[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

fn flat_contour(sub: &BezPath) -> Option<Polyline> {
    sub.flatten(FLATTEN_MM)
        .into_iter()
        .find(|p| p.closed && p.points.len() >= 3)
}

/// Pone una unión en cada una de las aristas indicadas (índice y papel) de un contorno cerrado.
///
/// Las aristas deben ser rectas, de al menos [`MIN_EDGE_MM`], sin repetirse. Con dos aristas del
/// mismo contorno, el reparto de cada una se calcula sobre el contorno original, así que el orden
/// de la lista no importa.
pub fn apply_edges(
    sub: &BezPath,
    jobs: &[(usize, EdgeRole)],
    p: &EdgeJointParams,
) -> Result<EdgeJointOutcome, PartsError> {
    p.validate()?;
    let edges = contour_edges(sub)?;
    for (k, &(i, _)) in jobs.iter().enumerate() {
        if jobs[..k].iter().any(|&(j, _)| j == i) {
            return Err(PartsError::general(tr!("parts.edge.same_edge")));
        }
        let edge = edges.get(i).ok_or_else(|| missing(i, edges.len()))?;
        if !edge.straight {
            return Err(PartsError::general(tr!("parts.edge.curved", index = i + 1)));
        }
        if edge.length < MIN_EDGE_MM {
            return Err(PartsError::general(tr!(
                "parts.edge.short",
                index = i + 1,
                len = format!("{:.2}", edge.length),
                min = MIN_EDGE_MM
            )));
        }
    }
    let before = flat_contour(sub).ok_or_else(|| PartsError::general(tr!("parts.edge.open")))?;
    let area = signed_area(&before);
    if area.abs() < 1e-9 {
        return Err(PartsError::general(tr!("parts.edge.degenerate")));
    }

    // Perfil de cada arista, ya en coordenadas del contorno.
    struct Done {
        points: Vec<Point>,
        holes: Vec<Vec<Point>>,
    }
    let mut done: Vec<Option<Done>> = (0..edges.len()).map(|_| None).collect();
    let mut warnings = Vec::new();
    for &(i, role) in jobs {
        let e = edges[i];
        let (ux, uy) = (
            (e.to.x - e.from.x) / e.length,
            (e.to.y - e.from.y) / e.length,
        );
        // Con el contorno antihorario (Y arriba) el interior queda a la izquierda.
        let (nx, ny) = if area > 0.0 { (uy, -ux) } else { (-uy, ux) };
        let at =
            |(s, h): (f64, f64)| Point::new(e.from.x + s * ux + h * nx, e.from.y + s * uy + h * ny);
        let prof = profile(e.length, p, role)?;
        let mut points: Vec<Point> = prof.pts.iter().map(|&q| at(q)).collect();
        if let Some(last) = points.last_mut() {
            *last = e.to;
        }
        let holes = prof
            .holes
            .iter()
            .map(|r| r.iter().map(|&q| at(q)).collect())
            .collect();
        done[i] = Some(Done { points, holes });
    }

    // Se reconstruye el contorno cambiando solo esas aristas.
    let mut out: Vec<PathSeg> = Vec::with_capacity(sub.0.len() + 8 * jobs.len());
    let mut idx = 0;
    let mut cur = match sub.0.first() {
        Some(&PathSeg::MoveTo { to }) => to,
        _ => return Err(PartsError::general(tr!("parts.edge.open"))),
    };
    let start = cur;
    for seg in &sub.0 {
        match *seg {
            PathSeg::MoveTo { .. } => out.push(*seg),
            PathSeg::LineTo { to } | PathSeg::QuadTo { to, .. } | PathSeg::CubicTo { to, .. } => {
                match done.get(idx).and_then(Option::as_ref) {
                    Some(d) => out.extend(d.points.iter().map(|&to| PathSeg::LineTo { to })),
                    None => out.push(*seg),
                }
                idx += 1;
                cur = to;
            }
            PathSeg::Close => {
                // El cierre implícito es la última arista: su último punto lo cierra `Close`.
                if cur.dist(start) > 1e-9
                    && let Some(d) = done.get(idx).and_then(Option::as_ref)
                {
                    let n = d.points.len() - 1;
                    out.extend(d.points[..n].iter().map(|&to| PathSeg::LineTo { to }));
                }
                out.push(PathSeg::Close);
                break;
            }
        }
    }
    let path = BezPath(out);

    // El resultado no debe cruzarse consigo mismo más de lo que ya lo hacía.
    let after = flat_contour(&path).ok_or_else(|| PartsError::general(tr!("parts.edge.open")))?;
    if crossings(&after) > crossings(&before) {
        return Err(PartsError::general(tr!("parts.edge.overlap")));
    }

    // Las ranuras pasantes quedan dentro del contorno, a una distancia mínima de su borde.
    let mut holes = Vec::new();
    for d in done.iter().flatten() {
        for h in &d.holes {
            let n = h.len();
            let clear = h.iter().all(|&c| inside(&after, c))
                && (0..after.points.len()).all(|k| {
                    let (a, b) = (after.points[k], after.points[(k + 1) % after.points.len()]);
                    (0..n).all(|m| seg_seg_dist(a, b, h[m], h[(m + 1) % n]) >= MIN_LAND_MM - 1e-9)
                });
            if !clear {
                return Err(PartsError::field(
                    "offset_mm",
                    tr!("parts.edge.slot_outside", min = MIN_LAND_MM),
                ));
            }
            holes.push(BezPath::from(&Polyline {
                points: h.clone(),
                closed: true,
            }));
        }
    }

    if p.fit_mm != 0.0 {
        warnings.push(tr!("parts.joints.fit_vs_kerf"));
    }
    if p.kind == EdgeJointKind::Dovetail {
        warnings.push(tr!("parts.joints.dovetail_note"));
        if p.width_mm < 4.0 {
            warnings.push(tr!("parts.joints.thin_neck", neck = p.width_mm));
        }
    }
    if p.kind == EdgeJointKind::TabSlot && p.width_mm < p.depth_mm {
        warnings.push(tr!(
            "parts.joints.thin_tab",
            tab = p.width_mm,
            thickness = p.depth_mm
        ));
    }
    Ok(EdgeJointOutcome {
        path,
        holes,
        warnings,
    })
}

/// Pone el macho en la arista `edge_a` de `a` y la hembra en la arista `edge_b` de `b` (contornos
/// distintos), tras comprobar que miden lo mismo. `role_a` es el papel de la primera.
pub fn joint_pair(
    a: (&BezPath, usize),
    b: (&BezPath, usize),
    p: &EdgeJointParams,
    role_a: EdgeRole,
) -> Result<(EdgeJointOutcome, EdgeJointOutcome), PartsError> {
    check_same_length(edge_length(a.0, a.1)?, edge_length(b.0, b.1)?)?;
    let first = apply_edges(a.0, &[(a.1, role_a)], p)?;
    let second = apply_edges(b.0, &[(b.1, role_a.opposite())], p)?;
    Ok((first, second))
}

#[cfg(test)]
mod tests;
