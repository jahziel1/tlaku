#![allow(dead_code)]

use serde_json::Value;
use std::time::Duration;
use tlaku_doc::Document;
use tlaku_script::{
    ErrorKind, Limits, QuickJsEngine, ScriptError, ScriptRun, run_script, run_script_with,
};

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

/// Corre `src` con los valores del formulario `values` (un objeto JSON) sobre `doc`.
pub fn run_values(src: &str, doc: &Document, values: Value) -> Result<ScriptRun, ScriptError> {
    let map = values.as_object().cloned().unwrap_or_default();
    run_script_with(&QuickJsEngine, src, doc, &[], &map, &Limits::default())
}

/// Un script con `params` y un `run` que devuelve los valores por el mensaje del error
/// (`probe_values` los lee), para ver exactamente lo que recibe `run(p)`.
pub fn params_script(params: &str) -> String {
    format!(
        "tlaku.script({{ api: 1, name: 'p', params: {{ {params} }}, run(p) {{ throw new Error('VALUES ' + JSON.stringify(p)); }} }});"
    )
}

/// Lo que recibió `run(p)` con `values`, como JSON.
pub fn probe_values(src: &str, values: Value) -> Result<Value, ScriptError> {
    match run_values(src, &Document::default(), values) {
        Ok(_) => panic!("el script de prueba siempre lanza"),
        Err(e) => match e.message.strip_prefix("VALUES ") {
            Some(json) => Ok(serde_json::from_str(json).unwrap()),
            None => Err(e),
        },
    }
}
