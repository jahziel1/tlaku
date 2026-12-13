//! `morph`: apertura y cierre morfológico de **cada objeto por separado**, en su sitio.
//!
//! Un `offset` de una lista de ids funde las piezas que se tocan; para limpiar un rompecabezas o
//! un calco pieza por pieza (quitar astillas, redondear esquinas, tapar rendijas) hacían falta
//! decenas de operaciones. Aquí una sola: la apertura (`offset` hacia adentro y luego hacia
//! afuera) quita lo más angosto que el doble del radio y redondea las esquinas convexas; el cierre
//! (hacia afuera y luego hacia adentro) tapa rendijas más angostas que el doble del radio. Cada
//! objeto conserva su id, su capa y su grupo; los contornos abiertos no se tocan.

use super::clean::set_world_paths;
use super::modify::JoinArg;
use super::{Batch, Effects, FLATTEN_MM, IdList};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_core::Polyline;
use tlaku_core::bezpath::BezPath;
use tlaku_doc::ObjectKind;
use tlaku_geom::{BoolOp, Join, signed_area};

/// Separación o traslape (mm) que se tolera entre vecinos que se tocaban antes de avisar.
const NEIGHBOR_TOL_MM: f64 = 0.05;
/// Con más objetos que esto no se revisan los vecinos (cuesta pares x operaciones booleanas).
const MAX_PAIR_CHECK: usize = 300;
/// Pares que se nombran en el aviso.
const PAIRS_LISTED: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MorphKind {
    /// Shrink then grow: removes slivers and parts narrower than 2 x radius.
    Open,
    /// Grow then shrink: fills gaps and slits narrower than 2 x radius.
    Close,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MorphOp {
    /// Each object is processed alone and changed in place (same id and layer); nothing merges.
    pub ids: IdList,
    pub kind: MorphKind,
    /// Radius in mm, above 0, at most 100.
    pub radius_mm: f64,
    /// Corner style. Default round.
    pub join: Option<JoinArg>,
}

pub(super) fn join_of(j: Option<JoinArg>) -> Join {
    match j.unwrap_or(JoinArg::Round) {
        JoinArg::Round => Join::Round,
        JoinArg::Miter => Join::Miter { limit: 4.0 },
        JoinArg::Bevel => Join::Bevel,
    }
}

/// Hasta `n` ids y cuántos más: `a, b, c (+4 more)`.
pub(super) fn some_ids(ids: &[String], n: usize) -> String {
    if ids.len() > n {
        format!("{} (+{} more)", ids[..n].join(", "), ids.len() - n)
    } else {
        ids.join(", ")
    }
}

/// Contornos de un objeto en el documento: (cerrados, abiertos).
fn closed_and_open(polys: Vec<Polyline>) -> (Vec<Polyline>, Vec<Polyline>) {
    polys.into_iter().partition(|p| p.closed)
}

pub fn morph(b: &mut Batch, p: &MorphOp) -> ToolResult<Effects> {
    if !p.radius_mm.is_finite() || p.radius_mm <= 0.0 || p.radius_mm > 100.0 {
        fail!(
            "radius_mm must be a number above 0 and at most 100 mm (got {}).",
            p.radius_mm
        );
    }
    let r = p.radius_mm;
    let join = join_of(p.join);
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let mut fx = Effects::default();
    let (mut vanished, mut not_vector, mut no_closed) = (Vec::new(), Vec::new(), Vec::new());
    // Región antes y después de cada objeto cambiado, para avisar si vecinos que se tocaban se separan.
    let mut regions: Vec<(String, Vec<Polyline>, Vec<Polyline>)> = Vec::new();
    for i in idx {
        let o = &b.doc.objects[i];
        if !matches!(o.kind, ObjectKind::Vector(_)) {
            not_vector.push(o.id.clone());
            continue;
        }
        let (closed, open) = closed_and_open(o.polylines_with(FLATTEN_MM));
        if closed.is_empty() {
            no_closed.push(o.id.clone());
            continue;
        }
        let out = match p.kind {
            MorphKind::Open => {
                let inner = tlaku_geom::offset(&closed, -r, join, FLATTEN_MM);
                tlaku_geom::offset(&inner, r, join, FLATTEN_MM)
            }
            MorphKind::Close => {
                let outer = tlaku_geom::offset(&closed, r, join, FLATTEN_MM);
                tlaku_geom::offset(&outer, -r, join, FLATTEN_MM)
            }
        };
        if out.is_empty() {
            vanished.push(o.id.clone());
            continue;
        }
        let id = o.id.clone();
        regions.push((id.clone(), closed, out.clone()));
        let paths: Vec<BezPath> = out.iter().chain(&open).map(BezPath::from).collect();
        set_world_paths(&mut b.doc.objects[i], paths);
        fx.changed.push(id);
    }
    if !vanished.is_empty() {
        fx.notes.push(format!(
            "{} object(s) would vanish with radius_mm {r} (everything is narrower than {} mm) and were left unchanged: {}. Use a smaller radius or delete them.",
            vanished.len(),
            r * 2.0,
            some_ids(&vanished, 6)
        ));
    }
    if !not_vector.is_empty() {
        fx.notes.push(format!(
            "{} object(s) are not vector shapes (text, images) and were skipped: {}.",
            not_vector.len(),
            some_ids(&not_vector, 6)
        ));
    }
    if !no_closed.is_empty() {
        fx.notes.push(format!(
            "{} object(s) have no closed contour and were skipped (use close first): {}.",
            no_closed.len(),
            some_ids(&no_closed, 6)
        ));
    }
    if let Some(n) = neighbor_note(&regions) {
        fx.notes.push(n);
    }
    if fx.changed.is_empty() {
        fail!(
            "Nothing was changed: {}",
            fx.notes
                .first()
                .map_or("no object had closed contours.", String::as_str)
        );
    }
    Ok(fx)
}

fn net_area(polys: &[Polyline]) -> f64 {
    polys
        .iter()
        .map(|p| signed_area(&p.points))
        .sum::<f64>()
        .abs()
}

type Box4 = [f64; 4];

fn bbox(polys: &[Polyline]) -> Option<Box4> {
    let mut it = polys.iter().flat_map(|p| p.points.iter());
    let f = it.next()?;
    Some(it.fold([f.x, f.y, f.x, f.y], |b, p| {
        [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]
    }))
}

/// Cuánto se tocan dos regiones: área de `a` engrosada `NEIGHBOR_TOL_MM` que cae sobre `b`
/// (mm2; un borde compartido de L mm da ~ L x tolerancia).
fn contact(a: &[Polyline], b: &[Polyline]) -> f64 {
    let grown = tlaku_geom::offset(a, NEIGHBOR_TOL_MM, Join::Miter { limit: 4.0 }, FLATTEN_MM);
    net_area(&tlaku_geom::boolean(&grown, b, BoolOp::Intersection))
}

/// Traslape más hondo que la tolerancia: área de `a` encogida que cae sobre `b`.
fn deep_overlap(a: &[Polyline], b: &[Polyline]) -> f64 {
    let shrunk = tlaku_geom::offset(a, -NEIGHBOR_TOL_MM, Join::Miter { limit: 4.0 }, FLATTEN_MM);
    net_area(&tlaku_geom::boolean(&shrunk, b, BoolOp::Intersection))
}

/// Aviso si algunos objetos que compartían borde (rompecabezas) ahora tienen hueco o traslape.
/// No cambia el resultado: solo informa.
fn neighbor_note(regions: &[(String, Vec<Polyline>, Vec<Polyline>)]) -> Option<String> {
    if regions.len() < 2 || regions.len() > MAX_PAIR_CHECK {
        return None;
    }
    let margin = NEIGHBOR_TOL_MM + 0.5;
    let boxes: Vec<(Option<Box4>, Option<Box4>)> =
        regions.iter().map(|(_, a, b)| (bbox(a), bbox(b))).collect();
    let near = |x: Option<Box4>, y: Option<Box4>| match (x, y) {
        (Some(x), Some(y)) => {
            x[0] <= y[2] + margin
                && y[0] <= x[2] + margin
                && x[1] <= y[3] + margin
                && y[1] <= x[3] + margin
        }
        _ => false,
    };
    // Un borde compartido de ~1 mm ya cuenta como contacto.
    let min_contact = NEIGHBOR_TOL_MM * 1.0;
    let (mut gaps, mut overlaps): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let (mut n_gaps, mut n_overlaps) = (0usize, 0usize);
    for a in 0..regions.len() {
        for b in (a + 1)..regions.len() {
            if !near(boxes[a].0, boxes[b].0) {
                continue;
            }
            let before = contact(&regions[a].1, &regions[b].1);
            if before < min_contact {
                continue;
            }
            let (ra, rb) = (&regions[a].2, &regions[b].2);
            let pair = format!("{}/{}", regions[a].0, regions[b].0);
            if contact(ra, rb) < before * 0.5 {
                n_gaps += 1;
                if gaps.len() < PAIRS_LISTED {
                    gaps.push(pair);
                }
            } else if deep_overlap(ra, rb) > min_contact {
                n_overlaps += 1;
                if overlaps.len() < PAIRS_LISTED {
                    overlaps.push(pair);
                }
            }
        }
    }
    if n_gaps + n_overlaps == 0 {
        return None;
    }
    let mut parts = Vec::new();
    if n_gaps > 0 {
        parts.push(format!(
            "{n_gaps} pair(s) that shared an edge now have a gap wider than {NEIGHBOR_TOL_MM} mm ({}{})",
            gaps.join(", "),
            if n_gaps > gaps.len() { ", ..." } else { "" }
        ));
    }
    if n_overlaps > 0 {
        parts.push(format!(
            "{n_overlaps} pair(s) that touched now overlap by more than {NEIGHBOR_TOL_MM} mm ({}{})",
            overlaps.join(", "),
            if n_overlaps > overlaps.len() { ", ..." } else { "" }
        ));
    }
    Some(format!(
        "Neighbours moved apart: {}. morph works on each object alone, so pieces that shared an edge (a puzzle) do not follow each other; use a smaller radius_mm or process only the pieces that need it.",
        parts.join("; ")
    ))
}
