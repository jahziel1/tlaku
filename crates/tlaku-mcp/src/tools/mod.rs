//! Las herramientas MCP, agrupadas por tema. Cada archivo define un enrutador que
//! [`TlakuServer::new`](crate::TlakuServer::new) suma a los demás.
//!
//! | Archivo       | Herramientas                                                              |
//! |---------------|---------------------------------------------------------------------------|
//! | `document.rs` | `tlaku_open_document`, `tlaku_doc_info`, `tlaku_save_as`, `tlaku_export`, `tlaku_undo` |
//! | `objects.rs`  | `tlaku_list_objects`, `tlaku_get_object`                                   |
//! | `edit.rs`     | `tlaku_apply_ops`, `tlaku_set_layer`                                       |
//! | `arrange.rs`  | `tlaku_arrange` (acomodo con `tlaku-nest`)                                 |
//! | `parts.rs`    | `tlaku_list_part_generators`, `tlaku_generate_part`                        |
//! | `render.rs`   | `tlaku_render_view`                                                        |
//! | `fonts.rs`    | `tlaku_list_fonts`                                                         |
//! | `image.rs`    | `tlaku_trace_image`, `tlaku_import_image`                                  |
//! | `import.rs`   | `tlaku_import_design` (SVG, DXF... a un documento abierto)                 |
//! | `quality.rs`  | `tlaku_check_design`, `tlaku_measure`                                      |
//! | `inspect.rs`  | `tlaku_inspect_image`                                                      |
//! | `compare.rs`  | `tlaku_compare_with_reference`                                             |
//! | `segment.rs`  | `tlaku_segment_image` (regiones de color y máscaras para arte en capas)    |
//! | `live.rs`     | `tlaku_app_status`, `tlaku_open_in_app`, `tlaku_propose_in_app`, `tlaku_decide_proposal` (solo MCP Apps) |
//!
//! Ninguna controla una máquina, ejecuta código ni lee o escribe fuera de las carpetas
//! permitidas; una prueba (`tests/contract.rs`) lo vigila.

mod arrange;
mod compare;
mod document;
mod edit;
mod fonts;
mod image;
mod import;
mod inspect;
pub(crate) mod live;
mod objects;
mod parts;
mod quality;
mod render;
mod segment;

use crate::error::ToolResult;
use rmcp::ErrorData;
use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// PNG que se conservan en la carpeta temporal.
const KEEP_RENDERS: usize = 30;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Número que distingue un PNG temporal de otro.
pub(crate) fn next_counter() -> u64 {
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// `file:///ruta` con los caracteres especiales codificados.
pub(crate) fn file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Deja como mucho `KEEP_RENDERS` archivos en la carpeta (borra los más viejos).
pub(crate) fn prune(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().is_some_and(|x| x == "png"))
                .then(|| e.metadata().ok()?.modified().ok().map(|m| (m, p)))
                .flatten()
        })
        .collect();
    if files.len() <= KEEP_RENDERS {
        return;
    }
    files.sort();
    for (_, p) in &files[..files.len() - KEEP_RENDERS] {
        let _ = std::fs::remove_file(p);
    }
}

/// Resultado correcto: el resumen en texto y la misma información en `structuredContent`.
pub(crate) fn reply<T: Serialize>(
    summary: impl Into<String>,
    value: &T,
) -> ToolResult<CallToolResult> {
    let json = serde_json::to_value(value)
        .map_err(|e| crate::error::ToolError::new(format!("Cannot serialize the result: {e}")))?;
    let mut result = CallToolResult::structured(json);
    result.content = vec![ContentBlock::text(summary.into())];
    Ok(result)
}

/// Un fallo de ejecución sale como resultado con `isError: true` y un texto que dice cómo
/// corregirlo; no como error del protocolo.
pub(crate) fn finish(r: ToolResult<CallToolResult>) -> Result<CallToolResult, ErrorData> {
    Ok(r.unwrap_or_else(crate::error::ToolError::into_result))
}

/// Valor de `detail` de las herramientas que lo ofrecen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    /// Short answer (default).
    #[default]
    Concise,
    /// Include the full data (geometry, parameter specs...).
    Full,
}

/// Índices (en `doc.objects`) de los objetos que nombran las referencias: un id de objeto o un id
/// de grupo.
pub(crate) fn select(
    doc: &tlaku_doc::Document,
    refs: &[String],
) -> crate::error::ToolResult<Vec<usize>> {
    if refs.is_empty() {
        crate::fail!("The list of ids is empty.");
    }
    let mut out: Vec<usize> = Vec::new();
    for r in refs {
        let mut found = false;
        for (i, o) in doc.objects.iter().enumerate() {
            if o.id == *r || o.group.as_deref() == Some(r.as_str()) {
                found = true;
                if !out.contains(&i) {
                    out.push(i);
                }
            }
        }
        if !found {
            crate::fail!("{}", unknown_object_msg(r));
        }
    }
    Ok(out)
}

/// Mensaje de «id desconocido». Si el id trae comillas (el agente metió JSON dentro del texto),
/// lo dice: es el error más difícil de ver a simple vista.
pub(crate) fn unknown_object_msg(r: &str) -> String {
    let quoted = r.contains('"') || r.contains('\'');
    format!(
        "No object or group with id '{r}'. Use tlaku_list_objects to see the ids.{}",
        if quoted {
            " The id has quotes in it: pass the plain id text (box_1-front, not \"box_1-front\")."
        } else {
            ""
        }
    )
}

#[cfg(test)]
mod tests {
    use super::unknown_object_msg;

    #[test]
    fn id_desconocido_avisa_de_las_comillas() {
        assert!(!unknown_object_msg("caja").contains("quotes"));
        assert!(unknown_object_msg("\"caja\"").contains("quotes"));
    }
}
