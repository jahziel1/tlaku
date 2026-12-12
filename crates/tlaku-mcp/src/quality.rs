//! Revisión "¿se puede cortar?" (`tlaku_check_design`): contornos abiertos, duplicados, islas,
//! fuera de la cama, tamaños mínimos contra el grosor y el kerf, segmentos diminutos y
//! autointersecciones.
//!
//! Solo lee el documento. Cada aviso trae una sugerencia de arreglo en texto y, cuando existe,
//! una operación de `tlaku_apply_ops` lista para usar (`fix_op`).
//!
//! **Ancho mínimo real:** además de la caja de cada contorno (agujeros y piezas pequeñas), se
//! buscan los cuellos y tiras angostas con una apertura morfológica: se encoge la pieza `r` mm
//! (offset negativo), se vuelve a inflar `r` y lo que no regresó es más angosto que `2 r`
//! (`narrow_spots`). Para no confundir las esquinas con cuellos, el resto se encoge un poco más y
//! solo cuenta lo que sobrevive (las esquinas rectas dejan restos de radio 0,17 r). Se repite con
//! `r` a la mitad para cazar también los cuellos mucho más finos.

use crate::describe::{bbox_of, layer_name, r3};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use tlaku_core::bezpath::PathSeg;
use tlaku_core::{Point, Polyline};
use tlaku_doc::{DesignObject, Document, LayerMode, ObjectKind};

/// Tolerancia (mm) con que se aplanan las curvas para revisar.
const FLATTEN_MM: f64 = 0.02;
/// Huecos de contorno que `close` cierra sin pedir tolerancia (su valor por omisión) y su máximo.
const CLOSE_DEFAULT_MM: f64 = 0.1;
const CLOSE_MAX_MM: f64 = 10.0;
/// Segmentos más cortos que esto (mm) no los distingue un láser.
const TINY_SEGMENT_MM: f64 = 0.05;
/// Cuántos segmentos diminutos hacen falta para avisar, y para subir de nivel.
const TINY_MIN_COUNT: usize = 5;
const TINY_WARN_COUNT: usize = 20;
/// Topes de trabajo (el diseño de un agente puede ser enorme).
const MAX_DEDUPE_POINTS: usize = 150_000;
const MAX_NESTING_PATHS: usize = 4_000;
const MAX_CROSSING_SEGMENTS: usize = 800;
const MAX_CROSSING_PAIRS: u64 = 30_000_000;
/// Radio más chico (mm) con que se busca un cuello: por debajo ya no es cortable.
const NECK_MIN_RADIUS_MM: f64 = 0.05;
/// Puntos de una capa por encima de los cuales no se mide el ancho (cada paso hace varios offsets).
const MAX_NECK_POINTS: usize = 40_000;
/// Cuellos que se citan en el mensaje de un objeto.
const NECK_LISTED: usize = 3;
/// Avisos que se devuelven como máximo (los conteos son de todos).
pub const MAX_ISSUES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// An operation for `tlaku_apply_ops` (same fields as in that tool), ready to send as is.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FixOp {
    /// `close`, `delete`, `transform` or `simplify`.
    pub op: String,
    pub ids: Vec<String>,
    /// For `close`: the largest gap in mm it will close. For `simplify`: the tolerance in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tolerance_mm: Option<f64>,
    /// For `transform`: move by `[dx, dy]` mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_mm: Option<[f64; 2]>,
    /// For `transform`: fit into `[x, y, w, h]` mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_into: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Issue {
    pub severity: Severity,
    /// Stable code: `open_contour`, `duplicate`, `shared_edge`, `island`, `outside_bed`, `too_small`,
    /// `narrow_neck`, `tiny_segments`, `self_intersection`, `layer_not_output`, `empty`.
    pub code: String,
    pub message: String,
    /// Objects involved.
    pub objects: Vec<String>,
    /// Layer name, when the issue belongs to one layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Where to look `[x, y]` in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_mm: Option<[f64; 2]>,
    /// What to do about it, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// The same fix as a ready-to-send operation, when one exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_op: Option<FixOp>,
}

pub struct CheckParams<'a> {
    /// Solo estos objetos (índices en `doc.objects`); `None` = todos.
    pub only: Option<&'a HashSet<usize>>,
    pub bed_mm: [f64; 2],
    pub material_thickness_mm: Option<f64>,
    pub kerf_mm: Option<f64>,
    /// Ancho mínimo (mm) que debe tener cualquier parte de una pieza de corte. Por omisión, el
    /// grosor del material, o el doble del kerf si solo hay kerf.
    pub min_width_mm: Option<f64>,
}

pub struct Report {
    pub issues: Vec<Issue>,
    pub objects_checked: usize,
    pub layers_checked: Vec<String>,
    pub limitations: Vec<String>,
}

/// Una polilínea de un objeto, en milímetros del documento.
struct Piece {
    obj: usize,
    poly: Polyline,
}

fn length(p: &Polyline) -> f64 {
    let mut total: f64 = p.points.windows(2).map(|w| w[0].dist(w[1])).sum();
    if p.closed
        && p.points.len() > 2
        && let (Some(a), Some(b)) = (p.points.first(), p.points.last())
    {
        total += a.dist(*b);
    }
    total
}

fn box_of(points: &[Point]) -> Option<[f64; 4]> {
    let first = points.first()?;
    let mut b = [first.x, first.y, first.x, first.y];
    for p in points {
        b[0] = b[0].min(p.x);
        b[1] = b[1].min(p.y);
        b[2] = b[2].max(p.x);
        b[3] = b[3].max(p.y);
    }
    Some(b)
}

fn drawn_geometry(o: &DesignObject) -> bool {
    matches!(o.kind, ObjectKind::Vector(_) | ObjectKind::Text(_))
}

/// ¿Cruzan de verdad (no solo se tocan) los segmentos ab y cd? Devuelve el punto.
fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let o = |p: Point, q: Point, r: Point| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let (d1, d2) = (o(c, d, a), o(c, d, b));
    let (d3, d4) = (o(a, b, c), o(a, b, d));
    if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
        let t = d1 / (d1 - d2);
        Some(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t))
    } else {
        None
    }
}

/// Cruces de un contorno consigo mismo: cuántos y el primero.
fn self_crossings(poly: &Polyline) -> (usize, Option<Point>) {
    let pts = &poly.points;
    let n = pts.len();
    let segs = if poly.closed { n } else { n.saturating_sub(1) };
    let at = |i: usize| (pts[i], pts[(i + 1) % n]);
    let (mut count, mut first) = (0usize, None);
    for i in 0..segs {
        for j in (i + 2)..segs {
            if poly.closed && i == 0 && j == segs - 1 {
                continue;
            }
            let ((a, b), (c, d)) = (at(i), at(j));
            if let Some(p) = crossing(a, b, c, d) {
                count += 1;
                first.get_or_insert(p);
            }
        }
    }
    (count, first)
}

/// Un tramo más angosto que el mínimo: dónde y qué tan ancho (aprox.).
#[derive(Debug, Clone, Copy)]
pub struct NarrowSpot {
    pub at: Point,
    pub width_mm: f64,
}

fn signed_area(p: &Polyline) -> f64 {
    let n = p.points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p.points[i], p.points[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        / 2.0
}

/// Radio del mayor círculo que cabe dentro de `outer` (aprox., por búsqueda binaria sobre el
/// offset negativo), con tope en `limit`.
fn inscribed_radius(outer: &Polyline, limit: f64, tol: f64) -> f64 {
    let region = std::slice::from_ref(outer);
    let (mut lo, mut hi) = (0.0_f64, limit);
    for _ in 0..9 {
        let mid = (lo + hi) / 2.0;
        if tlaku_geom::offset(region, -mid, tlaku_geom::Join::Round, tol).is_empty() {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo
}

/// Cuellos, tiras y puntas más angostas que `min_width` mm en la región que forman `polys`
/// (contornos cerrados con huecos por la regla par-impar). Ver el encabezado del archivo.
pub fn narrow_spots(polys: &[Polyline], min_width: f64) -> Vec<NarrowSpot> {
    let mut found: Vec<NarrowSpot> = Vec::new();
    // Un pelo menos que la mitad: una pieza de justo el mínimo no debe avisar.
    let mut r = 0.97 * min_width / 2.0;
    while r >= NECK_MIN_RADIUS_MM {
        let tol = (r / 20.0).clamp(0.002, 0.01);
        let eroded = tlaku_geom::offset(polys, -r, tlaku_geom::Join::Round, tol);
        let opened = tlaku_geom::offset(&eroded, r, tlaku_geom::Join::Round, tol);
        let residue = tlaku_geom::boolean(polys, &opened, tlaku_geom::BoolOp::Difference);
        // Las esquinas dejan restos de radio inscrito <= 0,17 r; lo angosto de verdad, más.
        let eps = 0.4 * r;
        let core = tlaku_geom::offset(&residue, -eps, tlaku_geom::Join::Round, tol);
        for outer in core.iter().filter(|c| c.closed && signed_area(c) > 0.0) {
            let Some(b) = box_of(&outer.points) else {
                continue;
            };
            let at = Point::new((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let rho = inscribed_radius(outer, 2.0 * r, tol);
            let width = 2.0 * (eps + rho);
            match found
                .iter_mut()
                .find(|f| f.at.dist(at) < min_width.max(2.0 * r))
            {
                // El mismo cuello visto a otra escala: se queda la medida más fina.
                Some(f) => {
                    if width < f.width_mm {
                        *f = NarrowSpot {
                            at,
                            width_mm: width,
                        };
                    }
                }
                None => found.push(NarrowSpot {
                    at,
                    width_mm: width,
                }),
            }
        }
        r /= 2.0;
    }
    found
}

fn point_in_object(polys: &[&Polyline], p: Point) -> bool {
    // Par-impar sobre todos los contornos cerrados del objeto.
    let mut inside = false;
    for poly in polys {
        let pts = &poly.points;
        let n = pts.len();
        let mut j = n - 1;
        for i in 0..n {
            let (a, b) = (pts[i], pts[j]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

fn ids_of(doc: &Document, objs: &[usize]) -> Vec<String> {
    objs.iter().map(|&i| doc.objects[i].id.clone()).collect()
}

pub fn check(doc: &Document, p: &CheckParams) -> Report {
    let mut issues: Vec<Issue> = Vec::new();
    let mut limitations: Vec<String> = Vec::new();
    let in_scope = |i: usize| p.only.is_none_or(|s| s.contains(&i));
    let live: Vec<usize> = doc
        .objects
        .iter()
        .enumerate()
        .filter(|(i, o)| in_scope(*i) && !o.hidden)
        .map(|(i, _)| i)
        .collect();

    if live.is_empty() {
        issues.push(Issue {
            severity: Severity::Info,
            code: "empty".into(),
            message: "There is nothing to check: no visible objects.".into(),
            objects: vec![],
            layer: None,
            location_mm: None,
            fix: None,
            fix_op: None,
        });
        return Report {
            issues,
            objects_checked: 0,
            layers_checked: vec![],
            limitations,
        };
    }

    // Geometría aplanada de cada objeto con trazo (en mm del documento).
    let mut pieces_by_layer: BTreeMap<(u8, u8, u8), Vec<Piece>> = BTreeMap::new();
    for &i in &live {
        let o = &doc.objects[i];
        if !drawn_geometry(o) {
            continue;
        }
        let Some(layer) = doc.layer(o.layer) else {
            continue;
        };
        if !matches!(layer.mode, LayerMode::Line | LayerMode::Fill) {
            continue;
        }
        let entry = pieces_by_layer
            .entry((o.layer.0, o.layer.1, o.layer.2))
            .or_default();
        for poly in o.polylines_with(FLATTEN_MM) {
            if poly.points.len() >= 2 {
                entry.push(Piece { obj: i, poly });
            }
        }
    }
    let layer_of = |key: &(u8, u8, u8)| tlaku_core::Rgb(key.0, key.1, key.2);
    let mut layers_checked = Vec::new();

    // --- capas que no salen ------------------------------------------------------------------
    for l in &doc.layers {
        let objs: Vec<usize> = live
            .iter()
            .copied()
            .filter(|&i| doc.objects[i].layer == l.color)
            .collect();
        if !l.output && !objs.is_empty() {
            issues.push(Issue {
                severity: Severity::Warning,
                code: "layer_not_output".into(),
                message: format!(
                    "Layer '{}' has {} object(s) but its output switch is off: they will not be cut or engraved.",
                    l.name,
                    objs.len()
                ),
                objects: ids_of(doc, &objs),
                layer: Some(l.name.clone()),
                location_mm: None,
                fix: Some("Turn the layer's output on in Tlaku (layer list), or move the objects to an output layer with the set_layer op.".into()),
                fix_op: None,
            });
        }
    }

    // --- fuera de la cama ---------------------------------------------------------------------
    let [bw, bh] = p.bed_mm;
    let eps = 1e-6;
    for &i in &live {
        let o = &doc.objects[i];
        if doc.layer(o.layer).is_some_and(|l| !l.output) {
            continue;
        }
        let Some(b) = o.bounds_with_copies() else {
            continue;
        };
        let (min, max) = (b.min, b.max);
        if min.x >= -eps && min.y >= -eps && max.x <= bw + eps && max.y <= bh + eps {
            continue;
        }
        let (w, h) = (max.x - min.x, max.y - min.y);
        let too_big = w > bw + eps || h > bh + eps;
        let dx = if min.x < -eps {
            -min.x
        } else if max.x > bw + eps {
            bw - max.x
        } else {
            0.0
        };
        let dy = if min.y < -eps {
            -min.y
        } else if max.y > bh + eps {
            bh - max.y
        } else {
            0.0
        };
        let fix_op = if too_big {
            FixOp {
                op: "transform".into(),
                ids: vec![o.id.clone()],
                tolerance_mm: None,
                move_mm: None,
                fit_into: Some([0.0, 0.0, bw, bh]),
            }
        } else {
            FixOp {
                op: "transform".into(),
                ids: vec![o.id.clone()],
                tolerance_mm: None,
                move_mm: Some([r3(dx), r3(dy)]),
                fit_into: None,
            }
        };
        issues.push(Issue {
            severity: Severity::Error,
            code: "outside_bed".into(),
            message: format!(
                "Object '{}' ({} x {} mm, box {:?}) is not inside the bed (0,0)-({bw},{bh}) mm.",
                o.id,
                r3(w),
                r3(h),
                bbox_of(&b)
            ),
            objects: vec![o.id.clone()],
            layer: Some(layer_name(doc, o.layer)),
            location_mm: Some([r3((min.x + max.x) / 2.0), r3((min.y + max.y) / 2.0)]),
            fix: Some(if too_big {
                format!(
                    "It is larger than the bed: scale it down with transform fit_into [0, 0, {bw}, {bh}], or split the design."
                )
            } else {
                format!("Move it inside the bed with transform move_mm [{}, {}].", r3(dx), r3(dy))
            }),
            fix_op: Some(fix_op),
        });
    }

    let mut neck_skipped = false;
    // --- por capa: abiertos, duplicados, islas y tamaños --------------------------------------
    for (key, pieces) in &pieces_by_layer {
        let color = layer_of(key);
        let Some(layer) = doc.layer(color) else {
            continue;
        };
        let lname = layer.name.clone();
        layers_checked.push(lname.clone());
        let cutting = layer.mode == LayerMode::Line;

        // Contornos abiertos.
        let mut open: BTreeMap<usize, (usize, f64, bool)> = BTreeMap::new(); // obj -> (n, max_gap, all <= default)
        for pc in pieces {
            if pc.poly.closed {
                continue;
            }
            let pts = &pc.poly.points;
            let gap = pts[0].dist(pts[pts.len() - 1]);
            let e = open.entry(pc.obj).or_insert((0, 0.0, true));
            e.0 += 1;
            e.1 = e.1.max(gap);
            // Con menos de 3 puntos `close` no las toca: es una línea suelta.
            let closable = pts.len() >= 3
                && !tlaku_geom::close_paths(std::slice::from_ref(&pc.poly), CLOSE_DEFAULT_MM)
                    .iter()
                    .any(|q| !q.closed);
            e.2 &= closable;
        }
        for (obj, (n, max_gap, default_ok)) in open {
            let o = &doc.objects[obj];
            let can_with_max = max_gap <= CLOSE_MAX_MM;
            let (severity, fix, fix_op) = if default_ok {
                (
                    if cutting {
                        Severity::Error
                    } else {
                        Severity::Warning
                    },
                    "Close the contour(s) with the close op (default tolerance).".to_string(),
                    Some(FixOp {
                        op: "close".into(),
                        ids: vec![o.id.clone()],
                        tolerance_mm: None,
                        move_mm: None,
                        fit_into: None,
                    }),
                )
            } else if can_with_max {
                let tol = ((max_gap * 100.0).ceil() / 100.0).max(CLOSE_DEFAULT_MM);
                (
                    Severity::Warning,
                    format!(
                        "The gap is {} mm: close it with the close op and tolerance_mm {tol} if it should be closed, or ignore it if the line is meant to stay open (a mark, not a cut shape).",
                        r3(max_gap)
                    ),
                    Some(FixOp {
                        op: "close".into(),
                        ids: vec![o.id.clone()],
                        tolerance_mm: Some(tol),
                        move_mm: None,
                        fit_into: None,
                    }),
                )
            } else {
                (
                    Severity::Warning,
                    format!(
                        "The ends are {} mm apart (more than the {CLOSE_MAX_MM} mm that close can bridge) or the contour has fewer than 3 points. Redraw it closed if it must cut a shape; ignore it if it is a mark.",
                        r3(max_gap)
                    ),
                    None,
                )
            };
            let what = if cutting {
                "a cut needs closed shapes to free a piece"
            } else {
                "a fill layer only engraves closed shapes, so it will be skipped"
            };
            issues.push(Issue {
                severity,
                code: "open_contour".into(),
                message: format!(
                    "Object '{}' has {n} open contour(s) in layer '{lname}' (largest end gap {} mm): {what}.",
                    o.id,
                    r3(max_gap)
                ),
                objects: vec![o.id.clone()],
                layer: Some(lname.clone()),
                location_mm: o.bounds().map(|b| {
                    [r3((b.min.x + b.max.x) / 2.0), r3((b.min.y + b.max.y) / 2.0)]
                }),
                fix: Some(fix),
                fix_op,
            });
        }

        // Duplicados y tramos compartidos.
        let total_points: usize = pieces.iter().map(|pc| pc.poly.points.len()).sum();
        if total_points > MAX_DEDUPE_POINTS {
            limitations.push(format!(
                "Layer '{lname}' has {total_points} points: duplicate and shared-edge detection was skipped (limit {MAX_DEDUPE_POINTS})."
            ));
        } else {
            let polys: Vec<Polyline> = pieces.iter().map(|pc| pc.poly.clone()).collect();
            let res = tlaku_geom::dedupe_paths(&polys, 0.01);
            let mut lost: BTreeMap<usize, (f64, f64)> = BTreeMap::new(); // obj -> (lost, total)
            for (i, pc) in pieces.iter().enumerate() {
                let orig = length(&pc.poly);
                let kept: f64 = res
                    .paths
                    .iter()
                    .zip(&res.origin)
                    .filter(|(_, o)| **o == i)
                    .map(|(q, _)| length(q))
                    .sum();
                let e = lost.entry(pc.obj).or_insert((0.0, 0.0));
                e.1 += orig;
                if res.changed[i] {
                    e.0 += (orig - kept).max(0.0);
                }
            }
            for (obj, (gone, total)) in lost {
                if gone <= 0.05 {
                    continue;
                }
                let o = &doc.objects[obj];
                let whole = total > 0.0 && gone / total >= 0.9;
                let (severity, code, message, fix, fix_op) = if whole {
                    (
                        Severity::Error,
                        "duplicate",
                        format!(
                            "Object '{}' lies on top of other geometry in layer '{lname}' ({} of {} mm): the laser would cut it twice.",
                            o.id,
                            r3(gone),
                            r3(total)
                        ),
                        "Delete the duplicate (the earlier object keeps the line).".to_string(),
                        Some(FixOp {
                            op: "delete".into(),
                            ids: vec![o.id.clone()],
                            tolerance_mm: None,
                            move_mm: None,
                            fit_into: None,
                        }),
                    )
                } else {
                    (
                        Severity::Warning,
                        "shared_edge",
                        format!(
                            "Object '{}' shares {} mm of its outline with other geometry in layer '{lname}': that stretch would be cut twice.",
                            o.id,
                            r3(gone)
                        ),
                        "Merge the touching shapes with the boolean op (union), or move the shapes apart / remove the repeated edge, so every line exists once.".to_string(),
                        None,
                    )
                };
                issues.push(Issue {
                    severity,
                    code: code.into(),
                    message,
                    objects: vec![o.id.clone()],
                    layer: Some(lname.clone()),
                    location_mm: o
                        .bounds()
                        .map(|b| [r3((b.min.x + b.max.x) / 2.0), r3((b.min.y + b.max.y) / 2.0)]),
                    fix: Some(fix),
                    fix_op,
                });
            }
        }

        // Islas y tamaños mínimos (solo contornos cerrados de una capa de corte).
        if !cutting {
            continue;
        }
        let closed: Vec<&Piece> = pieces
            .iter()
            .filter(|pc| pc.poly.closed && pc.poly.points.len() >= 3)
            .collect();
        if closed.is_empty() {
            continue;
        }
        if closed.len() > MAX_NESTING_PATHS {
            limitations.push(format!(
                "Layer '{lname}' has {} closed contours: island and minimum-size checks were skipped (limit {MAX_NESTING_PATHS}).",
                closed.len()
            ));
            continue;
        }
        let polys: Vec<Polyline> = closed.iter().map(|pc| pc.poly.clone()).collect();
        let depth = tlaku_geom::nesting_depth(&polys);
        // Una isla es material suelto dentro de un hueco **del mismo objeto** (el centro de una
        // «O»). Piezas que son objetos aparte (un rompecabezas dentro de su marco) no cuentan:
        // son partes separadas a propósito. Por eso la anidación se mide dentro de cada objeto.
        let mut islands: BTreeMap<usize, (usize, Point)> = BTreeMap::new();
        if cutting && layer.output {
            let mut by_obj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (i, pc) in closed.iter().enumerate() {
                by_obj.entry(pc.obj).or_default().push(i);
            }
            for (obj, members) in by_obj {
                if members.len() < 3 {
                    continue;
                }
                let own: Vec<Polyline> = members.iter().map(|&i| closed[i].poly.clone()).collect();
                let own_depth = tlaku_geom::nesting_depth(&own);
                for (k, &i) in members.iter().enumerate() {
                    if own_depth[k] >= 2 && own_depth[k].is_multiple_of(2) {
                        let b = box_of(&closed[i].poly.points).unwrap_or([0.0; 4]);
                        let c = Point::new((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
                        let e = islands.entry(obj).or_insert((0, c));
                        e.0 += 1;
                    }
                }
            }
        }
        for (obj, (n, at)) in islands {
            let o = &doc.objects[obj];
            issues.push(Issue {
                severity: Severity::Warning,
                code: "island".into(),
                message: format!(
                    "Object '{}' has {n} piece(s) inside a hole in layer '{lname}' (like the center of an 'O'): once cut they are loose and fall out.",
                    o.id
                ),
                objects: vec![o.id.clone()],
                layer: Some(lname.clone()),
                location_mm: Some([r3(at.x), r3(at.y)]),
                fix: Some("If the piece must stay attached (a stencil), add a thin bridge: add_shape a small rect across the hole's ring, then boolean union it with the shapes. If it is meant to be a separate loose part, ignore this.".into()),
                fix_op: None,
            });
        }

        // Piezas y agujeros más chicos que el material permite.
        let kerf = p
            .kerf_mm
            .filter(|k| k.is_finite() && *k > 0.0)
            .unwrap_or(0.0);
        let thick = p
            .material_thickness_mm
            .filter(|t| t.is_finite() && *t > 0.0);
        let mut small_objs: HashSet<usize> = HashSet::new();
        if thick.is_some() || kerf > 0.0 {
            let mut small: BTreeMap<usize, Vec<(f64, bool, bool)>> = BTreeMap::new(); // (size, hole, vanishes)
            for (i, pc) in closed.iter().enumerate() {
                let Some(b) = box_of(&pc.poly.points) else {
                    continue;
                };
                let side = (b[2] - b[0]).min(b[3] - b[1]);
                let hole = depth[i] % 2 == 1;
                // El corte quita `kerf`: la pieza queda más chica y el agujero más grande.
                let eff = if hole { side + kerf } else { side - kerf };
                let vanishes = !hole && eff <= 0.0;
                let limit = thick.map_or(0.0, |t| if hole { 1.5 * t } else { t });
                if vanishes || (thick.is_some() && eff < limit) {
                    small
                        .entry(pc.obj)
                        .or_default()
                        .push((side, hole, vanishes));
                }
            }
            for (obj, list) in small {
                small_objs.insert(obj);
                let o = &doc.objects[obj];
                let vanish = list.iter().any(|x| x.2);
                let pieces_n = list.iter().filter(|x| !x.1).count();
                let holes_n = list.iter().filter(|x| x.1).count();
                let min_side = list.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
                let rule = thick.map_or(String::new(), |t| {
                    format!(
                        " Rule of thumb: pieces at least {} mm (1x the material) and holes at least {} mm (1.5x) wide{}.",
                        r3(t),
                        r3(1.5 * t),
                        if kerf > 0.0 {
                            format!(", counting the {} mm kerf", r3(kerf))
                        } else {
                            String::new()
                        }
                    )
                });
                issues.push(Issue {
                    severity: if vanish { Severity::Error } else { Severity::Warning },
                    code: "too_small".into(),
                    message: format!(
                        "Object '{}' has {pieces_n} piece(s) and {holes_n} hole(s) in layer '{lname}' too small for the material (smallest box side {} mm){}.{rule}",
                        o.id,
                        r3(min_side),
                        if vanish { "; a piece narrower than the kerf disappears when cut" } else { "" }
                    ),
                    objects: vec![o.id.clone()],
                    layer: Some(lname.clone()),
                    location_mm: o.bounds().map(|b| {
                        [r3((b.min.x + b.max.x) / 2.0), r3((b.min.y + b.max.y) / 2.0)]
                    }),
                    fix: Some("Make the feature bigger (transform scale or redraw), or accept that it may break or burn out.".into()),
                    fix_op: None,
                });
            }
        }

        // Cuellos y tiras angostas: el ancho real, no la caja.
        let min_width = p
            .min_width_mm
            .filter(|w| w.is_finite() && *w > 0.0)
            .or(thick)
            .or((kerf > 0.0).then_some(2.0 * kerf));
        if let Some(min_width) = min_width {
            let total_points: usize = polys.iter().map(|q| q.points.len()).sum();
            if total_points > MAX_NECK_POINTS {
                limitations.push(format!(
                    "Layer '{lname}' has {total_points} points: the narrow-neck check was skipped (limit {MAX_NECK_POINTS})."
                ));
            } else {
                // Lo que queda tras el corte mide `ancho - kerf`.
                let spots = narrow_spots(&polys, min_width + kerf);
                let mut per_obj: BTreeMap<usize, Vec<NarrowSpot>> = BTreeMap::new();
                for sp in spots {
                    // Dueño del tramo: el objeto más chico (por caja) que contiene el punto.
                    let mut owner: Option<(usize, f64)> = None;
                    for obj in closed
                        .iter()
                        .map(|pc| pc.obj)
                        .collect::<std::collections::BTreeSet<_>>()
                    {
                        let mine: Vec<&Polyline> = closed
                            .iter()
                            .filter(|pc| pc.obj == obj)
                            .map(|pc| &pc.poly)
                            .collect();
                        if !point_in_object(&mine, sp.at) {
                            continue;
                        }
                        let area = doc.objects[obj]
                            .bounds()
                            .map_or(f64::INFINITY, |b| (b.max.x - b.min.x) * (b.max.y - b.min.y));
                        if owner.is_none_or(|(_, a)| area < a) {
                            owner = Some((obj, area));
                        }
                    }
                    if let Some((obj, _)) = owner
                        && !small_objs.contains(&obj)
                    {
                        per_obj.entry(obj).or_default().push(sp);
                    }
                }
                for (obj, mut list) in per_obj {
                    list.sort_by(|a, b| a.width_mm.total_cmp(&b.width_mm));
                    let o = &doc.objects[obj];
                    let narrowest = list[0];
                    let vanish = kerf > 0.0 && narrowest.width_mm <= kerf;
                    let others: Vec<String> = list
                        .iter()
                        .skip(1)
                        .take(NECK_LISTED - 1)
                        .map(|s| {
                            format!("~{} mm at [{}, {}]", r3(s.width_mm), r3(s.at.x), r3(s.at.y))
                        })
                        .collect();
                    issues.push(Issue {
                        severity: if vanish { Severity::Error } else { Severity::Warning },
                        code: "narrow_neck".into(),
                        message: format!(
                            "Object '{}' has {} spot(s) in layer '{lname}' narrower than {} mm{}: the narrowest is about {} mm at [{}, {}] mm{}{}. Thin necks and strips break, burn through or snap after cutting.",
                            o.id,
                            list.len(),
                            r3(min_width),
                            if kerf > 0.0 {
                                format!(" (counting the {} mm kerf)", r3(kerf))
                            } else {
                                String::new()
                            },
                            r3(narrowest.width_mm),
                            r3(narrowest.at.x),
                            r3(narrowest.at.y),
                            if others.is_empty() {
                                String::new()
                            } else {
                                format!("; also {}", others.join(", "))
                            },
                            if vanish { "; it is narrower than the kerf and disappears when cut" } else { "" }
                        ),
                        objects: vec![o.id.clone()],
                        layer: Some(lname.clone()),
                        location_mm: Some([r3(narrowest.at.x), r3(narrowest.at.y)]),
                        fix: Some(format!(
                            "Widen the narrow part to at least {} mm (redraw it thicker, or grow the whole shape with the offset op), \
                             round the notch that creates it, or accept the risk. Pass a smaller min_width_mm if a thin part is intended.",
                            r3(min_width)
                        )),
                        fix_op: None,
                    });
                }
            }
        } else {
            neck_skipped = true;
        }
    }

    // --- segmentos diminutos --------------------------------------------------------------------
    for &i in &live {
        let o = &doc.objects[i];
        if !matches!(o.kind, ObjectKind::Vector(_)) {
            continue;
        }
        let mut count = 0usize;
        let mut at = None;
        for path in o.curves() {
            let mut last: Option<Point> = None;
            for seg in &path.0 {
                let to = match seg {
                    PathSeg::MoveTo { to } => {
                        last = Some(*to);
                        continue;
                    }
                    PathSeg::Close => continue,
                    PathSeg::LineTo { to }
                    | PathSeg::QuadTo { to, .. }
                    | PathSeg::CubicTo { to, .. } => *to,
                };
                if let Some(prev) = last
                    && prev.dist(to) < TINY_SEGMENT_MM
                {
                    count += 1;
                    at.get_or_insert(prev);
                }
                last = Some(to);
            }
        }
        if count >= TINY_MIN_COUNT {
            issues.push(Issue {
                severity: if count >= TINY_WARN_COUNT { Severity::Warning } else { Severity::Info },
                code: "tiny_segments".into(),
                message: format!(
                    "Object '{}' has {count} segment(s) shorter than {TINY_SEGMENT_MM} mm: the laser cannot follow them and the machine may stutter.",
                    o.id
                ),
                objects: vec![o.id.clone()],
                layer: Some(layer_name(doc, o.layer)),
                location_mm: at.map(|p| [r3(p.x), r3(p.y)]),
                fix: Some("Run the simplify op on it (fewer nodes, within 0.05 mm). For a traced image you can also trace again with a higher smoothing or speckle_px.".into()),
                fix_op: Some(FixOp {
                    op: "simplify".into(),
                    ids: vec![o.id.clone()],
                    tolerance_mm: Some(0.05),
                    move_mm: None,
                    fit_into: None,
                }),
            });
        }
    }

    // --- autointersecciones --------------------------------------------------------------------
    let mut budget = MAX_CROSSING_PAIRS;
    let mut skipped_cross = false;
    let mut crossings: BTreeMap<usize, (usize, Option<Point>)> = BTreeMap::new();
    'outer: for pieces in pieces_by_layer.values() {
        for pc in pieces {
            if !matches!(doc.objects[pc.obj].kind, ObjectKind::Vector(_)) {
                continue;
            }
            let n = pc.poly.points.len();
            if n > MAX_CROSSING_SEGMENTS {
                skipped_cross = true;
                continue;
            }
            let pairs = (n as u64) * (n as u64) / 2;
            if pairs > budget {
                skipped_cross = true;
                break 'outer;
            }
            budget -= pairs;
            let (c, at) = self_crossings(&pc.poly);
            if c > 0 {
                let e = crossings.entry(pc.obj).or_insert((0, None));
                e.0 += c;
                if e.1.is_none() {
                    e.1 = at;
                }
            }
        }
    }
    for (obj, (c, at)) in crossings {
        let o = &doc.objects[obj];
        issues.push(Issue {
            severity: Severity::Warning,
            code: "self_intersection".into(),
            message: format!(
                "Object '{}' has a contour that crosses itself {c} time(s): it cuts the crossing twice and fills unevenly.",
                o.id
            ),
            objects: vec![o.id.clone()],
            layer: Some(layer_name(doc, o.layer)),
            location_mm: at.map(|p| [r3(p.x), r3(p.y)]),
            fix: Some("Redraw the shape without the loop, or split it in simple closed shapes and union them with the boolean op.".into()),
            fix_op: None,
        });
    }
    if skipped_cross {
        limitations.push(format!(
            "Self-intersection was not checked on contours with more than {MAX_CROSSING_SEGMENTS} segments (or past the work budget)."
        ));
    }
    if neck_skipped {
        limitations.push(
            "The narrow-neck check (true minimum width of each piece) did not run: pass min_width_mm, material_thickness_mm or kerf_mm."
                .into(),
        );
    }
    limitations.push(
        "Pieces and holes are also checked against their bounding box. Narrow necks are found down to about 0.1 mm and sharp tips (under 50 degrees) count as narrow. Text objects are not checked for self-intersections (single-line fonts cross themselves on purpose)."
            .into(),
    );

    // Errores primero, luego avisos y notas; dentro de cada nivel, el orden en que se hallaron.
    issues.sort_by_key(|i| match i.severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    });
    Report {
        issues,
        objects_checked: live.len(),
        layers_checked,
        limitations,
    }
}
