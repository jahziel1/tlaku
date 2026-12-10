//! Pruebas de `recognize_shape`: trazos sintéticos con ruido determinista (semilla fija).

use super::*;
use crate::recognize_fit::ellipse_distance;
use std::f64::consts::PI;

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Generador congruencial: el mismo ruido en cada corrida.
struct Noise(u64);

impl Noise {
    fn new(seed: u64) -> Self {
        Noise(seed)
    }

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

fn rot(p: (f64, f64), deg: f64) -> (f64, f64) {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
}

/// Círculo trazado con una vuelta y un poco más (la mano se pasa), ruido radial relativo.
fn circle(n: usize, r: f64, noise: f64, seed: u64) -> Vec<Point> {
    let mut rng = Noise::new(seed);
    (0..n)
        .map(|i| {
            let a = 2.0 * PI * 1.03 * i as f64 / (n - 1) as f64;
            let rr = r * (1.0 + rng.next(noise));
            pt(50.0 + rr * a.cos(), 40.0 + rr * a.sin())
        })
        .collect()
}

/// Elipse de semiejes `a`, `b` girada `deg`.
fn ellipse(n: usize, a: f64, b: f64, deg: f64, noise: f64, seed: u64) -> Vec<Point> {
    let mut rng = Noise::new(seed);
    (0..n)
        .map(|i| {
            let t = 2.0 * PI * 1.02 * i as f64 / (n - 1) as f64;
            let local = (
                a * t.cos() + rng.next(noise * b),
                b * t.sin() + rng.next(noise * b),
            );
            let r = rot(local, deg);
            pt(60.0 + r.0, 30.0 + r.1)
        })
        .collect()
}

/// Puntos a lo largo de un polígono cerrado `verts` (sentido dado), con `per_edge` por lado y
/// ruido perpendicular `noise` (mm). El final queda cerca del inicio.
fn trace(verts: &[(f64, f64)], per_edge: usize, noise: f64, seed: u64) -> Vec<Point> {
    let mut rng = Noise::new(seed);
    let n = verts.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (verts[i], verts[(i + 1) % n]);
        for k in 0..per_edge {
            let t = k as f64 / per_edge as f64;
            out.push(pt(
                a.0 + t * (b.0 - a.0) + rng.next(noise),
                a.1 + t * (b.1 - a.1) + rng.next(noise),
            ));
        }
    }
    let first = out[0];
    out.push(pt(first.x + rng.next(noise), first.y + rng.next(noise)));
    out
}

/// Rectángulo `w` x `h` con esquinas redondeadas (radio `corner`), girado `deg` alrededor de (40, 40).
fn rounded_rect(w: f64, h: f64, corner: f64, deg: f64, noise: f64, seed: u64) -> Vec<Point> {
    let mut rng = Noise::new(seed);
    let (hw, hh) = (w / 2.0, h / 2.0);
    let mut local: Vec<(f64, f64)> = Vec::new();
    // Recorrido antihorario: cada esquina es un cuarto de círculo.
    let corners = [
        (hw - corner, -hh + corner, -90.0),
        (hw - corner, hh - corner, 0.0),
        (-hw + corner, hh - corner, 90.0),
        (-hw + corner, -hh + corner, 180.0),
    ];
    for (cx, cy, start) in corners {
        for k in 0..=6 {
            let a = (start + 90.0 * k as f64 / 6.0).to_radians();
            local.push((cx + corner * a.cos(), cy + corner * a.sin()));
        }
    }
    // Densifica los lados entre las esquinas.
    let m = local.len();
    let mut dense: Vec<(f64, f64)> = Vec::new();
    for i in 0..m {
        let (a, b) = (local[i], local[(i + 1) % m]);
        let steps = ((a.0 - b.0).hypot(a.1 - b.1) / 1.0).ceil().max(1.0) as usize;
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            dense.push((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)));
        }
    }
    let mut out: Vec<Point> = dense
        .iter()
        .map(|&p| {
            let r = rot(p, deg);
            pt(40.0 + r.0 + rng.next(noise), 40.0 + r.1 + rng.next(noise))
        })
        .collect();
    let first = out[0];
    out.push(first);
    out
}

fn reg_polygon(n: usize, r: f64, phase_deg: f64) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let a = (phase_deg + 360.0 * i as f64 / n as f64).to_radians();
            (50.0 + r * a.cos(), 50.0 + r * a.sin())
        })
        .collect()
}

fn run(points: &[Point]) -> Option<RecognizedShape> {
    recognize_shape(points, RecognizeOptions::default())
}

fn close_to(got: f64, want: f64, tol_rel: f64) -> bool {
    (got - want).abs() <= tol_rel * want.abs()
}

/// Diferencia entre ángulos de eje (módulo 180°).
fn axis_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

#[test]
fn a_noisy_circle_is_a_circle() {
    for seed in 1..=5 {
        let s = run(&circle(140, 20.0, 0.02, seed)).expect("círculo");
        assert_eq!(s.kind, ShapeKind::Circle, "semilla {seed}: {s:?}");
        assert!(s.closed && s.vertices.is_empty());
        assert!(close_to(s.rx, 20.0, 0.03) && s.rx == s.ry, "{s:?}");
        assert!(close_to(s.center.x, 50.0, 0.03) || (s.center.x - 50.0).abs() < 0.6);
        assert!((s.center.y - 40.0).abs() < 0.6, "{s:?}");
        assert!(s.rel_error < 0.02 && s.error_mm > 0.0);
    }
}

#[test]
fn a_rotated_ellipse_keeps_its_axes_and_angle() {
    for seed in 1..=4 {
        let s = run(&ellipse(160, 30.0, 15.0, 30.0, 0.02, seed)).expect("elipse");
        assert_eq!(s.kind, ShapeKind::Ellipse, "semilla {seed}: {s:?}");
        assert!(
            close_to(s.rx, 30.0, 0.05) && close_to(s.ry, 15.0, 0.05),
            "{s:?}"
        );
        assert!(axis_diff(s.rotation_deg, 30.0) < 3.0, "{s:?}");
        assert!((s.center.x - 60.0).abs() < 1.0 && (s.center.y - 30.0).abs() < 1.0);
        assert!(s.rotation_deg >= 0.0 && s.rotation_deg < 180.0);
    }
}

#[test]
fn an_ellipse_tilted_past_ninety_degrees_is_normalized() {
    let s = run(&ellipse(160, 30.0, 15.0, 150.0, 0.02, 7)).expect("elipse");
    assert_eq!(s.kind, ShapeKind::Ellipse);
    assert!(close_to(s.rx, 30.0, 0.05), "{s:?}");
    assert!(
        axis_diff(s.rotation_deg, 150.0) < 3.0 && s.rotation_deg > 90.0,
        "{s:?}"
    );
}

#[test]
fn a_rotated_rectangle_with_rounded_corners_is_a_rect() {
    for seed in 1..=4 {
        let s = run(&rounded_rect(50.0, 30.0, 3.0, 20.0, 0.25, seed)).expect("rect");
        assert_eq!(s.kind, ShapeKind::Rect, "semilla {seed}: {s:?}");
        assert!(axis_diff(s.rotation_deg, 20.0) < 3.0, "{s:?}");
        assert!(
            close_to(s.rx, 25.0, 0.05) && close_to(s.ry, 15.0, 0.05),
            "{s:?}"
        );
        assert_eq!(s.vertices.len(), 4);
        assert!(s.closed);
        // Las cuatro esquinas forman un rectángulo: la diagonal vale lo mismo en las dos.
        let (v, d1, d2) = (&s.vertices, 0, 0);
        let _ = (d1, d2);
        let diag_a = v[0].dist(v[2]);
        let diag_b = v[1].dist(v[3]);
        assert!((diag_a - diag_b).abs() < 1e-6, "{v:?}");
    }
}

#[test]
fn a_rectangle_two_degrees_off_is_straightened() {
    let s = run(&rounded_rect(50.0, 30.0, 3.0, 2.0, 0.2, 3)).expect("rect");
    assert_eq!(s.kind, ShapeKind::Rect);
    assert_eq!(s.rotation_deg, 0.0, "{s:?}");
    assert!(
        close_to(s.rx, 25.0, 0.05) && close_to(s.ry, 15.0, 0.05),
        "{s:?}"
    );
    // Y a 88° (tumbado) también queda recto, con los semilados intercambiados.
    let s = run(&rounded_rect(50.0, 30.0, 3.0, 88.0, 0.2, 4)).expect("rect");
    assert_eq!(s.kind, ShapeKind::Rect);
    assert_eq!(s.rotation_deg, 0.0, "{s:?}");
    assert!(
        close_to(s.rx, 15.0, 0.05) && close_to(s.ry, 25.0, 0.05),
        "{s:?}"
    );
}

#[test]
fn a_triangle_has_three_vertices() {
    let tri = [(10.0, 10.0), (70.0, 15.0), (35.0, 65.0)];
    for seed in 1..=4 {
        let s = run(&trace(&tri, 30, 0.3, seed)).expect("triángulo");
        assert_eq!(s.kind, ShapeKind::Polygon, "semilla {seed}: {s:?}");
        assert_eq!(s.vertices.len(), 3);
        for t in tri {
            let d = s
                .vertices
                .iter()
                .map(|v| v.dist(pt(t.0, t.1)))
                .fold(f64::INFINITY, f64::min);
            assert!(d < 2.0, "vértice {t:?} a {d} mm: {s:?}");
        }
    }
}

#[test]
fn a_hexagon_has_six_vertices_counterclockwise() {
    let hex = reg_polygon(6, 25.0, 12.0);
    for seed in 1..=4 {
        let s = run(&trace(&hex, 25, 0.3, seed)).expect("hexágono");
        assert_eq!(s.kind, ShapeKind::Polygon, "semilla {seed}: {s:?}");
        assert_eq!(s.vertices.len(), 6);
        let area: f64 = (0..6)
            .map(|i| {
                let (a, b) = (s.vertices[i], s.vertices[(i + 1) % 6]);
                a.x * b.y - a.y * b.x
            })
            .sum();
        assert!(area > 0.0, "antihorario");
        assert!((s.center.x - 50.0).abs() < 1.0 && (s.center.y - 50.0).abs() < 1.0);
        assert_eq!((s.rx, s.ry, s.rotation_deg), (0.0, 0.0, 0.0));
    }
}

#[test]
fn a_pentagon_and_an_irregular_quadrilateral_are_polygons() {
    let s = run(&trace(&reg_polygon(5, 25.0, 90.0), 25, 0.3, 2)).expect("pentágono");
    assert_eq!((s.kind, s.vertices.len()), (ShapeKind::Polygon, 5), "{s:?}");
    let quad = [(10.0, 10.0), (70.0, 20.0), (60.0, 60.0), (20.0, 45.0)];
    let s = run(&trace(&quad, 30, 0.3, 3)).expect("cuadrilátero");
    assert_eq!((s.kind, s.vertices.len()), (ShapeKind::Polygon, 4), "{s:?}");
}

#[test]
fn a_shaky_line_is_a_line() {
    let mut rng = Noise::new(11);
    let pts: Vec<Point> = (0..80)
        .map(|i| {
            let t = i as f64 / 79.0;
            let (x, y) = (10.0 + 80.0 * t, 20.0 + 35.0 * t);
            pt(x + rng.next(0.5), y + rng.next(0.5))
        })
        .collect();
    let s = run(&pts).expect("recta");
    assert_eq!(s.kind, ShapeKind::Line);
    assert!(!s.closed && s.vertices.len() == 2);
    assert!(s.vertices[0].dist(pt(10.0, 20.0)) < 2.0, "{s:?}");
    assert!(s.vertices[1].dist(pt(90.0, 55.0)) < 2.0, "{s:?}");
    assert!(s.center.dist(pt(50.0, 37.5)) < 1.5);
}

#[test]
fn a_scribble_and_a_spiral_are_nothing() {
    let mut rng = Noise::new(5);
    let (mut x, mut y) = (40.0f64, 40.0f64);
    let scribble: Vec<Point> = (0..200)
        .map(|_| {
            x = (x + rng.next(9.0)).clamp(0.0, 80.0);
            y = (y + rng.next(9.0)).clamp(0.0, 80.0);
            pt(x, y)
        })
        .collect();
    assert!(run(&scribble).is_none());
    // Garabato cerrado: la misma caminata devuelta al inicio.
    let mut closed = scribble.clone();
    closed.push(scribble[0]);
    assert!(run(&closed).is_none());
    let spiral: Vec<Point> = (0..200)
        .map(|i| {
            let a = 3.0 * 2.0 * PI * i as f64 / 199.0;
            let r = 2.0 + 18.0 * i as f64 / 199.0;
            pt(50.0 + r * a.cos(), 50.0 + r * a.sin())
        })
        .collect();
    assert!(run(&spiral).is_none());
}

#[test]
fn a_figure_eight_is_nothing() {
    for amp in [20.0, 25.0, 30.0] {
        let pts: Vec<Point> = (0..160)
            .map(|i| {
                let t = 2.0 * PI * i as f64 / 159.0;
                pt(50.0 + 30.0 * t.sin(), 50.0 + amp * (2.0 * t).sin())
            })
            .collect();
        assert!(run(&pts).is_none(), "alto {amp}: {:?}", run(&pts));
    }
}

#[test]
fn an_open_u_is_never_a_closed_shape() {
    let u = [(10.0, 60.0), (10.0, 10.0), (50.0, 10.0), (50.0, 60.0)];
    let mut rng = Noise::new(9);
    let mut pts = Vec::new();
    for w in u.windows(2) {
        for k in 0..30 {
            let t = k as f64 / 30.0;
            pts.push(pt(
                w[0].0 + t * (w[1].0 - w[0].0) + rng.next(0.3),
                w[0].1 + t * (w[1].1 - w[0].1) + rng.next(0.3),
            ));
        }
    }
    pts.push(pt(50.0, 60.0));
    match run(&pts) {
        None => {}
        Some(s) => assert_eq!(s.kind, ShapeKind::Line, "{s:?}"),
    }
}

#[test]
fn an_open_arc_is_not_a_circle() {
    // Tres cuartos de círculo: el final queda lejos del inicio.
    let arc: Vec<Point> = (0..100)
        .map(|i| {
            let a = 1.5 * PI * i as f64 / 99.0;
            pt(50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin())
        })
        .collect();
    assert!(run(&arc).is_none());
}

#[test]
fn a_nearly_round_ellipse_is_a_circle() {
    for ratio in [1.0, 0.95, 0.92] {
        let s = run(&ellipse(150, 20.0, 20.0 * ratio, 40.0, 0.01, 21)).expect("forma");
        assert_eq!(s.kind, ShapeKind::Circle, "relación {ratio}: {s:?}");
        assert!(close_to(s.rx, 20.0, 0.06));
    }
    // Una relación 0,8 ya es una elipse.
    let s = run(&ellipse(150, 20.0, 16.0, 40.0, 0.01, 21)).expect("elipse");
    assert_eq!(s.kind, ShapeKind::Ellipse, "{s:?}");
}

#[test]
fn sampling_density_does_not_change_the_answer() {
    // Muchos puntos amontonados en un tramo (la mano se frena): el remuestreo lo compensa.
    let mut pts = circle(60, 20.0, 0.01, 31);
    let extra: Vec<Point> = (0..200)
        .map(|i| {
            let a = 0.4 + 0.2 * i as f64 / 199.0;
            pt(50.0 + 20.0 * a.cos(), 40.0 + 20.0 * a.sin())
        })
        .collect();
    pts.splice(10..10, extra);
    let s = run(&pts).expect("círculo");
    assert_eq!(s.kind, ShapeKind::Circle, "{s:?}");
    assert!(close_to(s.rx, 20.0, 0.03));
}

#[test]
fn the_stroke_is_recognized_far_from_the_origin_and_at_any_scale() {
    let big: Vec<Point> = circle(120, 20.0, 0.015, 8)
        .iter()
        .map(|p| pt(p.x * 10.0 + 5000.0, p.y * 10.0 - 3000.0))
        .collect();
    let s = run(&big).expect("círculo");
    assert_eq!(s.kind, ShapeKind::Circle);
    assert!(close_to(s.rx, 200.0, 0.03), "{s:?}");
    assert!((s.center.x - 5500.0).abs() < 6.0 && (s.center.y + 2600.0).abs() < 6.0);
    // Una elipse pequeña (3 mm).
    let tiny: Vec<Point> = ellipse(100, 2.0, 1.0, 10.0, 0.01, 2).clone();
    let s = run(&tiny).expect("elipse");
    assert_eq!(s.kind, ShapeKind::Ellipse);
}

#[test]
fn max_rel_error_controls_the_threshold() {
    let rough = circle(140, 20.0, 0.12, 4);
    assert!(
        recognize_shape(
            &rough,
            RecognizeOptions {
                max_rel_error: 0.001
            }
        )
        .is_none(),
        "un umbral diminuto no reconoce nada"
    );
    assert!(
        recognize_shape(
            &rough,
            RecognizeOptions {
                max_rel_error: f64::NAN
            }
        )
        .is_some()
    );
    assert!(
        recognize_shape(
            &rough,
            RecognizeOptions {
                max_rel_error: -1.0
            }
        )
        .is_none()
    );
    assert!(recognize_shape(&rough, RecognizeOptions { max_rel_error: 0.0 }).is_none());
}

#[test]
fn degenerate_inputs_return_none_without_panicking() {
    assert!(run(&[]).is_none());
    assert!(run(&[pt(1.0, 1.0)]).is_none());
    assert!(run(&circle(7, 20.0, 0.0, 1)).is_none(), "menos de 8 puntos");
    assert!(run(&vec![pt(5.0, 5.0); 50]).is_none(), "puntos repetidos");
    assert!(
        run(&circle(50, 0.5, 0.0, 1)).is_none(),
        "diagonal menor de 2 mm"
    );
    assert!(run(&vec![pt(f64::NAN, 3.0); 30]).is_none());
    assert!(run(&vec![pt(f64::INFINITY, f64::NEG_INFINITY); 30]).is_none());
    // Un NaN suelto en un círculo bueno se ignora.
    let mut c = circle(100, 20.0, 0.01, 2);
    c[40] = pt(f64::NAN, 1.0);
    c[41] = pt(1.0, f64::INFINITY);
    let s = run(&c).expect("círculo");
    assert_eq!(s.kind, ShapeKind::Circle);
    // Solo puntos no finitos más unos pocos buenos.
    let mut few = vec![pt(f64::NAN, f64::NAN); 20];
    few.extend((0..5).map(|i| pt(i as f64, 0.0)));
    assert!(run(&few).is_none());
    // Coordenadas gigantes.
    let huge: Vec<Point> = (0..30).map(|i| pt(i as f64 * 1e300, 0.0)).collect();
    let _ = run(&huge);
}

#[test]
fn collinear_and_back_and_forth_strokes_never_give_nan() {
    let line: Vec<Point> = (0..40)
        .map(|i| pt(5.0 + i as f64, 7.0 + i as f64))
        .collect();
    let s = run(&line).expect("recta");
    assert_eq!(s.kind, ShapeKind::Line);
    assert!(s.error_mm < 1e-9);
    // Ida y vuelta por la misma recta: cerrado, pero solo cabe una recta.
    let mut there_and_back: Vec<Point> = (0..30).map(|i| pt(i as f64 * 2.0, 10.0)).collect();
    there_and_back.extend((0..30).rev().map(|i| pt(i as f64 * 2.0, 10.0)));
    match run(&there_and_back) {
        None => {}
        Some(s) => {
            assert_eq!(s.kind, ShapeKind::Line, "{s:?}");
            assert!(!s.closed && s.error_mm.is_finite());
        }
    }
    // Todos en una vertical y en una horizontal.
    let v: Vec<Point> = (0..30).map(|i| pt(3.0, i as f64)).collect();
    assert_eq!(run(&v).map(|s| s.kind), Some(ShapeKind::Line));
    let h: Vec<Point> = (0..30).map(|i| pt(i as f64, 3.0)).collect();
    assert_eq!(run(&h).map(|s| s.kind), Some(ShapeKind::Line));
}

#[test]
fn ellipse_distance_matches_known_cases() {
    // Sobre los ejes y en el borde.
    assert!((ellipse_distance(4.0, 2.0, 6.0, 0.0) - 2.0).abs() < 1e-9);
    assert!((ellipse_distance(4.0, 2.0, 0.0, 5.0) - 3.0).abs() < 1e-9);
    assert!(ellipse_distance(4.0, 2.0, 4.0, 0.0).abs() < 1e-9);
    assert!(ellipse_distance(4.0, 2.0, 0.0, -2.0).abs() < 1e-9);
    // Círculo: |r - ρ|.
    assert!((ellipse_distance(3.0, 3.0, 4.0, 3.0) - 2.0).abs() < 1e-9);
    assert!((ellipse_distance(3.0, 3.0, 0.0, 0.0) - 3.0).abs() < 1e-9);
    // Un punto genérico: contra la búsqueda por fuerza bruta.
    let (a, b, u, v) = (4.0, 1.5, 2.2, 3.1);
    let brute = (0..200_000)
        .map(|i| {
            let t = 2.0 * PI * i as f64 / 200_000.0;
            (a * t.cos() - u).hypot(b * t.sin() - v)
        })
        .fold(f64::INFINITY, f64::min);
    assert!((ellipse_distance(a, b, u, v) - brute).abs() < 1e-4);
    // Ejes intercambiados y signos: simétrica.
    assert!((ellipse_distance(1.5, 4.0, v, u) - brute).abs() < 1e-4);
    assert!((ellipse_distance(a, b, -u, -v) - brute).abs() < 1e-4);
}

#[test]
fn the_output_is_deterministic() {
    let pts = ellipse(160, 30.0, 15.0, 30.0, 0.02, 3);
    assert_eq!(run(&pts), run(&pts));
}

#[test]
fn many_seeds_give_the_same_kind() {
    let tri = [(10.0, 10.0), (70.0, 15.0), (35.0, 65.0)];
    let hex = reg_polygon(6, 25.0, 12.0);
    for seed in 100..130 {
        let k = |p: Vec<Point>| run(&p).map(|s| (s.kind, s.vertices.len()));
        assert_eq!(
            k(circle(120, 20.0, 0.02, seed)),
            Some((ShapeKind::Circle, 0)),
            "círculo {seed}"
        );
        assert_eq!(
            k(ellipse(140, 30.0, 15.0, 30.0, 0.02, seed)),
            Some((ShapeKind::Ellipse, 0)),
            "elipse {seed}"
        );
        assert_eq!(
            k(rounded_rect(50.0, 30.0, 3.0, 20.0, 0.3, seed)),
            Some((ShapeKind::Rect, 4)),
            "rect {seed}"
        );
        assert_eq!(
            k(trace(&tri, 30, 0.3, seed)),
            Some((ShapeKind::Polygon, 3)),
            "triángulo {seed}"
        );
        assert_eq!(
            k(trace(&hex, 25, 0.3, seed)),
            Some((ShapeKind::Polygon, 6)),
            "hexágono {seed}"
        );
    }
}

#[test]
fn random_strokes_never_panic_or_return_nan() {
    let mut rng = Noise::new(99);
    for round in 0..400 {
        let n = (rng.next(40.0) + 40.0) as usize;
        let scale = [1e-6, 0.01, 1.0, 100.0, 1e6][round % 5];
        let pts: Vec<Point> = (0..n)
            .map(|i| match round % 4 {
                // Coordenadas al azar.
                0 => pt(rng.next(scale), rng.next(scale)),
                // Muchos puntos repetidos.
                1 => pt((i / 7) as f64 * scale, ((i / 11) % 3) as f64 * scale),
                // Casi alineados.
                2 => pt(i as f64 * scale, i as f64 * scale + rng.next(scale * 1e-9)),
                // Un círculo con puntos duplicados.
                _ => {
                    let a = (i / 2) as f64 * 0.3;
                    pt(scale * a.cos(), scale * a.sin())
                }
            })
            .collect();
        if let Some(s) = run(&pts) {
            assert!(s.error_mm.is_finite() && s.rel_error.is_finite(), "{s:?}");
            assert!(s.center.x.is_finite() && s.center.y.is_finite(), "{s:?}");
            assert!(s.rx.is_finite() && s.ry.is_finite() && s.rotation_deg.is_finite());
            assert!(
                s.vertices
                    .iter()
                    .all(|v| v.x.is_finite() && v.y.is_finite())
            );
            assert!(s.rel_error <= DEFAULT_MAX_REL_ERROR + 1e-9);
        }
    }
}
