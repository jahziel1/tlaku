use super::*;
use crate::testutil::{inside, segments};
use tlaku_core::bezpath::PathSeg;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Rectángulo `M L L L Z` antihorario: aristas 0 abajo, 1 derecha, 2 arriba y 3 izquierda (cierre).
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    BezPath(vec![
        PathSeg::MoveTo { to: p(x0, y0) },
        PathSeg::LineTo { to: p(x1, y0) },
        PathSeg::LineTo { to: p(x1, y1) },
        PathSeg::LineTo { to: p(x0, y1) },
        PathSeg::Close,
    ])
}

/// El mismo rectángulo en sentido horario.
fn rect_cw(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    BezPath(vec![
        PathSeg::MoveTo { to: p(x0, y0) },
        PathSeg::LineTo { to: p(x0, y1) },
        PathSeg::LineTo { to: p(x1, y1) },
        PathSeg::LineTo { to: p(x1, y0) },
        PathSeg::Close,
    ])
}

fn poly(sub: &BezPath) -> Polyline {
    flat_contour(sub).unwrap()
}

fn params(kind: EdgeJointKind, fit: f64) -> EdgeJointParams {
    EdgeJointParams {
        kind,
        fit_mm: fit,
        ..EdgeJointParams::default()
    }
}

/// Dos placas lado a lado que se juntan por `x = 60` (A a la izquierda con el macho, B a la
/// derecha con la hembra).
fn plates(p: &EdgeJointParams) -> (BezPath, BezPath) {
    let a = rect(0.0, 0.0, 60.0, 40.0);
    let b = rect(60.0, 0.0, 120.0, 40.0);
    // Arista 1 de A (derecha) y arista 3 de B (izquierda, el cierre).
    let (ra, rb) = joint_pair((&a, 1), (&b, 3), p, EdgeRole::Male).unwrap();
    (ra.path, rb.path)
}

/// Cada punto de las dos placas originales pertenece a una sola placa nueva, y nada más.
fn assert_complementary(a: &BezPath, b: &BezPath) {
    let (pa, pb) = (poly(a), poly(b));
    let n = 240;
    for i in 0..n {
        for j in 0..n {
            let x = -5.0 + (i as f64 + 0.37) * 135.0 / n as f64;
            let y = -5.0 + (j as f64 + 0.61) * 50.0 / n as f64;
            let in_a = inside(std::slice::from_ref(&pa), x, y);
            let in_b = inside(std::slice::from_ref(&pb), x, y);
            let original = (0.0..120.0).contains(&x) && (0.0..40.0).contains(&y);
            assert!(!(in_a && in_b), "traslape en ({x}, {y})");
            assert_eq!(in_a || in_b, original, "({x}, {y}): a={in_a} b={in_b}");
        }
    }
}

#[test]
fn every_kind_is_complementary_without_clearance() {
    for p in [
        params(EdgeJointKind::Fingers, 0.0),
        EdgeJointParams {
            width_mm: 6.0,
            depth_mm: 5.0,
            ..params(EdgeJointKind::Fingers, 0.0)
        },
        params(EdgeJointKind::Dovetail, 0.0),
        EdgeJointParams {
            count: 1,
            angle_deg: 20.0,
            ..params(EdgeJointKind::Dovetail, 0.0)
        },
    ] {
        let (a, b) = plates(&p);
        assert_complementary(&a, &b);
    }
}

#[test]
fn the_other_side_can_carry_the_male() {
    let p = params(EdgeJointKind::Fingers, 0.0);
    let a = rect(0.0, 0.0, 60.0, 40.0);
    let b = rect(60.0, 0.0, 120.0, 40.0);
    let (rb, ra) = joint_pair((&b, 3), (&a, 1), &p, EdgeRole::Male).unwrap();
    assert_complementary(&ra.path, &rb.path);
}

#[test]
fn clockwise_contours_also_grow_outward() {
    let p = params(EdgeJointKind::Fingers, 0.0);
    let a = rect_cw(0.0, 0.0, 60.0, 40.0);
    let b = rect_cw(60.0, 0.0, 120.0, 40.0);
    // En sentido horario la arista derecha de A es la 2 (arriba hacia abajo) y la izquierda de B la 0.
    let edges = contour_edges(&a).unwrap();
    assert!((edges[2].from.x - 60.0).abs() < 1e-9 && (edges[2].to.x - 60.0).abs() < 1e-9);
    let (ra, rb) = joint_pair((&a, 2), (&b, 0), &p, EdgeRole::Male).unwrap();
    assert_complementary(&ra.path, &rb.path);
}

/// Distancia mínima entre los dientes de una placa y las ranuras de la otra, sin contar los trazos
/// sobre la arista común `x = 60` (que se tocan por diseño) ni las esquinas.
fn gap_between(a: &BezPath, b: &BezPath) -> f64 {
    let off_baseline = |s: Vec<(Point, Point)>| -> Vec<(Point, Point)> {
        s.into_iter()
            .filter(|(u, v)| {
                // Solo los lados y las puntas de los dientes y ranuras (entre 60 y 64 mm).
                let inside = |q: &Point| q.x >= 60.0 - 1e-9 && q.x <= 64.0;
                inside(u) && inside(v) && !((u.x - 60.0).abs() < 1e-9 && (v.x - 60.0).abs() < 1e-9)
            })
            .collect()
    };
    let sa = off_baseline(segments(&poly(a)));
    let sb = off_baseline(segments(&poly(b)));
    let mut gap = f64::MAX;
    for (u, v) in &sa {
        for (r, w) in &sb {
            gap = gap.min(seg_seg_dist(*u, *v, *r, *w));
        }
    }
    gap
}

#[test]
fn clearance_leaves_half_the_fit_on_each_side() {
    for kind in [EdgeJointKind::Fingers, EdgeJointKind::Dovetail] {
        for fit in [0.1, 0.25] {
            let p = params(kind, fit);
            let (a, b) = plates(&p);
            let (pa, pb) = (poly(&a), poly(&b));
            // Nunca se traslapan.
            for i in 0..200 {
                for j in 0..200 {
                    let x = 40.0 + (i as f64 + 0.37) * 40.0 / 200.0;
                    let y = (j as f64 + 0.61) * 40.0 / 200.0;
                    assert!(
                        !(inside(std::slice::from_ref(&pa), x, y)
                            && inside(std::slice::from_ref(&pb), x, y)),
                        "{kind:?} fit {fit}: traslape en ({x}, {y})"
                    );
                }
            }
            let gap = gap_between(&a, &b);
            assert!(
                (gap - fit / 2.0).abs() < 1e-9,
                "{kind:?} fit {fit}: aire {gap}"
            );
        }
    }
}

#[test]
fn fingers_use_the_same_cells_as_the_boxes() {
    let p = EdgeJointParams {
        width_mm: 6.0,
        ..params(EdgeJointKind::Fingers, 0.0)
    };
    let a = rect(0.0, 0.0, 60.0, 40.0);
    let out = apply_edges(&a, &[(1, EdgeRole::Male)], &p).unwrap();
    // Las celdas de una arista de 40 mm con dedos de 6 mm son las de `Cells::plan`.
    let cells = Cells::plan(0.0, 40.0, 6.0);
    let tips: Vec<f64> = segments(&poly(&out.path))
        .into_iter()
        .filter(|(u, v)| (u.x - 63.0).abs() < 1e-9 && (v.x - 63.0).abs() < 1e-9)
        .map(|(u, v)| u.y.min(v.y))
        .collect();
    assert_eq!(tips.len(), cells.n / 2);
    for (i, y) in tips.iter().enumerate() {
        assert!((y - cells.at(2 * i + 1)).abs() < 1e-9, "{y}");
    }
    // Los extremos quedan a ras: las esquinas no se mueven.
    let pts = &poly(&out.path).points;
    for corner in [p_(60.0, 0.0), p_(60.0, 40.0)] {
        assert!(pts.iter().any(|q| q.dist(corner) < 1e-9));
    }
}

fn p_(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn dovetail_flares_by_the_angle_and_leaves_the_other_edges() {
    let p = params(EdgeJointKind::Dovetail, 0.0);
    let a = rect(0.0, 0.0, 60.0, 40.0);
    let out = apply_edges(&a, &[(1, EdgeRole::Male)], &p).unwrap();
    let flat = poly(&out.path);
    let s = JointsParams {
        neck_mm: p.width_mm,
        depth_mm: p.depth_mm,
        angle_deg: p.angle_deg,
        ..JointsParams::default()
    }
    .dovetail_shape();
    // La punta es más ancha que el cuello: no se puede sacar tirando en perpendicular.
    assert!(s.tip_half > s.neck_half);
    let tips = flat
        .points
        .iter()
        .filter(|q| (q.x - (60.0 + p.depth_mm)).abs() < 1e-9)
        .count();
    assert_eq!(tips, 2 * p.count as usize);
    // Las demás aristas siguen donde estaban.
    for corner in [p_(0.0, 0.0), p_(60.0, 0.0), p_(60.0, 40.0), p_(0.0, 40.0)] {
        assert!(flat.points.iter().any(|q| q.dist(corner) < 1e-9));
    }
}

#[test]
fn tab_slot_cuts_through_slots_at_the_offset() {
    let p = EdgeJointParams {
        kind: EdgeJointKind::TabSlot,
        width_mm: 8.0,
        depth_mm: 3.0,
        count: 3,
        offset_mm: 12.0,
        fit_mm: 0.2,
        ..EdgeJointParams::default()
    };
    // A es la placa con pestañas (su arista derecha) y B la de ranuras: la ranura va a 12 mm de su
    // arista izquierda, hacia adentro.
    let a = rect(0.0, 0.0, 60.0, 40.0);
    let b = rect(60.0, 0.0, 120.0, 40.0);
    let (ra, rb) = joint_pair((&a, 1), (&b, 3), &p, EdgeRole::Male).unwrap();
    assert!(ra.holes.is_empty());
    assert_eq!(rb.holes.len(), 3);
    // La arista de B no cambia.
    assert_eq!(rb.path, b);
    let tabs: Vec<f64> = {
        let flat = poly(&ra.path);
        let mut ys: Vec<f64> = flat
            .points
            .iter()
            .filter(|q| (q.x - 63.0).abs() < 1e-9)
            .map(|q| q.y)
            .collect();
        ys.sort_by(f64::total_cmp);
        ys.chunks(2).map(|c| (c[0] + c[1]) / 2.0).collect()
    };
    assert_eq!(tabs.len(), 3);
    let mut centers: Vec<f64> = Vec::new();
    for h in &rb.holes {
        let f = h.flatten(0.01).remove(0);
        let (min_x, max_x) = f.points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| {
            (lo.min(q.x), hi.max(q.x))
        });
        let (min_y, max_y) = f.points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| {
            (lo.min(q.y), hi.max(q.y))
        });
        // Ranura = pestaña + holgura, a `offset` de la arista.
        assert!((max_y - min_y - (p.width_mm + p.fit_mm)).abs() < 1e-9);
        assert!((max_x - min_x - (p.depth_mm + p.fit_mm)).abs() < 1e-9);
        assert!(((min_x + max_x) / 2.0 - (60.0 + p.offset_mm)).abs() < 1e-9);
        centers.push((min_y + max_y) / 2.0);
    }
    centers.sort_by(f64::total_cmp);
    for (c, t) in centers.iter().zip(&tabs) {
        assert!((c - t).abs() < 1e-9, "{c} vs {t}");
    }
}

#[test]
fn two_edges_of_the_same_contour_can_mate() {
    // Una tira: la arista de abajo lleva el macho y la de arriba la hembra.
    let strip = rect(0.0, 0.0, 60.0, 40.0);
    let p = params(EdgeJointKind::Fingers, 0.0);
    check_same_length(
        edge_length(&strip, 0).unwrap(),
        edge_length(&strip, 2).unwrap(),
    )
    .unwrap();
    let out = apply_edges(&strip, &[(0, EdgeRole::Male), (2, EdgeRole::Female)], &p).unwrap();
    let flat = poly(&out.path);
    assert!(flat.points.iter().any(|q| q.y < -2.9));
    assert!(flat.points.iter().any(|q| (q.y - 37.0).abs() < 1e-9));
    // El orden de la lista no importa.
    let rev = apply_edges(&strip, &[(2, EdgeRole::Female), (0, EdgeRole::Male)], &p).unwrap();
    assert_eq!(out.path, rev.path);
}

#[test]
fn curves_elsewhere_in_the_contour_are_kept() {
    let c = BezPath(vec![
        PathSeg::MoveTo { to: p(0.0, 0.0) },
        PathSeg::LineTo { to: p(60.0, 0.0) },
        PathSeg::LineTo { to: p(60.0, 40.0) },
        PathSeg::CubicTo {
            ctrl1: p(40.0, 55.0),
            ctrl2: p(20.0, 55.0),
            to: p(0.0, 40.0),
        },
        PathSeg::Close,
    ]);
    let edges = contour_edges(&c).unwrap();
    assert_eq!(edges.len(), 4);
    assert!(edges[0].straight && edges[1].straight && !edges[2].straight && edges[3].straight);
    let out = apply_edges(&c, &[(1, EdgeRole::Male)], &EdgeJointParams::default()).unwrap();
    assert!(
        out.path
            .0
            .iter()
            .any(|s| matches!(s, PathSeg::CubicTo { .. }))
    );
    // La arista curva no admite unión.
    let err = apply_edges(&c, &[(2, EdgeRole::Male)], &EdgeJointParams::default()).unwrap_err();
    assert!(err.message.contains('3'), "{err}");
}

#[test]
fn explicit_closing_line_is_not_a_second_edge() {
    let c = BezPath(vec![
        PathSeg::MoveTo { to: p(0.0, 0.0) },
        PathSeg::LineTo { to: p(60.0, 0.0) },
        PathSeg::LineTo { to: p(60.0, 40.0) },
        PathSeg::LineTo { to: p(0.0, 40.0) },
        PathSeg::LineTo { to: p(0.0, 0.0) },
        PathSeg::Close,
    ]);
    assert_eq!(contour_edges(&c).unwrap().len(), 4);
    // El último tramo (explícito) también se puede dentar.
    let out = apply_edges(&c, &[(3, EdgeRole::Male)], &EdgeJointParams::default()).unwrap();
    assert!(poly(&out.path).points.iter().any(|q| q.x < -2.9));
}

#[test]
fn clear_errors() {
    let fingers = EdgeJointParams::default();
    let a = rect(0.0, 0.0, 60.0, 40.0);
    // Contorno abierto.
    let open = BezPath(vec![
        PathSeg::MoveTo { to: p(0.0, 0.0) },
        PathSeg::LineTo { to: p(60.0, 0.0) },
        PathSeg::LineTo { to: p(60.0, 40.0) },
    ]);
    assert!(apply_edges(&open, &[(0, EdgeRole::Male)], &fingers).is_err());
    // Arista que no existe.
    let e = apply_edges(&a, &[(9, EdgeRole::Male)], &fingers).unwrap_err();
    assert!(e.message.contains("10") && e.message.contains('4'), "{e}");
    // Arista corta.
    let tiny = rect(0.0, 0.0, 60.0, 4.0);
    let e = apply_edges(&tiny, &[(1, EdgeRole::Male)], &fingers).unwrap_err();
    assert!(e.message.contains("4.00") && e.message.contains('2'), "{e}");
    // Misma arista dos veces.
    assert!(apply_edges(&a, &[(1, EdgeRole::Male), (1, EdgeRole::Female)], &fingers).is_err());
    // Longitudes distintas.
    let b = rect(60.0, 0.0, 120.0, 50.0);
    let e = joint_pair((&a, 1), (&b, 3), &fingers, EdgeRole::Male).unwrap_err();
    assert!(
        e.message.contains("40.00") && e.message.contains("50.00"),
        "{e}"
    );
    assert!(check_same_length(40.0, 40.04).is_ok());
    // Colas que no caben.
    let many = EdgeJointParams {
        kind: EdgeJointKind::Dovetail,
        count: 6,
        ..fingers.clone()
    };
    let e = apply_edges(&a, &[(1, EdgeRole::Male)], &many).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("count"));
    // Valores fuera de rango marcan su campo.
    let bad = EdgeJointParams {
        depth_mm: 0.0,
        ..fingers.clone()
    };
    let e = apply_edges(&a, &[(1, EdgeRole::Male)], &bad).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("depth_mm"));
    // Una ranura más honda que la placa la cruza.
    let deep = EdgeJointParams {
        depth_mm: 70.0,
        ..fingers.clone()
    };
    let e = apply_edges(&a, &[(1, EdgeRole::Female)], &deep).unwrap_err();
    assert!(
        e.message.contains("cruza") || e.message.contains("crosses"),
        "{e}"
    );
    // Ranuras pasantes fuera de la placa.
    let far = EdgeJointParams {
        kind: EdgeJointKind::TabSlot,
        offset_mm: 100.0,
        ..fingers
    };
    let e = apply_edges(&a, &[(1, EdgeRole::Female)], &far).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("offset_mm"));
}

#[test]
fn messages_exist_in_both_languages() {
    use tlaku_i18n::{Locale, with_locale};
    let bad = EdgeJointParams {
        depth_mm: 0.0,
        ..EdgeJointParams::default()
    };
    let a = rect(0.0, 0.0, 60.0, 40.0);
    let es = apply_edges(&a, &[(1, EdgeRole::Male)], &bad).unwrap_err();
    let en = with_locale(Locale::En, || {
        apply_edges(&a, &[(1, EdgeRole::Male)], &bad).unwrap_err()
    });
    assert_ne!(es.message, en.message);
    assert!(!es.message.contains("parts.edge"), "{es}");
}

#[test]
fn defaults_are_valid_for_every_kind() {
    let a = rect(0.0, 0.0, 80.0, 60.0);
    for kind in [
        EdgeJointKind::Fingers,
        EdgeJointKind::Dovetail,
        EdgeJointKind::TabSlot,
    ] {
        for role in [EdgeRole::Male, EdgeRole::Female] {
            let p = params(kind, 0.0);
            apply_edges(&a, &[(1, role)], &p).unwrap_or_else(|e| panic!("{kind:?} {role:?}: {e}"));
        }
    }
}
