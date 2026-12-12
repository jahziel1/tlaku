//! Modo `centerline`: el eje de cada trazo como trayectoria abierta o lazo cerrado.

use image::{DynamicImage, GrayImage, Luma};
use tlaku_core::bezpath::{BezPath, PathSeg};
use tlaku_trace::{TraceMode, TraceSettings, trace};

type Line = ((f64, f64), (f64, f64));
type Strokes = Vec<(Vec<(f64, f64)>, bool)>;

/// Imagen blanca de `w` x `h` con tinta negra donde `ink` es cierto.
fn canvas(w: u32, h: u32, ink: impl Fn(f64, f64) -> bool) -> DynamicImage {
    DynamicImage::ImageLuma8(GrayImage::from_fn(w, h, |x, y| {
        Luma([if ink(f64::from(x) + 0.5, f64::from(y) + 0.5) {
            0
        } else {
            255
        }])
    }))
}

/// Distancia de `(x, y)` al segmento `a`-`b`.
fn seg_dist(x: f64, y: f64, a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
}

/// Trazos gruesos de `width` px (cabo redondo) entre los pares de puntos.
fn strokes(w: u32, h: u32, width: f64, lines: &[Line]) -> DynamicImage {
    let lines = lines.to_vec();
    canvas(w, h, move |x, y| {
        lines
            .iter()
            .any(|&(a, b)| seg_dist(x, y, a, b) <= width / 2.0)
    })
}

fn centerline() -> TraceSettings {
    TraceSettings {
        mode: TraceMode::Centerline,
        ..TraceSettings::default()
    }
}

/// Puntos de una trayectoria en píxeles de la imagen (con 1 mm por píxel y Y hacia arriba,
/// `y_px = h - y`) y si es cerrada.
fn points(path: &BezPath, h: f64) -> (Vec<(f64, f64)>, bool) {
    let mut pts = Vec::new();
    let mut closed = false;
    for seg in &path.0 {
        match seg {
            PathSeg::MoveTo { to }
            | PathSeg::LineTo { to }
            | PathSeg::CubicTo { to, .. }
            | PathSeg::QuadTo { to, .. } => pts.push((to.x, h - to.y)),
            PathSeg::Close => closed = true,
        }
    }
    (pts, closed)
}

fn run(img: &DynamicImage, settings: &TraceSettings) -> Strokes {
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let res = trace(img, settings, [w, h]).unwrap();
    res.paths.iter().map(|p| points(p, h)).collect()
}

fn near(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn has_end_near(paths: &Strokes, target: (f64, f64), tol: f64) -> bool {
    paths
        .iter()
        .filter(|(_, closed)| !closed)
        .any(|(pts, _)| near(pts[0], target) <= tol || near(*pts.last().unwrap(), target) <= tol)
}

fn ends(paths: &Strokes) -> Vec<((f64, f64), (f64, f64))> {
    paths
        .iter()
        .map(|(p, _)| (p[0], *p.last().unwrap()))
        .collect()
}

#[test]
fn x_of_thick_strokes_gives_two_open_lines_with_ends_in_place() {
    let lines: [Line; 2] = [
        ((20.0, 20.0), (180.0, 180.0)),
        ((180.0, 20.0), (20.0, 180.0)),
    ];
    let img = strokes(200, 200, 6.0, &lines);
    let paths = run(&img, &centerline());
    // Las dos rectas se cruzan en línea recta: salen dos trazos, no cuatro.
    assert_eq!(paths.len(), 2, "trazos: {:?}", ends(&paths));
    assert!(paths.iter().all(|(_, closed)| !closed));
    for (a, b) in lines {
        for end in [a, b] {
            assert!(
                has_end_near(&paths, end, 1.0),
                "falta un extremo cerca de {end:?}: {:?}",
                ends(&paths)
            );
        }
    }
    // Todos los puntos están sobre el eje de alguno de los dos trazos.
    for (pts, _) in &paths {
        for &(x, y) in pts {
            let d = lines
                .iter()
                .map(|&(a, b)| seg_dist(x, y, a, b))
                .fold(f64::INFINITY, f64::min);
            assert!(d < 1.5, "punto ({x}, {y}) a {d} px del eje");
        }
    }
}

#[test]
fn thick_stroke_ends_stay_in_place() {
    // Un trazo de 14 px también termina donde termina su eje.
    let line: Line = ((30.0, 100.0), (170.0, 100.0));
    let img = strokes(200, 200, 14.0, &[line]);
    let paths = run(&img, &centerline());
    assert_eq!(paths.len(), 1, "{:?}", ends(&paths));
    assert!(has_end_near(&paths, line.0, 1.0), "{:?}", ends(&paths));
    assert!(has_end_near(&paths, line.1, 1.0), "{:?}", ends(&paths));
}

#[test]
fn ring_stroke_gives_one_closed_loop() {
    let img = canvas(200, 200, |x, y| {
        let r = (x - 100.0).hypot(y - 100.0);
        (r - 70.0).abs() <= 3.0
    });
    let paths = run(&img, &centerline());
    assert_eq!(paths.len(), 1);
    assert!(paths[0].1, "el lazo debe salir cerrado");
    for &(x, y) in &paths[0].0 {
        let r = (x - 100.0).hypot(y - 100.0);
        assert!((r - 70.0).abs() < 1.5, "radio {r}");
    }
}

#[test]
fn letter_t_gives_two_segments() {
    let lines: [Line; 2] = [
        ((30.0, 30.0), (170.0, 30.0)),
        ((100.0, 30.0), (100.0, 170.0)),
    ];
    let img = strokes(200, 200, 6.0, &lines);
    let paths = run(&img, &centerline());
    assert_eq!(paths.len(), 2, "{:?}", ends(&paths));
    assert!(paths.iter().all(|(_, closed)| !closed));
    for end in [(30.0, 30.0), (170.0, 30.0), (100.0, 170.0)] {
        assert!(
            has_end_near(&paths, end, 1.0),
            "extremo {end:?}: {:?}",
            ends(&paths)
        );
    }
}

#[test]
fn one_pixel_noise_does_not_grow_branches() {
    // Una X con barbas de 1 y 2 px pegadas a los trazos.
    let lines: [Line; 2] = [
        ((20.0, 20.0), (180.0, 180.0)),
        ((180.0, 20.0), (20.0, 180.0)),
    ];
    let base = strokes(200, 200, 6.0, &lines);
    let mut gray = base.to_luma8();
    for (x, y) in [(60u32, 54u32), (130, 70), (50, 150), (140, 128), (100, 60)] {
        // Busca tinta cerca y le pega una barba hacia arriba.
        for dy in 0..6 {
            let py = y + dy;
            if gray.get_pixel(x, py).0[0] == 0 {
                gray.put_pixel(x, py - 1, Luma([0]));
                gray.put_pixel(x, py - 2, Luma([0]));
                break;
            }
        }
    }
    let noisy = DynamicImage::ImageLuma8(gray);
    let clean = run(&base, &centerline());
    let paths = run(&noisy, &centerline());
    assert_eq!(paths.len(), clean.len(), "las barbas generaron ramas");
    // Sin podar, la misma imagen tiene más trazos (las barbas son ramas).
    let raw = TraceSettings {
        spur_px: 0,
        ..centerline()
    };
    let unpruned = run(&noisy, &raw);
    assert!(unpruned.len() >= paths.len());
}

#[test]
fn rejects_absurd_spur() {
    let img = strokes(50, 50, 4.0, &[((5.0, 5.0), (45.0, 45.0))]);
    let s = TraceSettings {
        spur_px: 100_000,
        ..centerline()
    };
    assert!(trace(&img, &s, [50.0, 50.0]).is_err());
}

/// Rendimiento: 2000x2000 con un entramado de trazos. Se corre en release:
/// `cargo test -p tlaku-trace --release --test centerline -- --ignored`.
#[test]
#[ignore = "solo en release"]
fn big_image_is_fast() {
    let mut lines: Vec<Line> = Vec::new();
    for i in 0..20 {
        let o = 50.0 + f64::from(i) * 95.0;
        lines.push(((o, 40.0), (1960.0 - o, 1960.0)));
        lines.push(((40.0, o), (1960.0, 1960.0 - o)));
    }
    let img = strokes(2000, 2000, 9.0, &lines);
    let t = std::time::Instant::now();
    let res = trace(&img, &centerline(), [400.0, 400.0]).unwrap();
    let secs = t.elapsed().as_secs_f64();
    eprintln!("2000x2000: {} trazos en {secs:.2} s", res.paths.len());
    assert!(!res.paths.is_empty());
    assert!(secs < 5.0, "{secs} s");
}
