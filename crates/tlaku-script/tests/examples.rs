//! Los tres ejemplos incluidos en la app (`apps/desktop/src/features/scripts/examples/`, sección 3.6 del
//! diseño) corren con sus valores por omisión y con los máximos, y su lote se aplica sin error.

mod common;

use common::*;
use serde_json::{Value, json};
use tlaku_doc::Document;
use tlaku_script::{Limits, ParamSpec, QuickJsEngine, ScriptEngine};

const GRID: &str = include_str!(
    "../../../apps/desktop/src/features/scripts/examples/rejilla-numerada.tlakuscript"
);
const CIRCLE: &str = include_str!(
    "../../../apps/desktop/src/features/scripts/examples/texto-en-circulo.tlakuscript"
);
const PLATES: &str = include_str!(
    "../../../apps/desktop/src/features/scripts/examples/placas-con-nombres.tlakuscript"
);

fn go(src: &str, values: Value) -> tlaku_script::ScriptRun {
    run_values(src, &Document::default(), values).unwrap_or_else(|e| panic!("{e:?}"))
}

#[test]
fn every_example_declares_a_form_with_labels_in_both_languages() {
    for (src, count) in [(GRID, 9), (CIRCLE, 6), (PLATES, 7)] {
        let meta = QuickJsEngine.inspect(src, &Limits::default()).unwrap();
        assert_eq!(meta.params.len(), count, "{}", meta.name);
        assert!(
            meta.name_en.is_some() && meta.description_en.is_some(),
            "{}",
            meta.name
        );
        for p in &meta.params {
            let en = p
                .label_en
                .as_deref()
                .unwrap_or_else(|| panic!("{}: `{}` sin label_en", meta.name, p.key));
            assert_ne!(
                en, p.label,
                "{}: `{}` con la misma etiqueta en los dos idiomas",
                meta.name, p.key
            );
        }
    }
}

#[test]
fn numbered_grid_with_defaults_is_24_operations() {
    let r = go(GRID, json!({}));
    assert_eq!(r.meta.name, "Rejilla numerada");
    // 4 x 3 celdas, un cuadrado y un número en cada una.
    assert_eq!(r.summary.ops, 24);
    assert_eq!(r.summary.created, 24);
    assert_eq!(r.document.objects.len(), 24);
    // Se numera de arriba hacia abajo: el texto "1" está en la fila de más arriba.
    let one = r
        .document
        .objects
        .iter()
        .find(|o| matches!(&o.kind, tlaku_doc::ObjectKind::Text(t) if t.text == "1"))
        .unwrap();
    let nine = r
        .document
        .objects
        .iter()
        .find(|o| matches!(&o.kind, tlaku_doc::ObjectKind::Text(t) if t.text == "9"))
        .unwrap();
    assert!(
        one.transform[5] > nine.transform[5],
        "el 1 debe estar arriba del 9"
    );
}

#[test]
fn numbered_grid_at_its_maximum_stays_inside_the_operation_cap() {
    let r = go(
        GRID,
        json!({"cols": 20, "rows": 20, "size": 200, "gap": 50, "start": 9999}),
    );
    assert_eq!(r.summary.ops, 800);
    assert_eq!(r.document.objects.len(), 800);
    // Pasarse del máximo se acota, no falla.
    let r = go(GRID, json!({"cols": 500, "rows": 500}));
    assert_eq!(r.summary.ops, 800);
}

#[test]
fn numbered_grid_follows_its_form_values() {
    let r = go(
        GRID,
        json!({"cols": 2, "rows": 2, "x": 100, "y": 50, "cut": "Marco", "engrave": "Números"}),
    );
    assert_eq!(r.summary.ops, 8);
    let names: Vec<_> = r.document.layers.iter().map(|l| l.name.as_str()).collect();
    assert!(
        names.contains(&"Marco") && names.contains(&"Números"),
        "{names:?}"
    );
    let b = r.document.bounds().unwrap();
    assert!(b.min.x >= 100.0 - 1e-6 && b.min.y >= 50.0 - 1e-6, "{b:?}");
}

#[test]
fn text_on_a_circle_with_defaults() {
    let r = go(CIRCLE, json!({}));
    // 17 caracteres con 2 espacios: 15 letras, cada una con su giro, y el aro.
    assert_eq!(r.summary.ops, 15 + 15 + 1);
    assert_eq!(r.summary.created, 16);
    let no_ring = go(CIRCLE, json!({"ring": false}));
    assert_eq!(no_ring.summary.ops, 30);
}

#[test]
fn text_on_a_circle_at_its_maximum() {
    let text = "ABCDEFGHIJ".repeat(10);
    let r = go(
        CIRCLE,
        json!({"text": text, "radius": 300, "size": 60, "arc": 360}),
    );
    assert_eq!(r.summary.ops, 100 + 100 + 1);
    // Un texto más largo que su tope se corta a 100 caracteres.
    let r = go(CIRCLE, json!({"text": "Z".repeat(500)}));
    assert_eq!(r.summary.ops, 201);
}

#[test]
fn text_on_a_circle_puts_the_first_letter_on_the_left_of_the_top() {
    let r = go(
        CIRCLE,
        json!({"text": "AB", "ring": false, "arc": 180, "radius": 40}),
    );
    assert_eq!(r.summary.ops, 4);
    let x_of = |s: &str| {
        r.document
            .objects
            .iter()
            .find(|o| matches!(&o.kind, tlaku_doc::ObjectKind::Text(t) if t.text == s))
            .unwrap()
            .transform[4]
    };
    assert!(x_of("A") < x_of("B"), "la A va a la izquierda de la B");
}

#[test]
fn name_plates_with_defaults() {
    let r = go(PLATES, json!({}));
    // Por nombre: placa, agujero y texto.
    assert_eq!(r.summary.ops, 9);
    assert_eq!(r.document.objects.len(), 9);
}

#[test]
fn name_plate_width_follows_the_text_it_measures() {
    // Una placa por nombre; la de «Maximiliano» es más ancha que la de «Al».
    let r = go(PLATES, json!({"names": ["Al", "Maximiliano"], "margin": 4}));
    let widths: Vec<f64> = r
        .document
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            tlaku_doc::ObjectKind::Vector { .. } => o.bounds().map(|b| b.max.x - b.min.x),
            _ => None,
        })
        .collect();
    assert!(widths.len() >= 4, "{widths:?}");
    let plates: Vec<f64> = widths.iter().copied().filter(|w| *w > 10.0).collect();
    assert_eq!(plates.len(), 2, "{widths:?}");
    assert!(plates[1] > plates[0] + 10.0, "{plates:?}");
}

#[test]
fn name_plates_at_their_maximum_and_with_blank_lines() {
    let names: Vec<String> = (0..60).map(|i| format!("Nombre {i}")).collect();
    let r = go(PLATES, json!({"names": names}));
    // 40 nombres como máximo, tres operaciones cada uno.
    assert_eq!(r.summary.ops, 120);
    let r = go(PLATES, json!({"names": "Ana\n\n  \nLuis\n"}));
    assert_eq!(r.summary.ops, 6);
    let r = go(PLATES, json!({"names": []}));
    assert_eq!(r.summary.ops, 0);
}

#[test]
fn examples_have_a_default_for_every_layer_parameter() {
    for src in [GRID, CIRCLE, PLATES] {
        let meta = QuickJsEngine.inspect(src, &Limits::default()).unwrap();
        for p in &meta.params {
            if let ParamSpec::Layer { default } = &p.spec {
                assert!(!default.is_empty(), "{}", p.key);
            }
        }
    }
}
