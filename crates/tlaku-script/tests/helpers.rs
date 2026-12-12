//! Ayudas puras de S2: `tlaku.geo`, `tlaku.measure.text`, `tlaku.rng` y `tlaku.doc.find/byLayer/selectionBounds`.

mod common;

use common::*;
use serde_json::{Value, json};
use tlaku_doc::Document;
use tlaku_mcp::design_ops::object_info;
use tlaku_script::{ErrorKind, Limits, run_script};

/// Evalúa `expr` dentro de `run` y devuelve su valor como JSON.
fn js(expr: &str) -> Value {
    js_on(expr, &Document::default(), &[])
}

fn js_on(expr: &str, doc: &Document, selection: &[String]) -> Value {
    let src = script(&format!(
        "throw new Error('OUT ' + JSON.stringify({expr}));"
    ));
    let e = run_script(
        &tlaku_script::QuickJsEngine,
        &src,
        doc,
        selection,
        &Limits::default(),
    )
    .unwrap_err();
    let json = e
        .message
        .strip_prefix("OUT ")
        .unwrap_or_else(|| panic!("{expr}: {e}"));
    serde_json::from_str(json).unwrap_or(Value::Null)
}

fn close(a: &Value, b: &[f64]) {
    let got: Vec<f64> = a
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(got.len(), b.len(), "{a}");
    for (x, y) in got.iter().zip(b) {
        assert!((x - y).abs() < 1e-9, "{got:?} != {b:?}");
    }
}

#[test]
fn geo_polar_goes_counter_clockwise_from_plus_x() {
    close(&js("tlaku.geo.polar(0, 0, 10, 0)"), &[10.0, 0.0]);
    close(&js("tlaku.geo.polar(0, 0, 10, 90)"), &[0.0, 10.0]);
    close(&js("tlaku.geo.polar(5, 5, 2, 180)"), &[3.0, 5.0]);
}

#[test]
fn geo_grid_grows_up_and_counts_by_rows() {
    let cells = js("tlaku.geo.grid(3, 2, 10, 20)");
    let cells = cells.as_array().unwrap();
    assert_eq!(cells.len(), 6);
    assert_eq!(
        cells[0],
        json!({"i": 0, "col": 0, "row": 0, "x": 0, "y": 0})
    );
    assert_eq!(
        cells[4],
        json!({"i": 4, "col": 1, "row": 1, "x": 10, "y": 20})
    );
    assert_eq!(js("tlaku.geo.grid(0, 5, 1, 1)"), json!([]));
    // Más de 20 000 celdas o medidas que no son enteros: error del script.
    let e = run("tlaku.geo.grid(200, 200, 1, 1);").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Runtime);
    assert!(run("tlaku.geo.grid(1.5, 2, 1, 1);").is_err());
}

#[test]
fn geo_rotate_lerp_range_round() {
    close(&js("tlaku.geo.rotate([10, 0], 90)"), &[0.0, 10.0]);
    close(&js("tlaku.geo.rotate([12, 5], 180, [10, 5])"), &[8.0, 5.0]);
    assert_eq!(js("tlaku.geo.lerp(10, 20, 0.25)"), json!(12.5));
    close(&js("tlaku.geo.lerp([0, 0], [10, 20], 0.5)"), &[5.0, 10.0]);
    assert_eq!(js("tlaku.geo.range(4)"), json!([0, 1, 2, 3]));
    assert_eq!(js("tlaku.geo.range(2, 5)"), json!([2, 3, 4]));
    assert_eq!(js("tlaku.geo.range(10, 0, -4)"), json!([10, 6, 2]));
    assert_eq!(js("tlaku.geo.range(3, 3)"), json!([]));
    assert!(run("tlaku.geo.range(0, 10, 0);").is_err());
    assert!(run("tlaku.geo.range(1e9);").is_err());
    assert_eq!(js("tlaku.geo.round(2.71828, 2)"), json!(2.72));
    assert_eq!(js("tlaku.geo.round(2.5)"), json!(3));
}

#[test]
fn geo_bbox_helpers() {
    assert_eq!(
        js("tlaku.geo.bboxUnion([0, 0, 5, 5], [3, -2, 10, 4])"),
        json!([0, -2, 10, 5])
    );
    assert_eq!(
        js("tlaku.geo.bboxUnion([[0, 0, 1, 1], null, [2, 2, 3, 3]])"),
        json!([0, 0, 3, 3])
    );
    assert_eq!(js("tlaku.geo.bboxUnion()"), Value::Null);
    assert_eq!(js("tlaku.geo.bboxUnion(null)"), Value::Null);
    assert_eq!(js("tlaku.geo.bboxCenter([0, 0, 10, 4])"), json!([5, 2]));
    assert!(run("tlaku.geo.bboxCenter([1, 2, 3]);").is_err());
    // Cuentas con valores que no son números: error claro, no NaN que se cuele a una operación.
    assert!(run("tlaku.geo.polar(0, 0, NaN, 0);").is_err());
    assert!(run("tlaku.geo.polar('a', 0, 1, 0);").is_err());
}

#[test]
fn geo_is_frozen_and_does_not_leak_math_random() {
    assert_eq!(js("Object.isFrozen(tlaku.geo)"), json!(true));
    assert_eq!(js("typeof Math.random"), json!("undefined"));
    assert_eq!(js("typeof Date"), json!("undefined"));
}

// --- rng ----------------------------------------------------------------------------------

#[test]
fn rng_is_deterministic_and_has_known_values() {
    let a = js("(() => { const r = tlaku.rng(42); return [r(), r(), r()]; })()");
    let b = js("(() => { const r = tlaku.rng(42); return [r(), r(), r()]; })()");
    assert_eq!(a, b);
    // Valores fijos (mulberry32, semilla 42): si cambian, las vistas previas guardadas dejan de repetirse.
    close(
        &a,
        &[0.6011037519201636, 0.44829055899754167, 0.8524657934904099],
    );
    let other = js("(() => { const r = tlaku.rng(43); return [r(), r(), r()]; })()");
    assert_ne!(a, other);
}

#[test]
fn rng_helpers_stay_in_range_and_repeat() {
    let v = js(
        "(() => { const r = tlaku.rng(7); const out = []; for (let i = 0; i < 200; i++) out.push(r.int(3, 6), r.range(-1, 1)); return out; })()",
    );
    for pair in v.as_array().unwrap().chunks(2) {
        let n = pair[0].as_i64().unwrap();
        assert!((3..=6).contains(&n), "{n}");
        let f = pair[1].as_f64().unwrap();
        assert!((-1.0..1.0).contains(&f), "{f}");
    }
    let a = js(
        "(() => { const r = tlaku.rng(1); return [r.pick(['a','b','c']), r.shuffle([1,2,3,4,5])]; })()",
    );
    let b = js(
        "(() => { const r = tlaku.rng(1); return [r.pick(['a','b','c']), r.shuffle([1,2,3,4,5])]; })()",
    );
    assert_eq!(a, b);
    let mut sorted: Vec<i64> = a[1]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect();
    sorted.sort();
    assert_eq!(sorted, [1, 2, 3, 4, 5]);
    assert!(run("tlaku.rng('semilla');").is_err());
    assert!(run("tlaku.rng(1).int(5, 1);").is_err());
}

#[test]
fn the_same_script_gives_the_same_document_twice() {
    let src = script(
        "const r = tlaku.rng(99); for (let i = 0; i < 20; i++) tlaku.ops.addShape({ shape: 'circle', at: [r.range(0, 100), r.range(0, 100)], d_mm: r.range(1, 5) });",
    );
    let a = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap();
    let b = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap();
    assert_eq!(json_of(&a.document), json_of(&b.document));
}

// --- measure.text -------------------------------------------------------------------------

/// Ancho y alto de la caja del texto que crea `add_text` con esos mismos valores.
fn real_size(opts: &str) -> (f64, f64) {
    let src = script(&format!(
        "tlaku.ops.addText({{ id: 't', at: [3, 4], {opts} }});"
    ));
    let r = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap();
    let b = object_info(&r.document, r.document.object("t").unwrap())
        .bbox_mm
        .unwrap();
    (b[2] - b[0], b[3] - b[1])
}

#[test]
fn measure_text_matches_the_width_add_text_really_gets() {
    let cases = [
        ("Hola", "size_mm: 7", "size_mm: 7"),
        ("Marta Pérez", "size_mm: 12.5", "size_mm: 12.5"),
        ("WMi", "size_mm: 9, bold: true", "size_mm: 9, bold: true"),
        (
            "espaciado",
            "size_mm: 6, letter_spacing_mm: 1.5",
            "size_mm: 6, letter_spacing_mm: 1.5",
        ),
        (
            "Hershey",
            "size_mm: 8, font: 'Hershey Roman Simplex'",
            "size_mm: 8, font: 'Hershey Roman Simplex'",
        ),
        (
            "cursiva",
            "size_mm: 10, italic: true",
            "size_mm: 10, italic: true",
        ),
    ];
    for (text, measure_opts, add_opts) in cases {
        let got = js(&format!(
            "tlaku.measure.text('{text}', {{ {measure_opts} }})"
        ));
        let (w, h) = real_size(&format!("text: '{text}', {add_opts}"));
        let (gw, gh) = (got["w_mm"].as_f64().unwrap(), got["h_mm"].as_f64().unwrap());
        assert!((gw - w).abs() < 0.01, "{text}: ancho {gw} frente a {w}");
        assert!((gh - h).abs() < 0.01, "{text}: alto {gh} frente a {h}");
        assert!(gw > 0.0 && gh > 0.0);
    }
}

#[test]
fn measure_text_scales_with_size_and_is_read_only() {
    let a = js("tlaku.measure.text('Ana', { size_mm: 5 }).w_mm")
        .as_f64()
        .unwrap();
    let b = js("tlaku.measure.text('Ana', { size_mm: 10 }).w_mm")
        .as_f64()
        .unwrap();
    assert!((b / a - 2.0).abs() < 0.02, "{a} {b}");
    // No registra operaciones.
    let r = run("tlaku.measure.text('Ana', { size_mm: 5 });").unwrap();
    assert_eq!(r.summary.ops, 0);
}

#[test]
fn measure_text_rejects_bad_input_and_has_limits() {
    assert!(run("tlaku.measure.text('Ana');").is_err(), "falta size_mm");
    assert!(run("tlaku.measure.text('Ana', { size_mm: -1 });").is_err());
    assert!(run("tlaku.measure.text('   ', { size_mm: 5 });").is_err());
    assert!(run("tlaku.measure.text(5, { size_mm: 5 });").is_err());
    let long = run("tlaku.measure.text('a'.repeat(2001), { size_mm: 5 });").unwrap_err();
    assert!(long.message.contains("2000"), "{long}");
    run("tlaku.measure.text('a'.repeat(2000), { size_mm: 5 });").unwrap();
    // Hasta 500 llamadas: la 501 falla.
    run("for (let i = 0; i < 500; i++) tlaku.measure.text('a', { size_mm: 5 });").unwrap();
    let e =
        run("for (let i = 0; i < 501; i++) tlaku.measure.text('a', { size_mm: 5 });").unwrap_err();
    assert!(e.message.contains("500"), "{e}");
}

// --- tlaku.doc.find / byLayer / selectionBounds ---------------------------------------------

#[test]
fn doc_find_by_layer_and_selection_bounds() {
    let doc = base_doc();
    // `base` es un rectángulo de 10 x 5; `aro`, un círculo de 8 mm en [30, 10].
    let found = js_on("tlaku.doc.find('base')", &doc, &[]);
    assert_eq!(found["id"], "base");
    assert_eq!(js_on("tlaku.doc.find('nada')", &doc, &[]), Value::Null);

    let layer = doc.objects[0].layer;
    let name = object_info(&doc, &doc.objects[0]).layer;
    let _ = layer;
    let ids = js_on(
        &format!("tlaku.doc.byLayer({name:?}).map((o) => o.id)"),
        &doc,
        &[],
    );
    assert_eq!(ids, json!(["base", "aro"]));
    // Sin distinguir mayúsculas ni espacios de más.
    let ids = js_on(
        &format!(
            "tlaku.doc.byLayer({:?}).length",
            format!("  {}  ", name.to_uppercase())
        ),
        &doc,
        &[],
    );
    assert_eq!(ids, json!(2));
    assert_eq!(
        js_on("tlaku.doc.byLayer('no existe')", &doc, &[]),
        json!([])
    );

    assert_eq!(js_on("tlaku.doc.selectionBounds()", &doc, &[]), Value::Null);
    let one = js_on("tlaku.doc.selectionBounds()", &doc, &["base".into()]);
    close(&one, &[0.0, 0.0, 10.0, 5.0]);
    let both = js_on(
        "tlaku.doc.selectionBounds()",
        &doc,
        &["base".into(), "aro".into()],
    );
    let all = js_on("tlaku.doc.bounds_mm", &doc, &[]);
    assert_eq!(both, all);
    assert_eq!(
        js_on("tlaku.doc.selection", &doc, &["aro".into()]),
        json!(["aro"])
    );
}

#[test]
fn doc_stays_deeply_frozen_with_its_helpers() {
    let doc = base_doc();
    assert_eq!(
        js_on(
            "Object.isFrozen(tlaku.doc) && Object.isFrozen(tlaku.doc.find('base')) && Object.isFrozen(tlaku.doc.find)",
            &doc,
            &[]
        ),
        json!(true)
    );
    let e = run_on(
        &script("'use strict'; tlaku.doc.find = () => 1;"),
        &doc,
        &[],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Runtime);
}

// --- dirección del texto y kerning manual ---------------------------------------------------

/// Texto del objeto `t` del documento que deja un script.
fn text_obj(r: &tlaku_script::ScriptRun) -> &tlaku_doc::TextObject {
    match &r.document.object("t").unwrap().kind {
        tlaku_doc::ObjectKind::Text(t) => t,
        _ => panic!("debía ser un texto"),
    }
}

#[test]
fn add_text_takes_direction_and_kerning_like_the_mcp() {
    let r = run(
        "tlaku.ops.addText({ id: 't', text: 'AVA', size_mm: 10, direction: 'rtl', \
         kerning: { pairs: [{ pair: 'AV', value: -120 }], gaps: [{ index: 2, value: 40 }] } });",
    )
    .unwrap();
    let t = text_obj(&r);
    assert_eq!(t.direction, Some(tlaku_doc::TextDirection::Rtl));
    let k = t.kerning.as_ref().unwrap();
    assert_eq!((k.pairs[0].pair.as_str(), k.pairs[0].value), ("AV", -120.0));
    assert_eq!((k.gaps[0].index, k.gaps[0].value), (2, 40.0));
    assert!(!t.outline.is_empty(), "se convirtió a contorno");
    // Lo que listan las descripciones de objetos (y el MCP) también lo trae.
    let info =
        serde_json::to_value(object_info(&r.document, r.document.object("t").unwrap())).unwrap();
    assert_eq!(info["direction"], "rtl");
    assert_eq!(info["kerning"]["pairs"][0]["pair"], "AV");
    // El kerning cambia el ancho del texto.
    let plain = run("tlaku.ops.addText({ id: 't', text: 'AVA', size_mm: 10 });").unwrap();
    assert_ne!(text_obj(&plain).outline, t.outline);
}

#[test]
fn measure_text_follows_the_same_kerning_as_add_text() {
    let k = "kerning: { pairs: [{ pair: 'AV', value: 300 }] }";
    let got = js(&format!(
        "tlaku.measure.text('AVA', {{ size_mm: 10, direction: 'ltr', {k} }})"
    ));
    let (w, h) = real_size(&format!("text: 'AVA', size_mm: 10, direction: 'ltr', {k}"));
    let (gw, gh) = (got["w_mm"].as_f64().unwrap(), got["h_mm"].as_f64().unwrap());
    assert!(
        (gw - w).abs() < 0.01 && (gh - h).abs() < 0.01,
        "{gw}x{gh} frente a {w}x{h}"
    );
    let plain = js("tlaku.measure.text('AVA', { size_mm: 10 }).w_mm")
        .as_f64()
        .unwrap();
    assert!(
        gw > plain + 2.0,
        "300 milésimas de em ensanchan el texto ({plain} -> {gw})"
    );
}

#[test]
fn add_text_rejects_bad_direction_and_kerning_with_a_clear_message() {
    let cases = [
        ("direction: 'up'", "rtl"),
        (
            "kerning: { pairs: [{ pair: 'A', value: 5 }] }",
            "two characters",
        ),
        ("kerning: { pairs: [{ pair: 'AV', value: 4000 }] }", "-1000"),
        (
            "kerning: { gaps: [{ index: 0, value: 5 }] }",
            "outside the text",
        ),
        (
            "kerning: { gaps: [{ index: 9, value: 5 }] }",
            "outside the text",
        ),
        (
            "kerning: { pairs: [{ pair: 'AV', value: 5, extra: 1 }] }",
            "unknown field",
        ),
    ];
    for (opts, needle) in cases {
        let e = run(&format!(
            "tlaku.ops.addText({{ id: 't', text: 'AVA', size_mm: 10, {opts} }});"
        ))
        .expect_err(opts);
        assert!(e.message.contains(needle), "{opts}: {e}");
    }
    let e = run("tlaku.measure.text('AVA', { size_mm: 10, direction: 'up' });").unwrap_err();
    assert!(e.message.contains("direction"), "{e}");
}
