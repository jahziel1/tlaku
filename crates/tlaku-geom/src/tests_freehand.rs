//! Pruebas del dibujo a mano: trazos grabados con ruido determinista (sin dependencias de azar).

use super::*;
use tlaku_core::bezpath::PathSeg;

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Generador congruencial: el mismo ruido en cada corrida.
struct Noise(u64);

impl Noise {
    /// Número en [-amp, amp].
    fn next(&mut self, amp: f64) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let unit = ((self.0 >> 11) as f64) / ((1u64 << 53) as f64);
        (unit * 2.0 - 1.0) * amp
    }
}

fn dist_to_seg(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / l2).clamp(0.0, 1.0);
    p.dist(pt(a.x + t * dx, a.y + t * dy))
}

/// Mayor distancia de los puntos del trazo al camino resultante (mm).
fn max_error(raw: &[Point], r: &FreehandResult) -> f64 {
    let flat = r.path.flatten(0.001);
    assert_eq!(flat.len(), 1, "un solo subtrayecto");
    let f = &flat[0];
    let n = f.points.len();
    let segs = if f.closed { n } else { n - 1 };
    raw.iter()
        .map(|&p| {
            (0..segs)
                .map(|i| dist_to_seg(p, f.points[i], f.points[(i + 1) % n]))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

fn circle(radius: f64, degrees: f64, samples: usize, noise: f64, seed: u64) -> Vec<Point> {
    let mut n = Noise(seed);
    (0..samples)
        .map(|i| {
            let a = (degrees * i as f64 / (samples - 1) as f64).to_radians();
            pt(
                50.0 + radius * a.cos() + n.next(noise),
                40.0 + radius * a.sin() + n.next(noise),
            )
        })
        .collect()
}

fn opts(tolerance: f64) -> FreehandOptions {
    FreehandOptions {
        tolerance,
        ..FreehandOptions::default()
    }
}

#[test]
fn circle_closes_with_few_nodes_and_bounded_error() {
    // Un círculo de 20 mm de radio cuyo final queda a ~0,7 mm del inicio.
    let raw = circle(20.0, 358.0, 240, 0.04, 7);
    let o = FreehandOptions {
        close_tolerance: 1.5,
        ..opts(0.2)
    };
    let r = fit_freehand(&raw, &[], &o).expect("trazo válido");
    assert!(r.closed);
    assert!(matches!(r.path.0.last(), Some(PathSeg::Close)));
    assert!(r.nodes <= 10, "demasiados nodos: {}", r.nodes);
    let err = max_error(&raw, &r);
    assert!(err <= 0.2 + 1e-9, "error {err} mm");
    // Con curvas bien ajustadas hay cúbicas, no una polilínea.
    assert!(
        r.path
            .0
            .iter()
            .any(|s| matches!(s, PathSeg::CubicTo { .. }))
    );
}

#[test]
fn open_stroke_far_from_start_stays_open() {
    let raw = circle(20.0, 270.0, 200, 0.04, 11);
    let o = FreehandOptions {
        close_tolerance: 1.5,
        ..opts(0.2)
    };
    let r = fit_freehand(&raw, &[], &o).unwrap();
    assert!(!r.closed);
    assert!(max_error(&raw, &r) <= 0.2 + 1e-9);
}

#[test]
fn without_close_option_a_loop_stays_open() {
    let raw = circle(20.0, 359.0, 240, 0.04, 3);
    let r = fit_freehand(&raw, &[], &opts(0.2)).unwrap();
    assert!(!r.closed);
}

#[test]
fn wavy_stroke_is_bounded_in_nodes_and_error() {
    let mut n = Noise(99);
    let raw: Vec<Point> = (0..300)
        .map(|i| {
            let x = i as f64 * 0.4;
            pt(x, 10.0 * (x / 8.0).sin() + n.next(0.05))
        })
        .collect();
    for tol in [0.1, 0.2, 0.5] {
        let r = fit_freehand(&raw, &[], &opts(tol)).unwrap();
        assert!(!r.closed);
        assert!(max_error(&raw, &r) <= tol + 1e-9, "tol {tol}");
        assert!(r.nodes <= 24, "tol {tol}: {} nodos", r.nodes);
    }
    let fine = fit_freehand(&raw, &[], &opts(0.1)).unwrap().nodes;
    let coarse = fit_freehand(&raw, &[], &opts(0.5)).unwrap().nodes;
    assert!(
        coarse <= fine,
        "más tolerancia, no más nodos ({coarse} > {fine})"
    );
}

#[test]
fn corner_is_kept_as_a_node() {
    let mut n = Noise(5);
    let mut raw = Vec::new();
    for i in 0..=60 {
        raw.push(pt(10.0 + i as f64 * 0.5, 10.0 + n.next(0.03)));
    }
    for i in 1..=60 {
        raw.push(pt(40.0 + n.next(0.03), 10.0 + i as f64 * 0.5));
    }
    let r = fit_freehand(&raw, &[], &opts(0.2)).unwrap();
    assert_eq!(r.nodes, 3, "{:?}", r.path);
    assert!(max_error(&raw, &r) <= 0.2 + 1e-9);
    let flat = &r.path.flatten(0.01)[0];
    assert!(flat.points.iter().any(|p| p.dist(pt(40.0, 10.0)) < 0.2));
}

fn tilted_line(deg: f64) -> Vec<Point> {
    let mut n = Noise(21);
    let (s, c) = deg.to_radians().sin_cos();
    (0..80)
        .map(|i| {
            let d = i as f64 * 0.5;
            pt(20.0 + d * c + n.next(0.02), 20.0 + d * s + n.next(0.02))
        })
        .collect()
}

fn angle_of(r: &FreehandResult) -> f64 {
    let f = &r.path.flatten(0.01)[0];
    let (a, b) = (f.points[0], f.points[f.points.len() - 1]);
    (b.y - a.y).atan2(b.x - a.x).to_degrees()
}

#[test]
fn nearly_straight_strokes_snap_to_45_degree_multiples() {
    let on = FreehandOptions {
        snap_angles: true,
        ..opts(0.2)
    };
    // 3° se endereza a 0° exactos; 43° a 45°; 88° a 90°.
    for (deg, want) in [(3.0, 0.0), (43.0, 45.0), (88.0, 90.0)] {
        let r = fit_freehand(&tilted_line(deg), &[], &on).unwrap();
        assert_eq!(r.nodes, 2);
        let got = angle_of(&r);
        assert!((got - want).abs() < 1e-6, "{deg}° dio {got}°");
    }
    // 20° queda como está.
    let got = angle_of(&fit_freehand(&tilted_line(20.0), &[], &on).unwrap());
    assert!((got - 20.0).abs() < 1.0, "{got}");
    // Sin la opción, 3° se queda en ~3°.
    let got = angle_of(&fit_freehand(&tilted_line(3.0), &[], &opts(0.2)).unwrap());
    assert!((got - 3.0).abs() < 1.0, "{got}");
}

#[test]
fn ends_join_to_nearby_open_paths() {
    let raw: Vec<Point> = (0..100).map(|i| pt(10.0 + i as f64 * 0.3, 10.0)).collect();
    // El final del trazo es (39,7; 10); el vecino empieza 0,4 mm más allá y 0,3 mm más arriba.
    let neighbor = Polyline {
        points: vec![pt(40.1, 10.3), pt(60.0, 30.0)],
        closed: false,
    };
    let closed_neighbor = Polyline {
        points: vec![pt(39.8, 10.0), pt(50.0, 10.0), pt(50.0, 20.0)],
        closed: true,
    };
    let o = FreehandOptions {
        join_tolerance: 1.0,
        ..opts(0.2)
    };
    let r = fit_freehand(&raw, &[closed_neighbor, neighbor.clone()], &o).unwrap();
    assert!(r.joined_end && !r.joined_start);
    let f = &r.path.flatten(0.01)[0];
    assert_eq!(*f.points.last().unwrap(), neighbor.points[0]);
    // Sin tolerancia de unión no se toca nada.
    let r = fit_freehand(&raw, &[neighbor], &opts(0.2)).unwrap();
    assert!(!r.joined_end && !r.joined_start);
    let f = &r.path.flatten(0.01)[0];
    assert!(f.points.last().unwrap().dist(pt(39.7, 10.0)) < 1e-6);
}

#[test]
fn both_ends_do_not_collapse_onto_the_same_point() {
    let raw: Vec<Point> = (0..40).map(|i| pt(10.0 + i as f64 * 0.05, 10.0)).collect();
    let neighbor = Polyline {
        points: vec![pt(11.0, 10.2), pt(30.0, 10.2)],
        closed: false,
    };
    let o = FreehandOptions {
        join_tolerance: 3.0,
        ..opts(0.05)
    };
    let r = fit_freehand(&raw, &[neighbor], &o).unwrap();
    assert!(r.joined_start ^ r.joined_end);
}

#[test]
fn degenerate_input_gives_none() {
    let o = opts(0.2);
    assert!(fit_freehand(&[], &[], &o).is_none());
    assert!(fit_freehand(&[pt(1.0, 1.0)], &[], &o).is_none());
    assert!(fit_freehand(&[pt(1.0, 1.0), pt(1.0, 1.0), pt(1.05, 1.0)], &[], &o).is_none());
    let bad = [pt(f64::NAN, 0.0), pt(f64::INFINITY, 1.0), pt(2.0, 2.0)];
    assert!(fit_freehand(&bad, &[], &o).is_none());
    // Una tolerancia absurda se reemplaza por la de siempre y no entra en pánico.
    let raw = circle(10.0, 200.0, 60, 0.0, 1);
    assert!(fit_freehand(&raw, &[], &opts(f64::NAN)).is_some());
    assert!(fit_freehand(&raw, &[], &opts(-1.0)).is_some());
}

#[test]
fn same_input_gives_same_output() {
    let raw = circle(15.0, 300.0, 150, 0.05, 42);
    let o = FreehandOptions {
        close_tolerance: 2.0,
        join_tolerance: 1.0,
        snap_angles: true,
        ..opts(0.15)
    };
    assert_eq!(fit_freehand(&raw, &[], &o), fit_freehand(&raw, &[], &o));
}
