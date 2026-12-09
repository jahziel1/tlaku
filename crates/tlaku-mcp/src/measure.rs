//! Medidas de `tlaku_measure`: caja, área de material, perímetro y distancias.
//!
//! Todo sale de la geometría aplanada del objeto en mm del documento. El área cuenta material:
//! los contornos cerrados se suman o restan según su profundidad de anidado (regla par-impar), así
//! que un anillo con su agujero da el área del anillo.

use tlaku_core::{Point, Polyline};

/// Pares de segmentos que se comparan como máximo al medir una distancia entre formas.
const MAX_PAIRS: u64 = 6_000_000;

fn poly_len(p: &Polyline) -> f64 {
    let mut total: f64 = p.points.windows(2).map(|w| w[0].dist(w[1])).sum();
    if p.closed
        && p.points.len() > 2
        && let (Some(a), Some(b)) = (p.points.first(), p.points.last())
    {
        total += a.dist(*b);
    }
    total
}

/// Perímetro (largo de todos los trazos, mm) y área de material (mm², `None` si no hay contornos
/// cerrados).
pub fn area_perimeter(polys: &[Polyline]) -> (f64, Option<f64>) {
    let perimeter: f64 = polys.iter().map(poly_len).sum();
    let closed: Vec<Polyline> = polys
        .iter()
        .filter(|p| p.closed && p.points.len() >= 3)
        .cloned()
        .collect();
    if closed.is_empty() {
        return (perimeter, None);
    }
    let depth = tlaku_geom::nesting_depth(&closed);
    let area: f64 = closed
        .iter()
        .zip(&depth)
        .map(|(p, d)| {
            let a = tlaku_geom::signed_area(&p.points).abs();
            if d % 2 == 0 { a } else { -a }
        })
        .sum();
    (perimeter, Some(area.max(0.0)))
}

fn segments(polys: &[Polyline]) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    for p in polys {
        let n = p.points.len();
        if n == 1 {
            out.push((p.points[0], p.points[0]));
        }
        for w in p.points.windows(2) {
            out.push((w[0], w[1]));
        }
        if p.closed && n > 2 {
            out.push((p.points[n - 1], p.points[0]));
        }
    }
    out
}

fn point_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    if len2 <= f64::EPSILON {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    p.dist(Point::new(a.x + dx * t, a.y + dy * t))
}

fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    let o = |p: Point, q: Point, r: Point| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    o(c, d, a) * o(c, d, b) < 0.0 && o(a, b, c) * o(a, b, d) < 0.0
}

/// Distancia mínima entre dos conjuntos de trazos (0 si se cruzan o se tocan). `None` si alguno
/// está vacío o hay demasiados segmentos para compararlos.
pub fn min_distance(a: &[Polyline], b: &[Polyline]) -> Option<f64> {
    let (sa, sb) = (segments(a), segments(b));
    if sa.is_empty() || sb.is_empty() || (sa.len() as u64) * (sb.len() as u64) > MAX_PAIRS {
        return None;
    }
    let mut best = f64::INFINITY;
    for &(p, q) in &sa {
        for &(r, s) in &sb {
            if crosses(p, q, r, s) {
                return Some(0.0);
            }
            let d = point_segment(p, r, s)
                .min(point_segment(q, r, s))
                .min(point_segment(r, p, q))
                .min(point_segment(s, p, q));
            if d < best {
                best = d;
                if best <= 1e-9 {
                    return Some(0.0);
                }
            }
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Polyline {
        Polyline {
            points: vec![
                Point::new(x0, y0),
                Point::new(x1, y0),
                Point::new(x1, y1),
                Point::new(x0, y1),
            ],
            closed: true,
        }
    }

    #[test]
    fn ring_area_subtracts_the_hole() {
        let (perimeter, area) =
            area_perimeter(&[rect(0.0, 0.0, 10.0, 10.0), rect(2.0, 2.0, 4.0, 4.0)]);
        assert!((area.unwrap() - 96.0).abs() < 1e-9);
        assert!((perimeter - 48.0).abs() < 1e-9);
    }

    #[test]
    fn distance_between_separate_and_touching_shapes() {
        let a = [rect(0.0, 0.0, 10.0, 10.0)];
        let b = [rect(13.0, 0.0, 20.0, 10.0)];
        assert!((min_distance(&a, &b).unwrap() - 3.0).abs() < 1e-9);
        let c = [rect(10.0, 0.0, 20.0, 10.0)];
        assert_eq!(min_distance(&a, &c), Some(0.0));
        let d = [rect(5.0, 5.0, 15.0, 15.0)];
        assert_eq!(min_distance(&a, &d), Some(0.0));
    }
}
