//! Las herramientas MCP, agrupadas por tema. Cada archivo define un enrutador que
//! [`TlakuServer::new`](crate::TlakuServer::new) suma a los demás.
//!
//! | Archivo       | Herramientas                                                              |
//! |---------------|---------------------------------------------------------------------------|
//! | `document.rs` | `tlaku_open_document`, `tlaku_doc_info`, `tlaku_save_as`, `tlaku_export`, `tlaku_undo` |
//! | `objects.rs`  | `tlaku_list_objects`, `tlaku_get_object`                                   |
//! | `edit.rs`     | `tlaku_apply_ops`, `tlaku_set_layer`                                       |
//! | `parts.rs`    | `tlaku_list_part_generators`, `tlaku_generate_part`                        |
//! | `render.rs`   | `tlaku_render_view`                                                        |
//! | `fonts.rs`    | `tlaku_list_fonts`                                                         |
//!
//! Ninguna controla una máquina, ejecuta código ni lee o escribe fuera de las carpetas
//! permitidas; una prueba (`tests/contract.rs`) lo vigila.

mod document;
mod edit;
mod fonts;
mod objects;
mod parts;
mod render;

use crate::error::ToolResult;
use rmcp::ErrorData;
use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;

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
