#![allow(dead_code)]

use std::time::Duration;
use tlaku_doc::Document;
use tlaku_script::{ErrorKind, Limits, QuickJsEngine, ScriptError, ScriptRun, run_script};

/// Límites cortos para que las pruebas de corte no tarden segundos.
pub fn quick() -> Limits {
    Limits {
        run_time: Duration::from_millis(300),
        inspect_time: Duration::from_millis(300),
        ..Limits::default()
    }
}

/// Cuerpo de un script mínimo: `body` va dentro de `run(p) { ... }`.
pub fn script(body: &str) -> String {
    format!(
        "tlaku.script({{ api: 1, name: 'prueba', description: 'una prueba', run(p) {{\n{body}\n}} }});"
    )
}

pub fn run_on(
    src: &str,
    doc: &Document,
    selection: &[String],
    limits: &Limits,
) -> Result<ScriptRun, ScriptError> {
    run_script(&QuickJsEngine, src, doc, selection, limits)
}

/// Corre `body` sobre un documento vacío con los límites por omisión.
pub fn run(body: &str) -> Result<ScriptRun, ScriptError> {
    run_on(&script(body), &Document::default(), &[], &Limits::default())
}

/// Un documento con un rectángulo `base` (10 x 5 mm) y un círculo `aro`.
pub fn base_doc() -> Document {
    run(
        "tlaku.ops.addShape({ id: 'base', shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 });\n\
         tlaku.ops.addShape({ id: 'aro', shape: 'circle', at: [30, 10], d_mm: 8 });",
    )
    .expect("el documento base se arma")
    .document
}

pub fn kind(e: &ScriptError) -> &ErrorKind {
    &e.kind
}

pub fn json_of(doc: &Document) -> String {
    serde_json::to_string(doc).unwrap()
}
