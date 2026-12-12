//! `<app> script-worker` de punta a punta (S3, etapa A): los comandos `script_inspect` y `script_run`
//! corren el motor en un proceso hijo que es el ejecutable de la app (el mismo que instala el
//! instalador) con el argumento `script-worker`. Aquí `current_exe` es el binario de pruebas, así que
//! se le pasa la ruta del ejecutable de la app a `compute_with` / `inspect_with`.

use serde_json::{Map, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tlaku_desktop_lib::script::run::{InspectReply, WORKER_ARG, compute_with, inspect_with};
use tlaku_doc::Document;

const APP: &str = env!("CARGO_BIN_EXE_tlaku-desktop");
const GRID: &str = include_str!("../../src/features/scripts/examples/rejilla-numerada.tlakuscript");
const RECT: &str = "tlaku.script({ name: 'Rectángulo', run() { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 }); } });";

fn run(source: &str, values: Map<String, serde_json::Value>) -> serde_json::Value {
    run_with_bed(source, values, None)
}

fn run_with_bed(
    source: &str,
    values: Map<String, serde_json::Value>,
    bed_mm: Option<[f64; 2]>,
) -> serde_json::Value {
    serde_json::to_value(compute_with(
        Path::new(APP),
        &[WORKER_ARG],
        source.into(),
        Document::default(),
        vec![],
        values,
        bed_mm,
    ))
    .unwrap()
}

#[test]
fn run_through_the_app_binary_gives_the_reply_the_interface_expects() {
    let r = run(RECT, Map::new());
    assert_eq!(r["status"], "ok", "{r}");
    assert_eq!(r["name"], "Rectángulo");
    assert_eq!(r["document"]["objects"].as_array().unwrap().len(), 1);
    assert_eq!(r["summary"]["created"], 1);
    assert_eq!(r["stats"]["ops"], 1);
    assert!(r["notes"].as_array().unwrap().is_empty());
}

#[test]
fn the_form_values_reach_the_child_and_are_bounded_there() {
    let values = json!({"cols": 2, "rows": 1, "size": 9999})
        .as_object()
        .cloned()
        .unwrap();
    let r = run(GRID, values);
    assert_eq!(r["status"], "ok", "{r}");
    assert_eq!(r["stats"]["ops"], 4);
    let bad = json!({"cols": "dos"}).as_object().cloned().unwrap();
    let r = run(GRID, bad);
    assert_eq!(r["status"], "error");
    assert!(
        r["error"]["message"].as_str().unwrap().contains("cols"),
        "{r}"
    );
}

#[test]
fn script_errors_keep_their_line_and_an_infinite_loop_is_cut() {
    let r = run("nope();", Map::new());
    assert_eq!(r["status"], "error");
    assert_eq!(r["error"]["line"], 1);
    let r = run(
        "tlaku.script({ name: 'x', run() { while (true) {} } });",
        Map::new(),
    );
    assert_eq!(r["status"], "error");
    assert!(r["error"]["message"].as_str().unwrap().contains('2'), "{r}");
}

#[test]
fn inspect_through_the_app_binary_gives_the_form_declaration() {
    let InspectReply::Ok { meta } = inspect_with(Path::new(APP), &[WORKER_ARG], GRID.into()) else {
        panic!("debía leer la declaración");
    };
    let v = serde_json::to_value(&meta).unwrap();
    assert_eq!(v["name_en"], "Numbered grid");
    assert_eq!(v["params"].as_array().unwrap().len(), 9);
    assert_eq!(v["params"][0]["default"], 4);
}

#[test]
fn a_child_that_cannot_start_is_a_clear_error_not_an_in_process_run() {
    let r = serde_json::to_value(compute_with(
        Path::new("/no/such/tlaku"),
        &[WORKER_ARG],
        RECT.into(),
        Document::default(),
        vec![],
        Map::new(),
        None,
    ))
    .unwrap();
    assert_eq!(r["status"], "error");
    // Si hubiera corrido en proceso habría dado «ok».
    assert!(r["error"]["message"].as_str().unwrap().len() > 10);
}

#[test]
fn the_worker_mode_writes_only_one_json_reply_to_stdout() {
    // Una petición ilegible: el hijo responde «rechazada» (código 2) y solo eso va a stdout.
    let mut child = Command::new(APP)
        .arg(WORKER_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"not json").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["rejected"].is_string(), "{v}");
}

#[test]
fn the_bed_size_reaches_the_script_through_the_child_and_nothing_else_of_the_machine() {
    // La cama viaja en su propio campo de la petición (`bed_mm`), no dentro de `values`.
    let src = "tlaku.script({ name: 'Cama', run() { const b = tlaku.doc.bed_mm; \
               tlaku.ops.addShape({ id: 'c', shape: 'rect', at: [0, 0], w_mm: b === null ? 1 : b[0], h_mm: b === null ? 1 : b[1] }); } });";
    let r = run_with_bed(src, Map::new(), Some([300.0, 200.0]));
    assert_eq!(r["status"], "ok", "{r}");
    let paths = serde_json::to_string(&r["document"]["objects"][0]["kind"]["paths"]).unwrap();
    assert!(paths.contains("[300.0,200.0]"), "{paths}");
    // Sin perfil de máquina el script ve `null` (el rectángulo de 1 x 1 de la rama `null`).
    let r = run_with_bed(src, Map::new(), None);
    assert_eq!(r["status"], "ok", "{r}");
    let paths = serde_json::to_string(&r["document"]["objects"][0]["kind"]["paths"]).unwrap();
    assert!(
        paths.contains("[1.0,1.0]") || paths.contains("[1.0,0.0]"),
        "{paths}"
    );
}
