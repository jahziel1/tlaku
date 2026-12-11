//! Pruebas del acomodo por grupos de corte (`NestPiece::group`).

use crate::geom::Pt;
use crate::tests::{bbox_of, distance, input, min_pair_distance, placed_paths, quick, rect};
use crate::*;
use std::sync::atomic::AtomicBool;

fn run(inp: &NestInput) -> Outcome {
    nest(inp, &AtomicBool::new(false), &mut |_| {}).expect("la petición es válida")
}

/// Asigna `groups[i]` a la pieza `i`.
fn with_groups(mut inp: NestInput, groups: &[u32]) -> NestInput {
    for (p, &g) in inp.pieces.iter_mut().zip(groups) {
        p.group = g;
    }
    inp
}

/// Caja que envuelve las piezas colocadas del grupo `g`.
fn group_box(inp: &NestInput, out: &Outcome, g: u32) -> (Pt, Pt) {
    let paths: Vec<Vec<Pt>> = out
        .placements
        .iter()
        .filter(|pl| inp.pieces[pl.piece].group == g)
        .flat_map(|pl| placed_paths(inp, pl))
        .collect();
    bbox_of(&paths)
}

fn overlap_area(a: (Pt, Pt), b: (Pt, Pt)) -> f64 {
    let ox = (a.1[0].min(b.1[0]) - a.0[0].max(b.0[0])).max(0.0);
    let oy = (a.1[1].min(b.1[1]) - a.0[1].max(b.0[1])).max(0.0);
    ox * oy
}

fn square_bed(side: f64) -> NestContainer {
    NestContainer::Rect {
        width: side,
        height: side,
    }
}

#[test]
fn cada_grupo_forma_un_bloque_sin_mezclarse() {
    // Dos capas de diez cuadrados de 20 mm en una cama de 100 x 100: cada capa llena dos
    // filas. Sin grupos, nada impide que se intercalen; con grupos, cada capa es un bloque.
    let inp = with_groups(
        input(
            vec![(rect(20.0, 20.0), 10), (rect(20.0, 20.0), 10)],
            square_bed(100.0),
            quick(),
        ),
        &[0, 1],
    );
    let out = run(&inp);
    assert!(out.unplaced.is_empty(), "sin colocar {:?}", out.unplaced);
    assert_eq!(out.placements.len(), 20);
    let (a, b) = (group_box(&inp, &out, 0), group_box(&inp, &out, 1));
    assert!(
        overlap_area(a, b) < 1.0,
        "los bloques se mezclan: {a:?} contra {b:?}"
    );
    // Cada bloque es compacto: 10 cuadrados de 20 mm = 4000 mm² en una caja de a lo sumo 5000.
    for (name, bx) in [("A", a), ("B", b)] {
        let area = (bx.1[0] - bx.0[0]) * (bx.1[1] - bx.0[1]);
        assert!(area <= 5000.5, "el bloque {name} se desparrama: {area}");
    }
}

#[test]
fn el_primer_grupo_se_acomoda_antes_y_los_numeros_mandan() {
    // Los mismos dos grupos con los números al revés: lo que cambia es quién queda en la
    // esquina de la gravedad.
    let make = |ga: u32, gb: u32| {
        let inp = with_groups(
            input(
                vec![(rect(30.0, 30.0), 3), (rect(20.0, 20.0), 4)],
                square_bed(100.0),
                NestOptions {
                    gravity: Gravity::BottomLeft,
                    ..quick()
                },
            ),
            &[ga, gb],
        );
        let out = run(&inp);
        assert!(out.unplaced.is_empty(), "{:?}", out.unplaced);
        (inp, out)
    };
    let (inp, out) = make(0, 1);
    let first = group_box(&inp, &out, 0);
    let (inp2, out2) = make(1, 0);
    let first2 = group_box(&inp2, &out2, 0); // ahora el grupo 0 son los cuadrados de 20 mm
    // El grupo de número menor siempre queda pegado a la esquina abajo a la izquierda.
    assert!(first.0[0] < 0.5 && first.0[1] < 0.5, "{first:?}");
    assert!(first2.0[0] < 0.5 && first2.0[1] < 0.5, "{first2:?}");
}

#[test]
fn con_un_solo_grupo_no_cambia_nada() {
    let base = input(
        vec![(rect(30.0, 20.0), 5), (rect(15.0, 15.0), 6)],
        square_bed(100.0),
        NestOptions {
            spacing: 2.0,
            ..quick()
        },
    );
    let a = run(&base);
    // El mismo grupo (aunque no sea 0) en todas las piezas: es el camino de siempre.
    let b = run(&with_groups(base.clone(), &[7, 7]));
    assert_eq!(a.placements, b.placements);
    assert_eq!(a.unplaced, b.unplaced);
    assert_eq!(a.revision, b.revision);
}

#[test]
fn la_separacion_y_el_margen_se_respetan_tambien_entre_grupos() {
    let inp = with_groups(
        input(
            vec![
                (rect(25.0, 15.0), 5),
                (rect(18.0, 18.0), 5),
                (vec![crate::tests::circle(8.0, 40)], 4),
            ],
            square_bed(120.0),
            NestOptions {
                spacing: 3.0,
                margin: 2.0,
                max_evaluations: Some(10),
                ..quick()
            },
        ),
        &[0, 1, 2],
    );
    let out = run(&inp);
    assert!(out.unplaced.is_empty(), "sin colocar {:?}", out.unplaced);
    assert_eq!(out.placements.len(), 14);
    let d = min_pair_distance(&inp, &out);
    assert!(d >= 3.0 - 0.01, "piezas a {d} mm con separación 3");
    for pl in &out.placements {
        let (lo, hi) = bbox_of(&placed_paths(&inp, pl));
        assert!(
            lo[0] >= 2.0 - 0.01 && lo[1] >= 2.0 - 0.01 && hi[0] <= 118.01 && hi[1] <= 118.01,
            "fuera del margen: {lo:?} {hi:?}"
        );
    }
}

#[test]
fn el_grupo_siguiente_llena_lo_que_deja_el_anterior() {
    // Una pieza grande de 60 x 100 deja una franja libre de 40 x 100: ahí caben los demás.
    let inp = with_groups(
        input(
            vec![(rect(60.0, 100.0), 1), (rect(40.0, 40.0), 2)],
            square_bed(100.0),
            quick(),
        ),
        &[0, 1],
    );
    let out = run(&inp);
    assert!(out.unplaced.is_empty(), "sin colocar {:?}", out.unplaced);
    let (lo, hi) = group_box(&inp, &out, 1);
    let big = group_box(&inp, &out, 0);
    assert!(overlap_area(big, (lo, hi)) < 1.0);
    assert!((out.utilization - 92.0).abs() < 1e-6, "{}", out.utilization);
}

#[test]
fn un_grupo_que_no_cabe_en_lo_libre_queda_sin_colocar() {
    // La pieza del grupo 0 deja 30 mm libres; la del grupo 1 mide 40: no se mezcla a la fuerza.
    let inp = with_groups(
        input(
            vec![(rect(70.0, 100.0), 1), (rect(40.0, 40.0), 1)],
            square_bed(100.0),
            quick(),
        ),
        &[0, 1],
    );
    let out = run(&inp);
    assert_eq!(out.placements.len(), 1);
    assert_eq!(out.placements[0].piece, 0);
    assert_eq!(out.unplaced, vec![(1, 0)]);
    assert!((out.utilization - 70.0).abs() < 1e-6, "{}", out.utilization);
}

#[test]
fn el_aprovechamiento_se_mide_sobre_la_hoja_entera() {
    let inp = with_groups(
        input(
            vec![(rect(50.0, 50.0), 2), (rect(50.0, 50.0), 2)],
            square_bed(100.0),
            quick(),
        ),
        &[0, 1],
    );
    let mut seen = Vec::new();
    let out = nest(&inp, &AtomicBool::new(false), &mut |o| {
        seen.push((o.revision, o.placements.len(), o.container_area))
    })
    .unwrap();
    assert_eq!(out.placements.len(), 4);
    assert!((out.utilization - 100.0).abs() < 1e-6);
    assert!((out.container_area - 10_000.0).abs() < 1e-6);
    // Lo que ve el avance son siempre hojas completas y la revisión nunca retrocede.
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|s| (s.2 - 10_000.0).abs() < 1e-6));
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
    assert_eq!(seen.last().unwrap().1, 4);
}

#[test]
fn en_varias_hojas_cada_hoja_se_acomoda_por_grupos() {
    // Seis cuadrados de 50 mm (tres por grupo) en hojas de 100 x 100: 4 + 2.
    let pieces = vec![
        NestPiece {
            region: rect(50.0, 50.0),
            copies: 3,
            rotation: PieceRotation::Inherit,
            group: 0,
        },
        NestPiece {
            region: rect(50.0, 50.0),
            copies: 3,
            rotation: PieceRotation::Inherit,
            group: 1,
        },
    ];
    let inp = SheetsInput {
        pieces: pieces.clone(),
        sheets: Vec::new(),
        refill: Some(square_bed(100.0)),
        max_sheets: 5,
        options: quick(),
    };
    let out = nest_sheets(&inp, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(out.unplaced.is_empty(), "{:?}", out.unplaced);
    let counts: Vec<usize> = out.sheets.iter().map(|s| s.placements.len()).collect();
    assert_eq!(counts, vec![4, 2]);
    // En la primera hoja entran el grupo 0 completo y una del grupo 1; en la segunda, el resto.
    let in_group = |sheet: usize, g: u32| {
        out.sheets[sheet]
            .placements
            .iter()
            .filter(|p| pieces[p.piece].group == g)
            .count()
    };
    assert_eq!((in_group(0, 0), in_group(0, 1)), (3, 1));
    assert_eq!((in_group(1, 0), in_group(1, 1)), (0, 2));
    // Sin solapes dentro de cada hoja.
    let ni = NestInput {
        pieces,
        container: square_bed(100.0),
        options: quick(),
    };
    for s in &out.sheets {
        let paths: Vec<_> = s.placements.iter().map(|p| placed_paths(&ni, p)).collect();
        for i in 0..paths.len() {
            for j in i + 1..paths.len() {
                assert!(overlap_area(bbox_of(&paths[i]), bbox_of(&paths[j])) < 0.5);
                assert!(distance(&paths[i], &paths[j]) >= -0.01);
            }
        }
    }
}

#[test]
fn es_reproducible_con_la_misma_semilla() {
    let inp = with_groups(
        input(
            vec![
                (rect(22.0, 14.0), 6),
                (rect(17.0, 17.0), 6),
                (rect(30.0, 9.0), 3),
            ],
            square_bed(110.0),
            NestOptions {
                spacing: 1.5,
                max_evaluations: Some(12),
                ..quick()
            },
        ),
        &[2, 0, 1],
    );
    let (a, b) = (run(&inp), run(&inp));
    assert_eq!(a.placements, b.placements);
    assert_eq!(a.unplaced, b.unplaced);
}
