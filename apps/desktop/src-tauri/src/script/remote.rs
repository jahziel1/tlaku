//! Los comandos de scripts tal como los llama la **tablet** (`design_remote::dispatch`).
//!
//! Son los mismos `script_inspect` y `script_run` (mismo hijo con plazo, mismo semáforo de «un script a
//! la vez» con la ventana de la PC), con un tope de tamaño de la petición antes de lanzar nada. La tablet
//! nunca manda rutas: el diseño llega sin ellas (`docsync`) y el motor no lee el disco. El resultado
//! vuelve a la tablet como una propuesta; quien lo aplica es la tablet, con un solo paso de historial.

use super::run::{InspectReply, RunReply, script_inspect, script_run};
use super::text::ErrorView;
use serde_json::{Map, Value};
use tlaku_doc::Document;
use tlaku_i18n::tr;
use tlaku_script::Limits;

/// Valores del formulario aceptados en una petición (el motor admite `MAX_PARAMS` = 24).
const MAX_VALUES: usize = 64;

fn too_big() -> ErrorView {
    ErrorView {
        message: tr!(
            "desktop.script.remote_too_big",
            max = crate::edit::cut_preview::MAX_OBJECTS,
            kib = Limits::default().max_source_bytes / 1024
        ),
        line: None,
        column: None,
    }
}

/// ¿La petición cabe en lo que se corre desde la tablet? Pura: se prueba sin hijo.
pub fn within_limits(
    source: &str,
    document: Option<&Document>,
    selection: &[String],
    values: Option<&Map<String, Value>>,
) -> bool {
    if source.len() > Limits::default().max_source_bytes {
        return false;
    }
    if selection.len() > crate::edit::cut_preview::MAX_OBJECTS
        || values.is_some_and(|v| v.len() > MAX_VALUES)
    {
        return false;
    }
    document.is_none_or(|d| {
        d.objects.len() <= crate::edit::cut_preview::MAX_OBJECTS
            && crate::edit::cut_preview::weight(d) <= crate::edit::cut_preview::MAX_WEIGHT
    })
}

/// `script_inspect` pedido por la tablet.
pub async fn inspect(source: String) -> Result<InspectReply, String> {
    if !within_limits(&source, None, &[], None) {
        return Ok(InspectReply::Error { error: too_big() });
    }
    script_inspect(source).await
}

/// `script_run` pedido por la tablet.
pub async fn run(
    source: String,
    document: Document,
    selection: Vec<String>,
    values: Option<Map<String, Value>>,
    bed_mm: Option<[f64; 2]>,
) -> Result<RunReply, String> {
    if !within_limits(&source, Some(&document), &selection, values.as_ref()) {
        return Ok(RunReply::Error { error: too_big() });
    }
    script_run(source, document, selection, values, bed_mm).await
}
