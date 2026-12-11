//! Los comandos `script_inspect` y `script_run`.

use super::text::{ErrorView, busy, view};
use serde::Serialize;
use serde_json::{Map, Value};
use tlaku_doc::Document;
use tlaku_script::{Limits, QuickJsEngine, ScriptEngine, ScriptMeta, Summary, run_script_with};
use tokio::sync::Semaphore;

/// Un cálculo de script a la vez en toda la app (igual que `design_cut_preview`).
static BUSY: Semaphore = Semaphore::const_new(1);

/// Respuesta de `script_inspect`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum InspectReply {
    Ok { meta: ScriptMeta },
    Error { error: ErrorView },
}

/// Cuánto costó la corrida.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Stats {
    pub ms: u64,
    pub ops: usize,
}

/// Respuesta de `script_run`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RunReply {
    Ok {
        /// Nombre que declaró el script (para la etiqueta del historial «Script: {nombre}»).
        name: String,
        /// El diseño con el lote aplicado: la propuesta. El diseño abierto no se toca.
        document: Box<Document>,
        summary: Summary,
        notes: Vec<String>,
        stats: Stats,
    },
    Error {
        error: ErrorView,
    },
}

/// Lee lo que el archivo declara (nombre, descripción y `params`: el formulario) sin ejecutar `run`.
/// Tope de 0,5 s.
#[tauri::command(rename_all = "snake_case")]
pub async fn script_inspect(source: String) -> Result<InspectReply, String> {
    let Ok(permit) = BUSY.try_acquire() else {
        return Ok(InspectReply::Error { error: busy() });
    };
    let work = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        match QuickJsEngine.inspect(&source, &Limits::default()) {
            Ok(meta) => InspectReply::Ok { meta },
            Err(e) => InspectReply::Error { error: view(&e) },
        }
    });
    work.await.map_err(|e| e.to_string())
}

/// Corre el script sobre `document` (con `selection` como ids de la selección y `values` como los valores
/// del formulario de `params`, que Rust valida y acota) y devuelve la propuesta. Un error del script (sintaxis, tiempo, memoria, una operación inválida) vuelve como
/// `status: "error"` con su línea; el diseño no cambia en ningún caso.
#[tauri::command(rename_all = "snake_case")]
pub async fn script_run(
    source: String,
    document: Document,
    selection: Vec<String>,
    values: Option<Map<String, Value>>,
) -> Result<RunReply, String> {
    let Ok(permit) = BUSY.try_acquire() else {
        return Ok(RunReply::Error { error: busy() });
    };
    let work = tauri::async_runtime::spawn_blocking(move || {
        // El permiso vive mientras corre el hilo, aunque quien lo pidió ya se haya rendido.
        let _permit = permit;
        compute(&source, &document, &selection, &values.unwrap_or_default())
    });
    work.await.map_err(|e| e.to_string())
}

/// El cálculo, sin Tauri ni semáforo (lo usan las pruebas).
pub(super) fn compute(
    source: &str,
    document: &Document,
    selection: &[String],
    values: &Map<String, Value>,
) -> RunReply {
    match run_script_with(
        &QuickJsEngine,
        source,
        document,
        selection,
        values,
        &Limits::default(),
    ) {
        Ok(run) => RunReply::Ok {
            name: run.meta.name.clone(),
            stats: Stats {
                ms: u64::try_from(run.elapsed.as_millis()).unwrap_or(u64::MAX),
                ops: run.summary.ops,
            },
            document: Box::new(run.document),
            summary: run.summary,
            notes: run.notes,
        },
        Err(e) => RunReply::Error { error: view(&e) },
    }
}
