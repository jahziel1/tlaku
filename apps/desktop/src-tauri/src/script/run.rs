//! Los comandos `script_inspect` y `script_run`.

use super::text::{ErrorView, busy, view, worker_view};
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;
use tlaku_doc::Document;
use tlaku_script::worker::{Request, Response, WorkerError, run_in_child};
use tlaku_script::{Limits, ScriptError, ScriptMeta, ScriptRun, Summary};
use tokio::sync::Semaphore;

/// Primer argumento con el que el ejecutable de la app se vuelve el hijo de scripts (`main.rs`).
pub const WORKER_ARG: &str = "script-worker";

/// Un cálculo de script a la vez en toda la app (igual que `design_cut_preview`).
static BUSY: Semaphore = Semaphore::const_new(1);

/// Solo pruebas: toma el turno de «un script a la vez» para comprobar que lo demás recibe «en curso».
#[cfg(test)]
pub(crate) fn hold_for_tests() -> Option<tokio::sync::SemaphorePermit<'static>> {
    BUSY.try_acquire().ok()
}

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
/// Corre en un proceso hijo con tope de 0,5 s del motor y 1,5 s en total (después se mata).
#[tauri::command(rename_all = "snake_case")]
pub async fn script_inspect(source: String) -> Result<InspectReply, String> {
    let Ok(permit) = BUSY.try_acquire() else {
        return Ok(InspectReply::Error { error: busy() });
    };
    // El idioma del hilo que llama (la tablet trae el suyo) no pasa solo al hilo bloqueante.
    let locale = tlaku_i18n::locale();
    let work = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        tlaku_i18n::with_locale(locale, || match std::env::current_exe() {
            Ok(exe) => inspect_with(&exe, &[WORKER_ARG], source),
            Err(e) => InspectReply::Error {
                error: worker_view(&WorkerError::Spawn(e.to_string())),
            },
        })
    });
    work.await.map_err(|e| e.to_string())
}

/// Corre el script sobre `document` (con `selection` como ids de la selección y `values` como los valores
/// del formulario de `params`, que Rust valida y acota; `bed_mm` es el ancho y el alto de la cama del perfil de
/// máquina activo, que el script lee como `tlaku.doc.bed_mm`: solo esos dos números) y devuelve la propuesta. Un error del script (sintaxis, tiempo, memoria, una operación inválida) vuelve como
/// `status: "error"` con su línea; el diseño no cambia en ningún caso. El motor y el aplicar el lote corren
/// en un proceso hijo (el mismo ejecutable con `script-worker`) que se mata si pasa de 13 s: un cuelgue
/// nativo o una caída del motor no tumban la app.
#[tauri::command(rename_all = "snake_case")]
pub async fn script_run(
    source: String,
    document: Document,
    selection: Vec<String>,
    values: Option<Map<String, Value>>,
    bed_mm: Option<[f64; 2]>,
) -> Result<RunReply, String> {
    let Ok(permit) = BUSY.try_acquire() else {
        return Ok(RunReply::Error { error: busy() });
    };
    let locale = tlaku_i18n::locale();
    let values = values.unwrap_or_default();
    let work = tauri::async_runtime::spawn_blocking(move || {
        // El permiso vive mientras corre el hilo, aunque quien lo pidió ya se haya rendido.
        let _permit = permit;
        tlaku_i18n::with_locale(locale, || match std::env::current_exe() {
            Ok(exe) => compute_with(
                &exe,
                &[WORKER_ARG],
                source,
                document,
                selection,
                values,
                bed_mm,
            ),
            Err(e) => RunReply::Error {
                error: worker_view(&WorkerError::Spawn(e.to_string())),
            },
        })
    });
    work.await.map_err(|e| e.to_string())
}

/// `script_inspect` con el ejecutable del hijo y sus argumentos a la vista (lo usan las pruebas, donde
/// `current_exe` es el binario de pruebas). Si no se puede lanzar el hijo es un error claro: **nunca**
/// se corre el motor en el proceso de la app como plan B.
pub fn inspect_with(exe: &Path, prefix: &[&str], source: String) -> InspectReply {
    let request = Request::Inspect { source };
    let deadline = request.deadline(&Limits::default());
    match run_in_child(exe, prefix, &request, deadline) {
        Ok(Response::Inspect(Ok(meta))) => InspectReply::Ok { meta },
        Ok(Response::Inspect(Err(e))) => InspectReply::Error { error: view(&e) },
        Ok(_) => InspectReply::Error {
            error: worker_view(&mismatch()),
        },
        Err(e) => InspectReply::Error {
            error: worker_view(&e),
        },
    }
}

/// El cálculo de `script_run` con el ejecutable del hijo a la vista (sin Tauri ni semáforo).
pub fn compute_with(
    exe: &Path,
    prefix: &[&str],
    source: String,
    document: Document,
    selection: Vec<String>,
    values: Map<String, Value>,
    bed_mm: Option<[f64; 2]>,
) -> RunReply {
    let request = Request::Run {
        source,
        document: Box::new(document),
        selection,
        values,
        bed_mm,
    };
    let deadline = request.deadline(&Limits::default());
    match run_in_child(exe, prefix, &request, deadline) {
        Ok(Response::Run(result)) => reply(result),
        Ok(_) => RunReply::Error {
            error: worker_view(&mismatch()),
        },
        Err(e) => RunReply::Error {
            error: worker_view(&e),
        },
    }
}

fn mismatch() -> WorkerError {
    WorkerError::BadResponse("the reply does not match the request".into())
}

/// De lo que dio el motor a lo que ve la interfaz.
pub(super) fn reply(result: Result<ScriptRun, ScriptError>) -> RunReply {
    match result {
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
