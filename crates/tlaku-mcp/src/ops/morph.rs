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
use tlaku_geom::Join;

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
