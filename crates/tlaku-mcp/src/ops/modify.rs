//! Operaciones que cambian objetos que ya existen (o los combinan): `transform`, `boolean`,
//! `offset`, `close`, `delete`, `duplicate`, `set_layer`.

use super::clean::set_world_paths;
use super::morph::{join_of, some_ids};
use super::{Batch, Effects, FLATTEN_MM, IdList, new_object};
use crate::describe::subpaths;
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, resolve_layer};
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::HashSet;
use tlaku_core::bezpath::{BezPath, PathSeg};
use tlaku_core::{Bounds, Point, Polyline};
use tlaku_doc::affine::{self, Transform};
use tlaku_doc::{DesignObject, ObjectKind, VectorObject};
use tlaku_geom::BoolOp;

// ---------------------------------------------------------------------------------------------
// Ayudas comunes
// ---------------------------------------------------------------------------------------------

impl Batch<'_> {
    /// Como `targets`, pero rechaza los objetos bloqueados por el usuario.
    pub(super) fn mutable_targets(&self, refs: &[String]) -> ToolResult<Vec<usize>> {
        let idx = self.targets(refs)?;
        let locked: Vec<&str> = idx
            .iter()
            .filter(|i| self.doc.objects[**i].locked)
            .map(|i| self.doc.objects[*i].id.as_str())
            .collect();
        if !locked.is_empty() {
            fail!(
                "Object(s) {} are locked by the user and cannot be modified. Ask the user to unlock them in Tlaku.",
                locked.join(", ")
            );
        }
        Ok(idx)
    }

    fn block_bounds(&self, idx: &[usize]) -> Option<Bounds> {
        idx.iter()
            .filter_map(|i| self.doc.objects[*i].bounds())
            .reduce(tlaku_doc::union)
    }

    fn apply_affine(&mut self, idx: &[usize], t: &Transform) {
        for i in idx {
            let o = &mut self.doc.objects[*i];
            o.transform = affine::compose(t, &o.transform);
        }
    }

    pub(super) fn ids_of(&self, idx: &[usize]) -> Vec<String> {
        idx.iter()
            .map(|i| self.doc.objects[*i].id.clone())
            .collect()
    }

    /// Polilíneas cerradas (en el documento) de los objetos; las imágenes no aportan forma.
    fn closed_polylines(&self, idx: &[usize], notes: &mut Vec<String>) -> Vec<Polyline> {
        let mut out = Vec::new();
        for i in idx {
            let o = &self.doc.objects[*i];
            if matches!(o.kind, ObjectKind::Image(_)) {
                notes.push(format!(
                    "'{}' is an image and was skipped (no outline).",
                    o.id
                ));
                continue;
            }
            let polys = o.polylines_with(FLATTEN_MM);
            let open = polys.iter().filter(|p| !p.closed).count();
            if open > 0 {
                notes.push(format!(
                    "'{}' has {open} open contour(s) that were ignored; use {{\"op\":\"close\"}} first if they should count.",
                    o.id
                ));
            }
            out.extend(polys.into_iter().filter(|p| p.closed));
        }
        out
    }

    /// Como `closed_polylines`, pero una lista por objeto (cada objeto es una región aparte).
    fn closed_regions(&self, idx: &[usize], notes: &mut Vec<String>) -> Vec<Vec<Polyline>> {
        idx.iter()
            .map(|i| self.closed_polylines(std::slice::from_ref(i), notes))
            .filter(|polys| !polys.is_empty())
            .collect()
    }

    pub(super) fn remove_indices(&mut self, idx: &[usize]) {
        let drop: HashSet<usize> = idx.iter().copied().collect();
        let mut i = 0;
        self.doc.objects.retain(|_| {
            let keep = !drop.contains(&i);
            i += 1;
            keep
        });
    }

    fn release_ids(&mut self, ids: &[String]) {
        for id in ids {
            self.release_id(id);
        }
    }
}

/// Une regiones (una lista de contornos por objeto, par-impar dentro de cada una). Entre
/// regiones **no** vale la anidación: una forma entera dentro de otra objeto se funde con ella en
/// vez de contar como hueco. Se junta por parejas (el costo crece como n log n).
pub(super) fn union_regions(regions: Vec<Vec<Polyline>>) -> Vec<Polyline> {
    let mut level: Vec<Vec<Polyline>> = regions
        .into_iter()
        .map(|r| tlaku_geom::weld(&r))
        .filter(|r| !r.is_empty())
        .collect();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut it = level.into_iter();
        while let Some(a) = it.next() {
            match it.next() {
                Some(b) => next.push(tlaku_geom::boolean(&a, &b, BoolOp::Union)),
                None => next.push(a),
            }
        }
        level = next.into_iter().filter(|r| !r.is_empty()).collect();
    }
    level.pop().unwrap_or_default()
}

fn vector_from(polys: &[Polyline]) -> ObjectKind {
    ObjectKind::Vector(VectorObject::new(polys.iter().map(BezPath::from).collect()))
}

fn about(pivot: [f64; 2], m: &Transform) -> Transform {
    let back = affine::translate(-pivot[0], -pivot[1]);
    let fwd = affine::translate(pivot[0], pivot[1]);
    affine::compose(&fwd, &affine::compose(m, &back))
}

pub(super) fn check_pair(name: &str, v: [f64; 2]) -> ToolResult<[f64; 2]> {
    if v.iter().all(|x| x.is_finite()) {
        Ok(v)
    } else {
        Err(ToolError::new(format!(
            "{name} must be two finite numbers."
        )))
    }
}

// ---------------------------------------------------------------------------------------------
// transform
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MirrorArg {
    /// Flip left-right (mirror around a vertical axis).
    Horizontal,
    /// Flip top-bottom (mirror around a horizontal axis).
    Vertical,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TransformOp {
    /// Object ids or group ids. All of them move as one block.
    pub ids: IdList,
    /// Mirror the block (applied first).
    pub mirror: Option<MirrorArg>,
    /// Rotate counter-clockwise by this many degrees (applied second).
    pub rotate_deg: Option<f64>,
    /// Uniform scale factor, above 0 (applied third). Not with fit_into.
    pub scale: Option<f64>,
    /// Scale the block to fit the rectangle `[x, y, w, h]` in mm (x, y = bottom-left corner)
    /// and center it there. With keep_aspect true (default) the block keeps its proportions and
    /// fits inside; with false it is stretched to exactly w x h. Not with scale.
    pub fit_into: Option<[f64; 4]>,
    /// Keep proportions with fit_into. Default true.
    pub keep_aspect: Option<bool>,
    /// Center `[x, y]` in mm for mirror, rotate and scale. Default: center of the block.
    pub pivot_mm: Option<[f64; 2]>,
    /// Move by `[dx, dy]` mm after everything else.
    pub move_mm: Option<[f64; 2]>,
}

pub fn transform(b: &mut Batch, p: &TransformOp) -> ToolResult<Effects> {
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    if p.mirror.is_none()
        && p.rotate_deg.is_none()
        && p.scale.is_none()
        && p.fit_into.is_none()
        && p.move_mm.is_none()
    {
        fail!("Nothing to do: give at least one of mirror, rotate_deg, scale, fit_into, move_mm.");
    }
    if p.scale.is_some() && p.fit_into.is_some() {
        fail!("Use either scale or fit_into, not both.");
    }
    let Some(bounds) = b.block_bounds(&idx) else {
        fail!("The objects have no geometry to transform (empty text or paths).");
    };
    let pivot = match p.pivot_mm {
        Some(v) => check_pair("pivot_mm", v)?,
        None => [
            (bounds.min.x + bounds.max.x) / 2.0,
            (bounds.min.y + bounds.max.y) / 2.0,
        ],
    };

    if let Some(m) = p.mirror {
        let s = match m {
            MirrorArg::Horizontal => affine::scale(-1.0, 1.0),
            MirrorArg::Vertical => affine::scale(1.0, -1.0),
        };
        b.apply_affine(&idx, &about(pivot, &s));
    }
    if let Some(deg) = p.rotate_deg {
        if !deg.is_finite() {
            fail!("rotate_deg must be a finite number.");
        }
        b.apply_affine(&idx, &about(pivot, &affine::rotate(deg.to_radians())));
    }
    if let Some(k) = p.scale {
        if !k.is_finite() || k <= 0.0 || k > 10_000.0 {
            fail!("scale must be a number above 0 (for example 0.5 halves the size); got {k}.");
        }
        b.apply_affine(&idx, &about(pivot, &affine::scale(k, k)));
    }
    if let Some([x, y, w, h]) = p.fit_into {
        if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
            fail!("fit_into must be [x, y, w, h] in mm with w and h above 0.");
        }
        let Some(now) = b.block_bounds(&idx) else {
            fail!("The objects have no geometry to fit.");
        };
        let (bw, bh) = (now.max.x - now.min.x, now.max.y - now.min.y);
        if bw <= 1e-9 || bh <= 1e-9 {
            fail!(
                "The block is {bw:.3} x {bh:.3} mm (flat in one direction): it cannot be fitted by scaling. Use move_mm to place it."
            );
        }
        let (sx, sy) = if p.keep_aspect.unwrap_or(true) {
            let s = (w / bw).min(h / bh);
            (s, s)
        } else {
            (w / bw, h / bh)
        };
        let c = [(now.min.x + now.max.x) / 2.0, (now.min.y + now.max.y) / 2.0];
        let scaled = about(c, &affine::scale(sx, sy));
        let place = affine::translate(x + w / 2.0 - c[0], y + h / 2.0 - c[1]);
        b.apply_affine(&idx, &affine::compose(&place, &scaled));
    }
    if let Some(m) = p.move_mm {
        let [dx, dy] = check_pair("move_mm", m)?;
        b.apply_affine(&idx, &affine::translate(dx, dy));
    }
    if idx
        .iter()
        .any(|i| !affine::is_finite(&b.doc.objects[*i].transform))
    {
        fail!("The transform produced non-finite numbers; use smaller values.");
    }
    Ok(Effects {
        changed: b.ids_of(&idx),
        ..Effects::default()
    })
}

// ---------------------------------------------------------------------------------------------
// boolean
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoolKind {
    /// a or b (b optional: welds the shapes of a).
    Union,
    /// a minus b.
    Difference,
    /// the part common to a and b.
    Intersection,
    /// a or b but not both.
    Xor,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct BooleanOp {
    pub kind: BoolKind,
    /// Object or group ids of the first set. Each object is its own region (its contours nested
    /// inside each other are holes); the objects of a set are merged first, so an object lying
    /// inside another one is welded to it, not cut out of it. To cut a hole use difference.
    pub a: IdList,
    /// Ids of the second set (required except for union).
    pub b: Option<IdList>,
    /// Id for the resulting object (default `boolean_1`...). It may reuse the id of an input
    /// that is being consumed.
    pub result: Option<String>,
    /// Layer of the result. Default: the layer of the first object of a.
    pub layer: Option<LayerRef>,
    /// Keep the input objects. Default false (they are replaced by the result).
    pub keep_inputs: Option<bool>,
}

pub fn boolean(b: &mut Batch, p: &BooleanOp) -> ToolResult<Effects> {
    let a_idx = b.mutable_targets(&p.a.to_vec())?;
    let b_idx = match &p.b {
        Some(l) => b.mutable_targets(&l.to_vec())?,
        None if p.kind == BoolKind::Union => Vec::new(),
        None => fail!("b is required for {:?} (the second set of shapes).", p.kind),
    };
    if let Some(i) = b_idx.iter().find(|i| a_idx.contains(i)) {
        fail!(
            "The object '{}' is in both a and b. Each set needs different objects.",
            b.doc.objects[*i].id
        );
    }
    let mut notes = Vec::new();
    let pa = union_regions(b.closed_regions(&a_idx, &mut notes));
    let pb = union_regions(b.closed_regions(&b_idx, &mut notes));
    if pa.is_empty() {
        fail!(
            "The shapes in a have no closed contours. Use {{\"op\":\"close\"}} on them first, or add closed shapes."
        );
    }
    let op = match p.kind {
        BoolKind::Union => BoolOp::Union,
        BoolKind::Difference => BoolOp::Difference,
        BoolKind::Intersection => BoolOp::Intersection,
        BoolKind::Xor => BoolOp::Xor,
    };
    let out = tlaku_geom::boolean(&pa, &pb, op);
    if out.is_empty() {
        fail!(
            "The {:?} of those shapes is empty (for an intersection the shapes may not overlap; for a difference b may cover all of a).",
            p.kind
        );
    }
    let layer = match &p.layer {
        Some(l) => resolve_layer(&mut b.doc, l, true)?,
        None => b.doc.objects[a_idx[0]].layer,
    };
    let keep = p.keep_inputs.unwrap_or(false);
    let inputs: Vec<usize> = a_idx.iter().chain(&b_idx).copied().collect();
    let input_ids = b.ids_of(&inputs);
    if !keep {
        b.release_ids(&input_ids);
    }
    let id = b.claim_id(p.result.as_deref(), "boolean")?;
    if !keep {
        b.remove_indices(&inputs);
    }
    b.push(new_object(id.clone(), layer, vector_from(&out)));
    Ok(Effects {
        created: vec![id],
        deleted: if keep { Vec::new() } else { input_ids },
        notes,
        ..Effects::default()
    })
}

// ---------------------------------------------------------------------------------------------
// offset
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JoinArg {
    Round,
    Miter,
    Bevel,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct OffsetOp {
    /// Object or group ids; their closed shapes are offset together (overlaps merge) unless each.
    pub ids: IdList,
    /// Distance in mm: positive grows the shapes outward (holes shrink), negative shrinks them.
    pub distance_mm: f64,
    /// Corner style. Default round.
    pub join: Option<JoinArg>,
    /// Id for the resulting object (default `offset_1`...); with each, the base: `<result>_1`...
    pub result: Option<String>,
    /// Layer of the result. Default: the layer of the first object (with each, of each one).
    pub layer: Option<LayerRef>,
    /// Keep the input objects. Default true (an offset is usually an extra outline). With each
    /// and false, each object changes in place (same id).
    pub keep_inputs: Option<bool>,
    /// One result per object, nothing merges (shrink all puzzle pieces by the kerf). Default false.
    pub each: Option<bool>,
}

pub fn offset(b: &mut Batch, p: &OffsetOp) -> ToolResult<Effects> {
    if !p.distance_mm.is_finite() || p.distance_mm.abs() > 1000.0 {
        fail!(
            "distance_mm must be a finite number between -1000 and 1000 mm (got {}).",
            p.distance_mm
        );
    }
    let keep = p.keep_inputs.unwrap_or(true);
    let idx = if keep {
        b.targets(&p.ids.to_vec())?
    } else {
        b.mutable_targets(&p.ids.to_vec())?
    };
    if p.each.unwrap_or(false) {
        return offset_each(b, p, idx, keep);
    }
    let mut notes = Vec::new();
    let polys = b.closed_polylines(&idx, &mut notes);
    if polys.is_empty() {
        fail!("The objects have no closed contours to offset. Use {{\"op\":\"close\"}} first.");
    }
    let join = join_of(p.join);
    let out = tlaku_geom::offset(&polys, p.distance_mm, join, FLATTEN_MM);
    if out.is_empty() {
        fail!(
            "The offset of {} mm leaves nothing (the shapes vanish). Use a smaller distance.",
            p.distance_mm
        );
    }
    let layer = match &p.layer {
        Some(l) => resolve_layer(&mut b.doc, l, true)?,
        None => b.doc.objects[idx[0]].layer,
    };
    let input_ids = b.ids_of(&idx);
    if !keep {
        b.release_ids(&input_ids);
    }
    let id = b.claim_id(p.result.as_deref(), "offset")?;
    if !keep {
        b.remove_indices(&idx);
    }
    b.push(new_object(id.clone(), layer, vector_from(&out)));
    Ok(Effects {
        created: vec![id],
        deleted: if keep { Vec::new() } else { input_ids },
        notes,
        ..Effects::default()
    })
}

/// `offset` con `each`: un resultado por objeto, sin fundir nada.
fn offset_each(b: &mut Batch, p: &OffsetOp, idx: Vec<usize>, keep: bool) -> ToolResult<Effects> {
    let join = join_of(p.join);
    let forced = match &p.layer {
        Some(l) => Some(resolve_layer(&mut b.doc, l, true)?),
        None => None,
    };
    let base = p.result.as_deref().unwrap_or("offset");
    super::check_id(base)?;
    let mut notes = Vec::new();
    let mut fx = Effects::default();
    let (mut vanished, mut no_closed) = (Vec::new(), Vec::new());
    let mut new_objects: Vec<DesignObject> = Vec::new();
    for i in idx {
        let id = b.doc.objects[i].id.clone();
        let polys = b.closed_polylines(&[i], &mut notes);
        if polys.is_empty() {
            no_closed.push(id);
            continue;
        }
        let out = tlaku_geom::offset(&polys, p.distance_mm, join, FLATTEN_MM);
        if out.is_empty() {
            vanished.push(id);
            continue;
        }
        if keep {
            let layer = forced.unwrap_or(b.doc.objects[i].layer);
            let new_id = b.fresh_id(base);
            new_objects.push(new_object(new_id.clone(), layer, vector_from(&out)));
            fx.created.push(new_id);
        } else if matches!(b.doc.objects[i].kind, ObjectKind::Vector(_)) {
            set_world_paths(
                &mut b.doc.objects[i],
                out.iter().map(BezPath::from).collect(),
            );
            if let Some(c) = forced {
                b.doc.objects[i].layer = c;
            }
            fx.changed.push(id);
        } else {
            notes.push(format!(
                "'{id}' is not a vector shape (text, image) so it cannot be changed in place; use keep_inputs true."
            ));
        }
    }
    for o in new_objects {
        b.push(o);
    }
    if !vanished.is_empty() {
        notes.push(format!(
            "{} object(s) vanish with distance_mm {} and were skipped: {}.",
            vanished.len(),
            p.distance_mm,
            some_ids(&vanished, 6)
        ));
    }
    if !no_closed.is_empty() {
        notes.push(format!(
            "{} object(s) have no closed contour and were skipped: {}.",
            no_closed.len(),
            some_ids(&no_closed, 6)
        ));
    }
    if fx.created.is_empty() && fx.changed.is_empty() {
        fail!(
            "The offset of {} mm produced nothing: {}",
            p.distance_mm,
            notes.first().map_or("no closed contours.", String::as_str)
        );
    }
    fx.notes = notes;
    Ok(fx)
}

// ---------------------------------------------------------------------------------------------
// close
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CloseOp {
    /// Object or group ids.
    pub ids: IdList,
    /// Largest gap in mm between the start and the end of a contour that still gets closed.
    /// Default 0.1, maximum 10.
    pub tolerance_mm: Option<f64>,
}

fn end_point(seg: &PathSeg) -> Option<Point> {
    match seg {
        PathSeg::MoveTo { to }
        | PathSeg::LineTo { to }
        | PathSeg::QuadTo { to, .. }
        | PathSeg::CubicTo { to, .. } => Some(*to),
        PathSeg::Close => None,
    }
}

pub fn close(b: &mut Batch, p: &CloseOp) -> ToolResult<Effects> {
    let tol = p.tolerance_mm.unwrap_or(0.1);
    if !tol.is_finite() || tol < 0.0 || tol > 10.0 {
        fail!("tolerance_mm must be between 0 and 10 mm (got {tol}).");
    }
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let mut fx = Effects::default();
    for i in idx {
        let obj = &mut b.doc.objects[i];
        let t = obj.transform;
        let ObjectKind::Vector(v) = &mut obj.kind else {
            fx.notes
                .push(format!("'{}' is not a vector object; skipped.", obj.id));
            continue;
        };
        let (mut closed, mut still_open) = (0usize, Vec::new());
        for path in &mut v.paths {
            let mut rebuilt: Vec<PathSeg> = Vec::new();
            for mut sub in subpaths(path) {
                let is_closed = matches!(sub.last(), Some(PathSeg::Close));
                if !is_closed && sub.len() >= 3 {
                    let start = end_point(&sub[0]);
                    let end = sub.last().and_then(end_point);
                    if let (Some(s), Some(e)) = (start, end) {
                        let world = |q: Point| {
                            let r = affine::apply(&t, [q.x, q.y]);
                            Point::new(r[0], r[1])
                        };
                        let gap = world(s).dist(world(e));
                        if gap <= tol {
                            sub.push(PathSeg::Close);
                            closed += 1;
                        } else {
                            still_open.push(gap);
                        }
                    }
                }
                rebuilt.extend(sub);
            }
            path.0 = rebuilt;
        }
        if closed > 0 {
            fx.changed.push(obj.id.clone());
            fx.notes
                .push(format!("'{}': closed {closed} contour(s).", obj.id));
        }
        for gap in still_open {
            fx.notes.push(format!(
                "'{}': a contour stays open (gap {:.3} mm is above tolerance_mm {tol}); raise tolerance_mm or fix the geometry.",
                obj.id, gap
            ));
        }
    }
    if fx.changed.is_empty() && fx.notes.is_empty() {
        fx.notes
            .push("Nothing to close: no open contours found.".to_string());
    }
    Ok(fx)
}

// ---------------------------------------------------------------------------------------------
// delete / duplicate / set_layer
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DeleteOp {
    /// Object or group ids to delete (`prefix_*` works).
    pub ids: IdList,
}

pub fn delete(b: &mut Batch, p: &DeleteOp) -> ToolResult<Effects> {
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let ids = b.ids_of(&idx);
    b.release_ids(&ids);
    b.remove_indices(&idx);
    Ok(Effects {
        deleted: ids,
        ..Effects::default()
    })
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DuplicateOp {
    /// Object or group ids to copy.
    pub ids: IdList,
    /// Ids for the copies, one per source object in document order (only with count 1).
    /// Default (also when empty): `<id>_copy_1`, `<id>_copy_2`...
    pub new_ids: Option<IdList>,
    /// Displacement `[dx, dy]` in mm between one copy and the next. Default `[0, 0]` (copies on
    /// top of the original).
    pub offset_mm: Option<[f64; 2]>,
    /// Number of copies, 1 to 500. Copy k is displaced k times offset_mm. Default 1.
    pub count: Option<u32>,
}

fn fresh_group(doc: &tlaku_doc::Document, base: &str) -> String {
    let mut n = 1;
    loop {
        let g = format!("{base}_copy{n}");
        if !doc
            .objects
            .iter()
            .any(|o| o.group.as_deref() == Some(g.as_str()))
        {
            return g;
        }
        n += 1;
    }
}

pub fn duplicate(b: &mut Batch, p: &DuplicateOp) -> ToolResult<Effects> {
    let idx = b.targets(&p.ids.to_vec())?;
    let count = p.count.unwrap_or(1);
    if !(1..=500).contains(&count) {
        fail!("count must be between 1 and 500 (got {count}).");
    }
    let [dx, dy] = check_pair("offset_mm", p.offset_mm.unwrap_or([0.0, 0.0]))?;
    // `new_ids` vacío vale como ausente: los ids se generan solos (y se devuelven en `created`).
    let given: Option<Vec<String>> = p
        .new_ids
        .as_ref()
        .map(IdList::to_vec)
        .filter(|g| !g.is_empty());
    if let Some(g) = &given
        && (count != 1 || g.len() != idx.len())
    {
        fail!(
            "new_ids needs exactly {} id(s) (one per source object) and count 1; got {} id(s) and count {count}.",
            idx.len(),
            g.len()
        );
    }
    let sources: Vec<DesignObject> = idx.iter().map(|i| b.doc.objects[*i].clone()).collect();
    let mut created = Vec::new();
    for k in 1..=count {
        let shift = affine::translate(dx * f64::from(k), dy * f64::from(k));
        let mut groups: Vec<(String, String)> = Vec::new();
        for (n, src) in sources.iter().enumerate() {
            let mut o = src.clone();
            o.id = match &given {
                Some(g) => b.claim_id(Some(&g[n]), "copy")?,
                None => b.fresh_id(&format!("{}_copy", src.id)),
            };
            o.transform = affine::compose(&shift, &o.transform);
            o.locked = false;
            if let Some(g) = &src.group {
                let name = match groups.iter().find(|(old, _)| old == g) {
                    Some((_, new)) => new.clone(),
                    None => {
                        let new = fresh_group(&b.doc, g);
                        groups.push((g.clone(), new.clone()));
                        new
                    }
                };
                o.group = Some(name);
            }
            created.push(o.id.clone());
            b.push(o);
        }
    }
    Ok(Effects {
        created,
        ..Effects::default()
    })
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetLayerOp {
    /// Object or group ids.
    pub ids: IdList,
    /// Layer name, `#rrggbb` color or index; created if it does not exist.
    pub layer: LayerRef,
}

pub fn set_layer(b: &mut Batch, p: &SetLayerOp) -> ToolResult<Effects> {
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let color = resolve_layer(&mut b.doc, &p.layer, true)?;
    for i in &idx {
        b.doc.objects[*i].layer = color;
    }
    Ok(Effects {
        changed: b.ids_of(&idx),
        ..Effects::default()
    })
}
