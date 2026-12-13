//! `flatten`: aplana el orden de pintado. Un SVG de mapa trae las piezas apiladas y superpuestas
//! (cada una pintada sobre la anterior); para cortarlas hay que dejar a cada una **sin** lo que
//! otra pinta encima. Aquí una sola operación: cada objeto queda como «él menos la unión de los
//! que van después», en su sitio (mismo id, capa y grupo), sin fundir nada. Los que quedan vacíos
//! o con área menor que `min_area_mm2` se quitan y se dice cuáles.
//!
//! Un objeto cuyo SVG de origen no lo rellenaba (`fill:none`: un contorno o una frontera) no tapa
//! nada al pintarse, así que ni se recorta ni recorta a los demás: se queda como está. El relleno
//! de origen lo guarda la importación en `Document.source_fills`; sin dato, el objeto se trata como
//! relleno. Con `unfilled: "cover"` esos objetos se tratan como piezas normales (por ejemplo una
//! ciudad cuyo relleno de origen era `none` pero que en el diseño es una pieza más). Por omisión
//! (`ignore`) se dice, por id, cuál de esos contornos queda encima de un objeto con relleno.

use super::clean::set_world_paths;
use super::morph::some_ids;
use super::{Batch, Effects, FLATTEN_MM, IdList};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_core::Polyline;
use tlaku_core::bezpath::BezPath;
use tlaku_doc::ObjectKind;
use tlaku_geom::{BoolOp, signed_area};

/// Área mínima por omisión (mm2): lo que queda por debajo es una astilla de la resta.
const DEFAULT_MIN_AREA_MM2: f64 = 0.05;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FlattenOp {
    /// Object or group ids in painting order: the last one is on top. Each one keeps only what no
    /// later one covers. Nothing merges; ids, layers and groups stay. Objects imported from an
    /// SVG with fill none (outlines) cover nothing and are left as they are.
    pub ids: IdList,
    /// Objects left with less area than this (mm2) are deleted. Default 0.05.
    pub min_area_mm2: Option<f64>,
    /// What to do with closed objects whose SVG had fill none. `ignore` (default): they cover nothing
    /// and are left as they are (the reply names the ones that sit over a filled object). `cover`:
    /// treat them as normal pieces that paint over the earlier ones (use it when such an object is a
    /// real piece, e.g. a region drawn only as an outline).
    pub unfilled: Option<UnfilledArg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnfilledArg {
    /// Objects with fill none paint over nothing: left as they are (default).
    Ignore,
    /// Objects with fill none are normal pieces: they cover the ones before them.
    Cover,
}

/// Cuántos ids se listan en las notas de piezas vacías.
const LISTED_EMPTIED: usize = 40;

/// Área neta (los exteriores suman, los agujeros restan) de contornos con la convención de
/// `tlaku-geom`.
fn net_area(polys: &[Polyline]) -> f64 {
    polys
        .iter()
        .map(|p| signed_area(&p.points))
        .sum::<f64>()
        .abs()
}

pub fn flatten(b: &mut Batch, p: &FlattenOp) -> ToolResult<Effects> {
    let min_area = match p.min_area_mm2 {
        None => DEFAULT_MIN_AREA_MM2,
        Some(v) if v.is_finite() && (0.0..=1.0e6).contains(&v) => v,
        Some(v) => fail!("min_area_mm2 must be a number from 0 to 1000000 mm2 (got {v})."),
    };
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    if idx.len() < 2 {
        fail!(
            "flatten needs at least 2 objects in painting order (got {}).",
            idx.len()
        );
    }
    let mut fx = Effects::default();
    let mut skipped: Vec<String> = Vec::new();
    let mut outlines: Vec<String> = Vec::new();
    let cover = p.unfilled == Some(UnfilledArg::Cover);
    // Regiones originales (cerradas, soldadas) de los contornos sin relleno y de los demás, para
    // decir cuáles contornos quedan encima de un objeto con relleno.
    let mut loose: Vec<(String, Vec<Polyline>)> = Vec::new();
    let mut filled: Vec<(String, Vec<Polyline>)> = Vec::new();
    // De arriba hacia abajo: `above` es la unión de todo lo que se pinta encima del objeto actual.
    let mut above: Vec<Polyline> = Vec::new();
    let mut emptied: Vec<usize> = Vec::new();
    // Área que le quedó a cada objeto vaciado (mm2) y la que tenía.
    let mut left_areas: Vec<(f64, f64)> = Vec::new();
    for &i in idx.iter().rev() {
        let o = &b.doc.objects[i];
        // Sin relleno en el SVG de origen: no tapa nada, no se toca (salvo con `unfilled: cover`).
        let unfilled = b.doc.source_fills.get(&o.id).is_some_and(|f| f == "none");
        if unfilled && !cover {
            outlines.push(o.id.clone());
            if !matches!(o.kind, ObjectKind::Image(_)) {
                let closed: Vec<Polyline> = o
                    .polylines_with(FLATTEN_MM)
                    .into_iter()
                    .filter(|p| p.closed)
                    .collect();
                if !closed.is_empty() {
                    loose.push((o.id.clone(), tlaku_geom::weld(&closed)));
                }
            }
            continue;
        }
        let all = if matches!(o.kind, ObjectKind::Image(_)) {
            Vec::new()
        } else {
            o.polylines_with(FLATTEN_MM)
        };
        let (closed, open): (Vec<Polyline>, Vec<Polyline>) =
            all.into_iter().partition(|p| p.closed);
        let region = tlaku_geom::weld(&closed);
        if region.is_empty() {
            skipped.push(o.id.clone());
            continue;
        }
        if !cover {
            filled.push((o.id.clone(), region.clone()));
        }
        let rest = if above.is_empty() {
            None
        } else {
            let cut = tlaku_geom::boolean(&region, &above, BoolOp::Difference);
            // Sin solape no se toca el objeto (conserva sus curvas).
            (net_area(&cut) < net_area(&region) - 1e-9).then_some(cut)
        };
        above = tlaku_geom::boolean(&above, &region, BoolOp::Union);
        let Some(rest) = rest else { continue };
        let id = o.id.clone();
        if net_area(&rest) < min_area {
            emptied.push(i);
            left_areas.push((net_area(&rest), net_area(&region)));
            continue;
        }
        let paths: Vec<BezPath> = rest.iter().chain(&open).map(BezPath::from).collect();
        set_world_paths(&mut b.doc.objects[i], paths);
        fx.changed.push(id);
    }
    if !emptied.is_empty() {
        let ids: Vec<String> = emptied
            .iter()
            .map(|&i| b.doc.objects[i].id.clone())
            .collect();
        // Lista completa (con tope) con lo que quedó de cada una, para encontrar la pieza perdida.
        let detail: Vec<String> = ids
            .iter()
            .zip(&left_areas)
            .map(|(id, (left, orig))| format!("{id} ({left:.2} of {orig:.1} mm2 left)"))
            .collect();
        for id in &ids {
            b.release_id(id);
            b.doc.source_fills.remove(id);
        }
        b.remove_indices(&emptied);
        fx.notes.push(format!(
            "{} object(s) were entirely covered (or left under {min_area} mm2) and were deleted: {}. If you expected one of them to survive, undo with tlaku_undo and check the painting order (the LAST id is on top) or lower min_area_mm2.",
            ids.len(),
            some_ids(&detail, LISTED_EMPTIED)
        ));
        fx.deleted = ids;
        if emptied.len() * 2 > idx.len() {
            fx.notes.push(format!(
                "WARNING: flatten emptied {} of {} objects (more than half). If that is not what you wanted, the painting order is probably reversed (the LAST id is on top) or some of these objects are outlines that cover nothing: undo with tlaku_undo and check the order.",
                emptied.len(),
                idx.len()
            ));
        }
    }
    if !outlines.is_empty() {
        outlines.reverse();
        fx.notes.push(format!(
            "{} object(s) came from the SVG with fill none (outline only): they paint over nothing, so they were left as they are and do not cut the others: {}.",
            outlines.len(),
            some_ids(&outlines, 8)
        ));
    }
    if !loose.is_empty() && !filled.is_empty() {
        // Contornos sin relleno que quedan sobre (o dentro de) un objeto con relleno.
        let mut over: Vec<String> = Vec::new();
        for (id, lr) in &loose {
            let hits: Vec<&str> = filled
                .iter()
                .filter(|(_, fr)| {
                    let inter = tlaku_geom::boolean(lr, fr, BoolOp::Intersection);
                    net_area(&inter) > min_area.max(0.05)
                })
                .map(|(fid, _)| fid.as_str())
                .collect();
            if !hits.is_empty() {
                let shown: Vec<String> = hits.iter().take(3).map(|s| (*s).to_string()).collect();
                over.push(format!(
                    "{id} (over {}{})",
                    shown.join(", "),
                    if hits.len() > 3 {
                        format!(" +{} more", hits.len() - 3)
                    } else {
                        String::new()
                    }
                ));
            }
        }
        if !over.is_empty() {
            fx.notes.push(format!(
                "{} closed object(s) with fill none sit over objects that do have fill and were NOT used to cut them, so they remain as loose outlines: {}. If they are real pieces (the SVG just drew them without fill), undo with tlaku_undo and repeat with unfilled \"cover\".",
                over.len(),
                some_ids(&over, 8)
            ));
        }
    }
    if !skipped.is_empty() {
        fx.notes.push(format!(
            "{} object(s) have no closed contour (images, open lines) and were skipped: {}.",
            skipped.len(),
            some_ids(&skipped, 6)
        ));
    }
    if fx.changed.is_empty() && fx.deleted.is_empty() {
        fx.notes
            .push("No object overlaps a later one; nothing changed.".to_string());
    }
    Ok(fx)
}
