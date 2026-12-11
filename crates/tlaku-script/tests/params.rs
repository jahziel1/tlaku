//! `params` (S2): los siete tipos, su validación y el acotado de los valores en Rust.

mod common;

use common::*;
use serde_json::{Value, json};
use tlaku_script::{ErrorKind, Limits, ParamSpec, QuickJsEngine, ScriptEngine};

fn values(params: &str, given: Value) -> Value {
    probe_values(&params_script(params), given).unwrap()
}

fn error(params: &str, given: Value) -> tlaku_script::ScriptError {
    probe_values(&params_script(params), given).unwrap_err()
}

#[test]
fn number_is_clamped_to_its_range_and_defaults_when_missing() {
    let p = "n: { type: 'number', label: 'N', default: 5, min: 1, max: 10 }";
    assert_eq!(values(p, json!({})), json!({"n": 5}));
    assert_eq!(values(p, json!({"n": 7.5})), json!({"n": 7.5}));
    assert_eq!(values(p, json!({"n": -100})), json!({"n": 1}));
    assert_eq!(values(p, json!({"n": 1e9})), json!({"n": 10}));
    // Un tipo equivocado es un error que nombra el parámetro.
    let e = error(p, json!({"n": "diez"}));
    assert_eq!(e.kind, ErrorKind::BadParam { name: "n".into() });
    assert!(e.message.contains("`n`"), "{e}");
    // `null` se toma como «sin valor».
    assert_eq!(values(p, json!({"n": null})), json!({"n": 5}));
}

#[test]
fn number_without_range_accepts_any_finite_value() {
    let p = "x: { type: 'number', default: 0 }";
    assert_eq!(values(p, json!({"x": -1234.5})), json!({"x": -1234.5}));
}

#[test]
fn integer_rounds_and_clamps() {
    let p = "n: { type: 'integer', label: 'N', default: 4, min: 1, max: 20 }";
    assert_eq!(values(p, json!({})), json!({"n": 4}));
    assert_eq!(values(p, json!({"n": 7.4})), json!({"n": 7}));
    assert_eq!(values(p, json!({"n": 7.6})), json!({"n": 8}));
    assert_eq!(values(p, json!({"n": 0})), json!({"n": 1}));
    assert_eq!(values(p, json!({"n": 99})), json!({"n": 20}));
    assert_eq!(
        error(p, json!({"n": true})).kind,
        ErrorKind::BadParam { name: "n".into() }
    );
}

#[test]
fn text_is_cut_to_max_length() {
    let p = "t: { type: 'text', label: 'T', default: 'hola', max_length: 5 }";
    assert_eq!(values(p, json!({})), json!({"t": "hola"}));
    assert_eq!(values(p, json!({"t": "abcdefghij"})), json!({"t": "abcde"}));
    // Cuenta caracteres, no bytes.
    assert_eq!(values(p, json!({"t": "ñandúñandú"})), json!({"t": "ñandú"}));
    assert_eq!(
        error(p, json!({"t": 3})).kind,
        ErrorKind::BadParam { name: "t".into() }
    );
    // El tope por omisión es 200.
    let long = "x".repeat(500);
    let got = values("t: { type: 'text', default: '' }", json!({"t": long}));
    assert_eq!(got["t"].as_str().unwrap().len(), 200);
}

#[test]
fn list_drops_empty_lines_and_respects_its_limits() {
    let p = "l: { type: 'list', label: 'L', default: ['a', 'b'], max_items: 3, max_length: 4 }";
    assert_eq!(values(p, json!({})), json!({"l": ["a", "b"]}));
    // Un arreglo con vacías, espacios y elementos largos.
    assert_eq!(
        values(
            p,
            json!({"l": ["uno", "", "  ", " dos ", "tres-tres-tres", "cuatro", "cinco"]})
        ),
        json!({"l": ["uno", "dos", "tres"]})
    );
    // Un texto con una línea por elemento (como llega de un cuadro de texto).
    assert_eq!(
        values(p, json!({"l": "ana\n\nluis\r\n   \nmar"})),
        json!({"l": ["ana", "luis", "mar"]})
    );
    assert_eq!(values(p, json!({"l": []})), json!({"l": []}));
    assert_eq!(
        error(p, json!({"l": [1, 2]})).kind,
        ErrorKind::BadParam { name: "l".into() }
    );
}

#[test]
fn bool_takes_only_booleans() {
    let p = "b: { type: 'bool', label: 'B', default: true }";
    assert_eq!(values(p, json!({})), json!({"b": true}));
    assert_eq!(values(p, json!({"b": false})), json!({"b": false}));
    assert_eq!(
        error(p, json!({"b": "si"})).kind,
        ErrorKind::BadParam { name: "b".into() }
    );
}

#[test]
fn choice_rejects_an_unknown_option() {
    let p = "c: { type: 'choice', label: 'C', default: 'b', options: [{ value: 'a', label: 'A' }, { value: 'b', label: 'B' }] }";
    assert_eq!(values(p, json!({})), json!({"c": "b"}));
    assert_eq!(values(p, json!({"c": "a"})), json!({"c": "a"}));
    let e = error(p, json!({"c": "z"}));
    assert_eq!(e.kind, ErrorKind::BadParam { name: "c".into() });
    assert!(e.message.contains('z') && e.message.contains("a, b"), "{e}");
}

#[test]
fn layer_trims_and_falls_back_to_the_default_when_empty() {
    let p = "l: { type: 'layer', label: 'L', default: 'Corte' }";
    assert_eq!(values(p, json!({})), json!({"l": "Corte"}));
    assert_eq!(
        values(p, json!({"l": "  Marcado  "})),
        json!({"l": "Marcado"})
    );
    assert_eq!(values(p, json!({"l": "   "})), json!({"l": "Corte"}));
    assert_eq!(
        error(p, json!({"l": 4})).kind,
        ErrorKind::BadParam { name: "l".into() }
    );
}

#[test]
fn undeclared_values_are_ignored_and_the_script_cannot_see_them() {
    let p = "n: { type: 'number', default: 1 }";
    assert_eq!(values(p, json!({"viejo": 3, "n": 2})), json!({"n": 2}));
}

#[test]
fn the_values_arrive_frozen() {
    let src = "tlaku.script({ api: 1, name: 'p', params: { n: { type: 'number', default: 1 } }, run(p) { 'use strict'; p.n = 5; } });";
    let e = run_values(src, &tlaku_doc::Document::default(), json!({})).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Runtime, "{e}");
}

#[test]
fn run_without_params_gets_an_empty_frozen_object() {
    let src = "tlaku.script({ api: 1, name: 'p', run(p) { if (Object.keys(p).length !== 0 || !Object.isFrozen(p)) throw new Error('no vacío'); } });";
    run_values(src, &tlaku_doc::Document::default(), json!({"a": 1})).unwrap();
}

// --- La declaración ----------------------------------------------------------------------

fn inspect(params: &str) -> Result<tlaku_script::ScriptMeta, tlaku_script::ScriptError> {
    let src = format!("tlaku.script({{ api: 1, name: 'p', params: {{ {params} }}, run() {{}} }});");
    QuickJsEngine.inspect(&src, &Limits::default())
}

#[test]
fn inspect_returns_the_form_in_declaration_order() {
    let meta = inspect(
        "z: { type: 'integer', label: 'Z', label_en: 'Zed', default: 2, min: 0, max: 9 },\n\
         a: { type: 'number', label: 'A', unit: 'mm', default: 1.5, step: 0.5 },\n\
         c: { type: 'choice', label: 'C', options: [{ value: 'x', label: 'X', label_en: 'Ex' }] }",
    )
    .unwrap();
    let keys: Vec<&str> = meta.params.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(keys, ["z", "a", "c"]);
    assert_eq!(meta.params[0].label_en.as_deref(), Some("Zed"));
    assert!(
        matches!(meta.params[1].spec, ParamSpec::Number { unit: Some(ref u), step: Some(s), .. } if u == "mm" && s == 0.5)
    );
    // Sin `default`, una opción toma la primera.
    assert!(matches!(&meta.params[2].spec, ParamSpec::Choice { default, .. } if default == "x"));
    // Y viaja como JSON con el tipo en `type`.
    let json = serde_json::to_value(&meta).unwrap();
    assert_eq!(json["params"][0]["type"], "integer");
    assert_eq!(json["params"][0]["key"], "z");
    assert_eq!(json["params"][2]["options"][0]["label_en"], "Ex");
}

#[test]
fn a_script_without_params_has_an_empty_form() {
    let meta = QuickJsEngine
        .inspect("tlaku.script({ name: 'a', run() {} });", &Limits::default())
        .unwrap();
    assert!(meta.params.is_empty());
    assert!(meta.name_en.is_none());
}

#[test]
fn more_than_24_parameters_are_rejected() {
    let ok: Vec<String> = (0..24)
        .map(|i| format!("p{i}: {{ type: 'bool', default: false }}"))
        .collect();
    assert_eq!(inspect(&ok.join(",")).unwrap().params.len(), 24);
    let too_many: Vec<String> = (0..25)
        .map(|i| format!("p{i}: {{ type: 'bool', default: false }}"))
        .collect();
    let e = inspect(&too_many.join(",")).unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadScript);
    assert!(e.message.contains("24"), "{e}");
}

#[test]
fn bad_declarations_are_script_errors_with_the_line_of_tlaku_script() {
    let cases = [
        ("n: { type: 'color', default: 1 }", "unknown type"),
        ("n: { label: 'sin tipo' }", "`type` is required"),
        (
            "n: { type: 'number', default: 5, min: 10, max: 1 }",
            "`min` is greater than `max`",
        ),
        (
            "n: { type: 'number', default: 50, min: 1, max: 10 }",
            "outside",
        ),
        (
            "n: { type: 'number', default: 1, maxx: 3 }",
            "unknown field `maxx`",
        ),
        ("n: { type: 'integer', default: 1.5 }", "whole number"),
        (
            "n: { type: 'text', default: 'abcdef', max_length: 3 }",
            "longer than `max_length`",
        ),
        (
            "n: { type: 'list', default: ['a','b','c'], max_items: 2 }",
            "more than `max_items`",
        ),
        ("n: { type: 'choice', options: [] }", "`options`"),
        (
            "n: { type: 'choice', default: 'q', options: [{ value: 'a' }] }",
            "one of the option values",
        ),
        ("n: { type: 'layer' }", "`default` is required"),
        ("n: { type: 'bool', default: 'si' }", "true or false"),
        ("n: 5", "must be an object"),
    ];
    for (params, expected) in cases {
        let src = format!(
            "\n\ntlaku.script({{ api: 1, name: 'p',\n params: {{ {params} }}, run() {{}} }});"
        );
        let e = QuickJsEngine.inspect(&src, &Limits::default()).unwrap_err();
        assert_eq!(e.kind, ErrorKind::BadScript, "{params}: {e}");
        assert!(e.message.contains(expected), "{params}: {e}");
        assert_eq!(e.line, Some(3), "{params}: {e:?}");
        assert!(e.column.is_some(), "{params}: {e:?}");
    }
}

#[test]
fn a_parameter_name_cannot_be_empty() {
    let e = inspect("'': { type: 'bool', default: true }").unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadScript);
}

#[test]
fn params_must_be_an_object() {
    let e = QuickJsEngine
        .inspect(
            "tlaku.script({ name: 'a', params: [1], run() {} });",
            &Limits::default(),
        )
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadScript);
}

#[test]
fn name_and_description_in_english_are_optional_texts() {
    let meta = QuickJsEngine
        .inspect(
            "tlaku.script({ name: 'Hola', name_en: 'Hello', description_en: 'Says hello.', run() {} });",
            &Limits::default(),
        )
        .unwrap();
    assert_eq!(meta.name_en.as_deref(), Some("Hello"));
    assert_eq!(meta.description_en.as_deref(), Some("Says hello."));
    let e = QuickJsEngine
        .inspect(
            "tlaku.script({ name: 'a', name_en: 4, run() {} });",
            &Limits::default(),
        )
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadScript);
}

#[test]
fn a_script_that_declares_params_twice_or_calls_script_twice_still_fails() {
    let e = QuickJsEngine
        .inspect(
            "tlaku.script({ name: 'a', params: { n: { type: 'bool', default: true } }, run() {} });\ntlaku.script({ name: 'b', run() {} });",
            &Limits::default(),
        )
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::ScriptTwice);
}
