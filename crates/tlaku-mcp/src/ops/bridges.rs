//! `bridges`: puentes de plantilla (stencil).
//!
//! En un objeto que es una plantilla, el material es la hoja y los huecos son lo que se corta. Una
//! isla de material dentro de un hueco (el centro de una «O», el interior de un mandala) queda
//! suelta y se cae al cortar. Esta operación la une al material de alrededor con tiras: se le
//! suman al material (o sea, se le restan al hueco) y el objeto sigue cumpliendo la regla
//! par-impar. No son las pestañas de corte de la capa (`TabSettings`): esas dejan el contorno sin
//! cortar en un punto; estos puentes cambian la forma del propio objeto.

use super::clean::{flat_of, set_world_paths, world_subpaths};
use super::modify::union_regions;
use super::{Batch, Effects, IdList};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_core::bezpath::BezPath;
use tlaku_core::{Point, Polyline};
use tlaku_geom::PointLocation;
use tlaku_geom::{BoolOp, boolean, locate_point, nesting_tree, signed_area, weld};

/// Puntos de partida que se prueban a lo largo del contorno de cada isla.
const SAMPLES: usize = 48;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct BridgesOp {
    /// Object or group ids. Each object is one stencil: its contours follow the even-odd rule
    /// (material = the sheet, holes = what gets cut). If the sheet and the cut-out are separate
    /// objects, combine them first with a boolean difference.
    pub ids: IdList,
    /// Width of each bridge in mm (above 0, at most 100). The bridge is material that stays.
    /// Not the cut tabs of a layer: those leave a cut contour open at one point.
    pub width_mm: f64,
    /// Bridges per loose island, 1 to 8. Default 2. Placed by the shortest path across the cut,
    /// spread around the island.
    pub min_per_island: Option<u32>,
    /// Prefer bridges along this direction in degrees (0 = horizontal, 90 = vertical, counter-
    /// clockwise), instead of the shortest path. Default: shortest path.
    pub angle_deg: Option<f64>,
}

fn dist_point_seg(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    p.dist(Point::new(a.x + t * dx, a.y + t * dy))
}

fn cross(o: Point, a: Point, b: Point) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn segments_cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (d1, d2) = (cross(a, b, c), cross(a, b, d));
    let (d3, d4) = (cross(c, d, a), cross(c, d, b));
    ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0)) && d1 != 0.0 && d2 != 0.0
}

fn dist_seg_seg(a: Point, b: Point, c: Point, d: Point) -> f64 {
    if segments_cross(a, b, c, d) {
        return 0.0;
    }
    dist_point_seg(a, c, d)
        .min(dist_point_seg(b, c, d))
        .min(dist_point_seg(c, a, b))
        .min(dist_point_seg(d, a, b))
}

fn edges(poly: &Polyline) -> impl Iterator<Item = (Point, Point)> + '_ {
    let n = poly.points.len();
    (0..n).map(move |k| (poly.points[k], poly.points[(k + 1) % n]))
}

fn bbox(poly: &Polyline) -> [f64; 4] {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for q in &poly.points {
        b = [b[0].min(q.x), b[1].min(q.y), b[2].max(q.x), b[3].max(q.y)];
    }
    b
}

fn boxes_touch(a: &[f64; 4], b: &[f64; 4], margin: f64) -> bool {
    a[0] <= b[2] + margin && b[0] <= a[2] + margin && a[1] <= b[3] + margin && b[1] <= a[3] + margin
}

/// Punto más cercano a `p` sobre el contorno y su distancia.
fn nearest_on(poly: &Polyline, p: Point) -> Option<(Point, f64)> {
    let mut best: Option<(Point, f64)> = None;
    for (a, b) in edges(poly) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
        };
        let q = Point::new(a.x + t * dx, a.y + t * dy);
        let d = p.dist(q);
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((q, d));
        }
    }
    best
}

/// Primer cruce del rayo `p + t*u` (t > 0) con el contorno.
fn ray_hit(poly: &Polyline, p: Point, u: [f64; 2]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for (a, b) in edges(poly) {
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let den = u[0] * ey - u[1] * ex;
        if den.abs() < 1e-12 {
            continue;
        }
        let (wx, wy) = (a.x - p.x, a.y - p.y);
        let t = (wx * ey - wy * ex) / den;
        let s = (wx * u[1] - wy * u[0]) / den;
        if t > 1e-6 && (0.0..=1.0).contains(&s) && best.is_none_or(|bt| t < bt) {
            best = Some(t);
        }
    }
    best
}

/// `count` puntos repartidos por igual a lo largo del contorno cerrado.
fn sample_along(poly: &Polyline, count: usize) -> Vec<Point> {
    let total: f64 = edges(poly).map(|(a, b)| a.dist(b)).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let step = total / count as f64;
    let mut out = Vec::with_capacity(count);
    let (mut walked, mut next) = (0.0, 0.0);
    for (a, b) in edges(poly) {
        let len = a.dist(b);
        while next <= walked + len && out.len() < count {
            let t = if len == 0.0 {
                0.0
            } else {
                (next - walked) / len
            };
            out.push(Point::new(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y)));
            next += step;
        }
        walked += len;
    }
    out
}

struct Cand {
    sample: usize,
    p: Point,
    q: Point,
    len: f64,
    clean: bool,
}

struct Scene<'a> {
    polys: &'a [Polyline],
    boxes: Vec<[f64; 4]>,
    parent: &'a [Option<usize>],
}

impl Scene<'_> {
    fn is_ancestor_or_self(&self, of: usize, c: usize) -> bool {
        let mut cur = Some(of);
        while let Some(k) = cur {
            if k == c {
                return true;
            }
            cur = self.parent[k];
        }
        false
    }

    /// El tramo `p`-`q` cruza el hueco `hole` sin entrar en la isla ni tocar otra cosa
    /// (`strict`: además deja `half` mm libres a cada lado de la línea central).
    fn path_ok(
        &self,
        island: usize,
        hole: usize,
        p: Point,
        q: Point,
        half: f64,
        strict: bool,
    ) -> bool {
        for k in 1..=5 {
            let t = f64::from(k) / 6.0;
            let m = Point::new(p.x + t * (q.x - p.x), p.y + t * (q.y - p.y));
            if locate_point(m, &self.polys[hole].points) != PointLocation::Inside
                || locate_point(m, &self.polys[island].points) != PointLocation::Outside
            {
                return false;
            }
        }
        if !strict {
            return true;
        }
        let seg_box = [p.x.min(q.x), p.y.min(q.y), p.x.max(q.x), p.y.max(q.y)];
        for (j, poly) in self.polys.iter().enumerate() {
            if j == island || self.is_ancestor_or_self(island, j) {
                continue;
            }
            if !boxes_touch(&seg_box, &self.boxes[j], half) {
                continue;
            }
            for k in 1..=5 {
                let t = f64::from(k) / 6.0;
                let m = Point::new(p.x + t * (q.x - p.x), p.y + t * (q.y - p.y));
                if locate_point(m, &poly.points) == PointLocation::Inside {
                    return false;
                }
            }
            if edges(poly).any(|(c, d)| dist_seg_seg(p, q, c, d) < half) {
                return false;
            }
        }
        true
    }
}

/// Tira de ancho `w` por la línea `p`-`q`, prolongada `w/2` por cada extremo para que se funda
/// bien con el material de los dos lados.
fn strip(p: Point, q: Point, w: f64) -> Polyline {
    let len = p.dist(q);
    let (ux, uy) = ((q.x - p.x) / len, (q.y - p.y) / len);
    let e = w / 2.0;
    let (a, b) = (
        Point::new(p.x - ux * e, p.y - uy * e),
        Point::new(q.x + ux * e, q.y + uy * e),
    );
    let (nx, ny) = (-uy * w / 2.0, ux * w / 2.0);
    Polyline {
        points: vec![
            Point::new(a.x + nx, a.y + ny),
            Point::new(b.x + nx, b.y + ny),
            Point::new(b.x - nx, b.y - ny),
            Point::new(a.x - nx, a.y - ny),
        ],
        closed: true,
    }
}

fn circular_gap(a: usize, b: usize, n: usize) -> usize {
    let d = a.abs_diff(b);
    d.min(n - d)
}

/// Elige hasta `k` candidatos: primero los limpios (el más corto, y los siguientes separados por
/// lo menos un cuarto de vuelta si k = 2), luego los limpios sin separación, luego cualquiera.
fn pick(cands: &[Cand], k: usize, samples: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..cands.len()).collect();
    order.sort_by(|&a, &b| cands[a].len.total_cmp(&cands[b].len));
    let spread = (samples / (2 * k)).max(1);
    let mut chosen: Vec<usize> = Vec::new();
    for (clean_only, sep) in [(true, spread), (true, 1), (false, spread), (false, 1)] {
        for &c in &order {
            if chosen.len() >= k {
                break;
            }
            if (clean_only && !cands[c].clean) || chosen.contains(&c) {
                continue;
            }
            if chosen
                .iter()
                .all(|&o| circular_gap(cands[o].sample, cands[c].sample, samples) >= sep)
            {
                chosen.push(c);
            }
        }
    }
    chosen
}

pub fn bridges(b: &mut Batch, p: &BridgesOp) -> ToolResult<Effects> {
    let w = p.width_mm;
    if !w.is_finite() || w <= 0.0 || w > 100.0 {
        fail!("width_mm must be above 0 and at most 100 mm (got {w}).");
    }
    let k = p.min_per_island.unwrap_or(2);
    if !(1..=8).contains(&k) {
        fail!("min_per_island must be between 1 and 8 (got {k}).");
    }
    let k = k as usize;
    let dirs: Option<[f64; 2]> = match p.angle_deg {
        Some(a) if !a.is_finite() => fail!("angle_deg must be a finite number."),
        Some(a) => Some([a.to_radians().cos(), a.to_radians().sin()]),
        None => None,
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
        let id = b.doc.objects[i].id.clone();
        // Contornos cerrados con área (los que cuentan) y el resto, que se deja como está.
        let mut polys: Vec<Polyline> = Vec::new();
        let mut rest: Vec<BezPath> = Vec::new();
        for sub in subs {
            let f = flat_of(&sub);
            if f.closed && f.points.len() >= 3 && signed_area(&f.points).abs() > 1e-9 {
                polys.push(f);
            } else {
                rest.push(sub);
            }
        }
        let (depth, parent) = nesting_tree(&polys);
        let islands: Vec<usize> = (0..polys.len())
            .filter(|&c| depth[c] >= 2 && depth[c] % 2 == 0)
            .collect();
        if islands.is_empty() {
            fx.notes.push(format!(
                "'{id}': no loose islands (no material inside a hole); unchanged."
            ));
            continue;
        }
        let scene = Scene {
            boxes: polys.iter().map(bbox).collect(),
            polys: &polys,
            parent: &parent,
        };
        let mut strips: Vec<Polyline> = Vec::new();
        let mut no_path = 0usize;
        for &isl in &islands {
            let Some(hole) = parent[isl] else { continue };
            let samples = sample_along(&polys[isl], SAMPLES);
            let mut cands: Vec<Cand> = Vec::new();
            for (s, &pt) in samples.iter().enumerate() {
                let mut targets: Vec<Point> = Vec::new();
                match dirs {
                    None => {
                        if let Some((q, d)) = nearest_on(&polys[hole], pt)
                            && d > 1e-6
                        {
                            targets.push(q);
                        }
                    }
                    Some(u) => {
                        for sign in [1.0, -1.0] {
                            let v = [u[0] * sign, u[1] * sign];
                            if let Some(t) = ray_hit(&polys[hole], pt, v) {
                                targets.push(Point::new(pt.x + v[0] * t, pt.y + v[1] * t));
                            }
                        }
                    }
                }
                for q in targets {
                    if !scene.path_ok(isl, hole, pt, q, 0.0, false) {
                        continue;
                    }
                    cands.push(Cand {
                        sample: s,
                        p: pt,
                        q,
                        len: pt.dist(q),
                        clean: scene.path_ok(isl, hole, pt, q, w / 2.0, true),
                    });
                }
            }
            let chosen = pick(&cands, k, samples.len().max(1));
            if chosen.is_empty() {
                no_path += 1;
            }
            for c in chosen {
                strips.push(strip(cands[c].p, cands[c].q, w));
            }
        }
        if strips.is_empty() {
            fx.notes.push(format!(
                "'{id}': {} loose island(s) found but no clear path across the cut; unchanged. Try angle_deg, or draw the bridges by hand.",
                islands.len()
            ));
            continue;
        }
        let region = weld(&polys);
        let joined = union_regions(strips.iter().map(|s| vec![s.clone()]).collect());
        let result = boolean(&region, &joined, BoolOp::Union);
        let (after_depth, _) = nesting_tree(&result);
        let loose_after = after_depth
            .iter()
            .filter(|&&d| d >= 2 && d % 2 == 0)
            .count();
        let mut paths: Vec<BezPath> = result.iter().map(BezPath::from).collect();
        paths.extend(rest);
        set_world_paths(&mut b.doc.objects[i], paths);
        let mut note = format!(
            "'{id}': {} loose island(s) found, {} bridge(s) of {w} mm placed, {loose_after} left unjoined.",
            islands.len(),
            strips.len()
        );
        if loose_after > 0 || no_path > 0 {
            note.push_str(
                " Check them with tlaku_render_view; retry with a smaller width_mm or another angle_deg, or draw those bridges by hand.",
            );
        }
        fx.notes.push(note);
        fx.changed.push(id);
    }
    Ok(fx)
}
