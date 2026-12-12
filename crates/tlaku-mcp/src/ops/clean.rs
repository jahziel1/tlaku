//! Limpiar trazados: `simplify` (menos nodos) y `remove_small` (quitar huecos e islas diminutos).
//!
//! Los dos trabajan sobre los objetos vectoriales tal como están (curvas incluidas) y, si algo
//! cambia, dejan el objeto con su transformación horneada (coordenadas del documento), igual que
//! hace «Optimizar formas» de la app. Un objeto que no cambia no se toca.

use super::{Batch, Effects, IdList};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_core::Polyline;
use tlaku_core::bezpath::BezPath;
use tlaku_doc::affine::IDENTITY;
use tlaku_doc::{DesignObject, ObjectKind, VectorObject};
use tlaku_geom::{OptimizeOptions, nesting_tree, node_count, optimize_polyline, signed_area};

/// Tolerancia (mm) al aplanar curvas para medir y para optimizar.
const FLAT_MM: f64 = 0.01;

/// Subtrayectos del objeto en coordenadas del documento; `None` si no es un vector (texto,
/// imagen: no tienen trazado propio que limpiar).
pub(super) fn world_subpaths(o: &DesignObject) -> Option<Vec<BezPath>> {
    if !matches!(o.kind, ObjectKind::Vector(_)) {
        return None;
    }
    Some(
        o.curves()
            .iter()
            .flat_map(tlaku_geom::split_subpaths)
            .collect(),
    )
}

/// Deja `paths` (coordenadas del documento) como la geometría del objeto. La forma paramétrica,
/// el punto de inicio, los puentes manuales y las copias virtuales dejan de valer.
pub(super) fn set_world_paths(o: &mut DesignObject, paths: Vec<BezPath>) {
    o.transform = IDENTITY;
    o.kind = ObjectKind::Vector(VectorObject::new(paths));
    o.shape = None;
    o.start = None;
    o.manual_tabs = Vec::new();
    o.array = None;
}

/// Área (mm2) y ancho medio (mm, 2 x área / perímetro) por debajo de los cuales una pieza suelta es
/// una astilla del trazado y no una pieza real.
const SLIVER_AREA_MM2: f64 = 0.05;
const SLIVER_WIDTH_MM: f64 = 0.1;

/// ¿Es el contorno cerrado una astilla (muy pequeña o muy delgada)?
fn is_sliver(f: &Polyline) -> bool {
    let area = signed_area(&f.points).abs();
    let n = f.points.len();
    let perimeter: f64 = (0..n)
        .map(|i| f.points[i].dist(f.points[(i + 1) % n]))
        .sum();
    area < SLIVER_AREA_MM2 || (perimeter > 0.0 && 2.0 * area / perimeter < SLIVER_WIDTH_MM)
}

/// Primer contorno aplanado de un subtrayecto (uno solo por construcción).
pub(super) fn flat_of(sub: &BezPath) -> Polyline {
    sub.flatten(FLAT_MM).into_iter().next().unwrap_or(Polyline {
        points: Vec::new(),
        closed: false,
    })
}

// ---------------------------------------------------------------------------------------------
// simplify
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SimplifyOp {
    /// Object or group ids (vector objects; text and images are skipped).
    pub ids: IdList,
    /// Largest distance in mm the new outline may stray from the old one. Default 0.05, maximum 5.
    /// Fixes the `tiny_segments` warning of tlaku_check_design.
    pub tolerance_mm: Option<f64>,
    /// Also fit smooth curves to the gentle stretches between corners (fewer nodes, still within
    /// the tolerance). Default false (straight segments only).
    pub smooth: Option<bool>,
}

pub fn simplify(b: &mut Batch, p: &SimplifyOp) -> ToolResult<Effects> {
    let tol = p.tolerance_mm.unwrap_or(0.05);
    if !tol.is_finite() || tol <= 0.0 || tol > 5.0 {
        fail!("tolerance_mm must be above 0 and at most 5 mm (got {tol}). Default 0.05.");
    }
    let smooth = p.smooth.unwrap_or(false);
    // Sin curvas, las esquinas no hacen falta como anclas: Douglas-Peucker ya conserva toda punta
    // que se aleje más que la tolerancia, y una escalera de píxeles (esquinas de 90° de 0,03 mm)
    // no se podría limpiar si cada peldaño contara como esquina.
    let opts = OptimizeOptions {
        tolerance: tol,
        smooth,
        corner_angle_deg: if smooth { 35.0 } else { 179.0 },
    };
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let mut fx = Effects::default();
    for i in idx {
        let Some(subs) = world_subpaths(&b.doc.objects[i]) else {
            fx.notes.push(format!(
                "'{}' is not a vector object; skipped.",
                b.doc.objects[i].id
            ));
            continue;
        };
        let (mut before, mut after) = (0usize, 0usize);
        let mut out = Vec::with_capacity(subs.len());
        for sub in subs {
            let nodes = node_count(&sub);
            before += nodes;
            let better = optimize_polyline(&flat_of(&sub), &opts);
            let optimized = node_count(&better);
            if optimized < nodes {
                after += optimized;
                out.push(better);
            } else {
                after += nodes;
                out.push(sub);
            }
        }
        let id = b.doc.objects[i].id.clone();
        if after < before {
            set_world_paths(&mut b.doc.objects[i], out);
            fx.notes.push(format!(
                "'{id}': {before} -> {after} nodes (tolerance {tol} mm)."
            ));
            fx.changed.push(id);
        } else {
            fx.notes.push(format!(
                "'{id}': {before} nodes, already within {tol} mm; unchanged."
            ));
        }
    }
    Ok(fx)
}

// ---------------------------------------------------------------------------------------------
// remove_small
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SmallKind {
    /// Holes: contours cut out of the material (odd nesting depth).
    Holes,
    /// Islands: material pieces, including loose bits inside a hole (even depth).
    Islands,
    /// Both.
    Both,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RemoveSmallOp {
    /// Object or group ids (vector objects).
    pub ids: IdList,
    /// A closed contour smaller than this area in mm2 is removed. Give this and/or min_size_mm.
    pub min_area_mm2: Option<f64>,
    /// A closed contour whose longest side (bounding box) is below this many mm is removed.
    pub min_size_mm: Option<f64>,
    /// What to remove: holes, islands or both. Default both. Whatever lies inside a removed
    /// contour goes with it.
    pub what: Option<SmallKind>,
}

pub(super) fn check_limit(name: &str, v: Option<f64>) -> ToolResult<Option<f64>> {
    match v {
        Some(x) if !x.is_finite() || x <= 0.0 || x > 1.0e6 => {
            fail!("{name} must be a number above 0 (got {x}).")
        }
        other => Ok(other),
    }
}

fn longest_side(p: &Polyline) -> f64 {
    longest_side_of(std::slice::from_ref(p))
}

/// Lado más largo de la caja de varios contornos juntos.
pub(super) fn longest_side_of(polys: &[Polyline]) -> f64 {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in polys.iter().flat_map(|p| &p.points) {
        min = [min[0].min(q.x), min[1].min(q.y)];
        max = [max[0].max(q.x), max[1].max(q.y)];
    }
    (max[0] - min[0]).max(max[1] - min[1])
}

/// Marca también todo lo que está dentro de un contorno ya marcado; devuelve cuántos agregó.
fn drop_nested(drop: &mut [bool], parent: &[Option<usize>]) -> usize {
    let direct = drop.to_vec();
    let mut nested = 0usize;
    for k in 0..drop.len() {
        if drop[k] {
            continue;
        }
        let mut up = parent[k];
        while let Some(a) = up {
            if direct[a] {
                drop[k] = true;
                nested += 1;
                break;
            }
            up = parent[a];
        }
    }
    nested
}

pub fn remove_small(b: &mut Batch, p: &RemoveSmallOp) -> ToolResult<Effects> {
    let min_area = check_limit("min_area_mm2", p.min_area_mm2)?;
    let min_size = check_limit("min_size_mm", p.min_size_mm)?;
    if min_area.is_none() && min_size.is_none() {
        fail!("Give min_area_mm2 and/or min_size_mm: the size below which contours are removed.");
    }
    let what = p.what.unwrap_or(SmallKind::Both);
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let mut fx = Effects::default();
    for i in idx {
        let Some(subs) = world_subpaths(&b.doc.objects[i]) else {
            fx.notes.push(format!(
                "'{}' is not a vector object; skipped.",
                b.doc.objects[i].id
            ));
            continue;
        };
        let id = b.doc.objects[i].id.clone();
        let flats: Vec<Polyline> = subs.iter().map(flat_of).collect();
        let (depth, parent) = nesting_tree(&flats);
        let n = subs.len();
        // Contornos cerrados y con área: solo ellos cuentan como huecos o islas.
        let usable: Vec<bool> = flats
            .iter()
            .map(|f| f.closed && f.points.len() >= 3 && signed_area(&f.points).abs() > 1e-9)
            .collect();
        let mut drop = vec![false; n];
        let (mut holes, mut islands) = (0usize, 0usize);
        for k in 0..n {
            if !usable[k] {
                continue;
            }
            let is_hole = depth[k] % 2 == 1;
            let wanted = match what {
                SmallKind::Holes => is_hole,
                SmallKind::Islands => !is_hole,
                SmallKind::Both => true,
            };
            let small = min_area.is_some_and(|a| signed_area(&flats[k].points).abs() < a)
                || min_size.is_some_and(|s| longest_side(&flats[k]) < s);
            if wanted && small {
                drop[k] = true;
                if is_hole {
                    holes += 1;
                } else {
                    islands += 1;
                }
            }
        }
        // Lo que está dentro de un contorno quitado se va con él.
        let nested = drop_nested(&mut drop, &parent);
        if holes + islands == 0 {
            fx.notes
                .push(format!("'{id}': nothing below the limit; unchanged."));
            continue;
        }
        let keeps_closed = (0..n).any(|k| usable[k] && !drop[k]);
        if !keeps_closed {
            fx.notes.push(format!(
                "'{id}': every contour is below the limit, so nothing was removed (use delete to remove the whole object, or lower the limit)."
            ));
            continue;
        }
        let kept: Vec<BezPath> = subs
            .into_iter()
            .zip(&drop)
            .filter(|(_, d)| !**d)
            .map(|(s, _)| s)
            .collect();
        set_world_paths(&mut b.doc.objects[i], kept);
        let extra = if nested > 0 {
            format!(" (plus {nested} contour(s) inside them)")
        } else {
            String::new()
        };
        fx.notes.push(format!(
            "'{id}': removed {holes} hole(s) and {islands} island(s){extra}."
        ));
        fx.changed.push(id);
    }
    Ok(fx)
}

// ---------------------------------------------------------------------------------------------
// fill_holes
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FillHolesOp {
    /// Object or group ids (vector objects). Each one keeps only its outer silhouette.
    pub ids: IdList,
    /// Fill only the holes whose area is below this many mm2 (the default fills every hole).
    /// Whatever lies inside a filled hole (islands) goes with it.
    pub max_area_mm2: Option<f64>,
}

/// Quita los huecos de los objetos y deja la silueta exterior; ver [`FillHolesOp`].
pub fn fill_holes(b: &mut Batch, p: &FillHolesOp) -> ToolResult<Effects> {
    let max_area = check_limit("max_area_mm2", p.max_area_mm2)?;
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let mut fx = Effects::default();
    for i in idx {
        let Some(subs) = world_subpaths(&b.doc.objects[i]) else {
            fx.notes.push(format!(
                "'{}' is not a vector object; skipped.",
                b.doc.objects[i].id
            ));
            continue;
        };
        let id = b.doc.objects[i].id.clone();
        let flats: Vec<Polyline> = subs.iter().map(flat_of).collect();
        let (depth, parent) = nesting_tree(&flats);
        let n = subs.len();
        let usable: Vec<bool> = flats
            .iter()
            .map(|f| f.closed && f.points.len() >= 3 && signed_area(&f.points).abs() > 1e-9)
            .collect();
        let open = (0..n).filter(|&k| !flats[k].closed).count();
        let mut drop = vec![false; n];
        let mut holes = 0usize;
        for k in 0..n {
            if usable[k]
                && depth[k] % 2 == 1
                && max_area.is_none_or(|a| signed_area(&flats[k].points).abs() < a)
            {
                drop[k] = true;
                holes += 1;
            }
        }
        let nested = drop_nested(&mut drop, &parent);
        // Astillas: contornos exteriores de área insignificante (o de ancho medio mínimo) que el
        // trazado deja junto a la pieza; se descartan si queda al menos una pieza real.
        let slivers: Vec<usize> = (0..n)
            .filter(|&k| usable[k] && !drop[k] && depth[k] == 0 && is_sliver(&flats[k]))
            .collect();
        let real_outers = (0..n)
            .filter(|&k| usable[k] && !drop[k] && depth[k] == 0)
            .count();
        let mut slivers_dropped = 0usize;
        if !slivers.is_empty() && slivers.len() < real_outers {
            for &k in &slivers {
                drop[k] = true;
            }
            slivers_dropped = slivers.len();
            drop_nested(&mut drop, &parent);
        }
        if open > 0 {
            fx.notes.push(format!(
                "'{id}' has {open} open contour(s), which stay as they are and do not count as an outline. \
                 If the outer outline is open, close it first (close, or offset) and run fill_holes again."
            ));
        }
        if holes == 0 && slivers_dropped == 0 {
            fx.notes
                .push(format!("'{id}': no holes to fill; unchanged."));
            continue;
        }
        let kept: Vec<BezPath> = subs
            .into_iter()
            .zip(&drop)
            .filter(|(_, d)| !**d)
            .map(|(s, _)| s)
            .collect();
        set_world_paths(&mut b.doc.objects[i], kept);
        let extra = if nested > 0 {
            format!(" (plus {nested} contour(s) inside them)")
        } else {
            String::new()
        };
        let slivers_note = if slivers_dropped > 0 {
            format!(
                "; discarded {slivers_dropped} sliver piece(s) (area under {SLIVER_AREA_MM2} mm2 or narrower than {SLIVER_WIDTH_MM} mm)"
            )
        } else {
            String::new()
        };
        fx.notes.push(format!(
            "'{id}': filled {holes} hole(s){extra}{slivers_note}."
        ));
        fx.changed.push(id);
    }
    Ok(fx)
}
