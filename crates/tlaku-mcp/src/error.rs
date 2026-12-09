//! Error de una herramienta: un mensaje que el agente pueda leer y corregir.
//!
//! Los fallos de ejecución (archivo fuera de las carpetas permitidas, id inexistente, conflicto de
//! revisión...) no son errores del protocolo: se devuelven como resultado con `isError: true` y un
//! texto que dice qué falló y cómo corregirlo. Solo los argumentos mal formados (que no cumplen el
//! `inputSchema`) llegan como error JSON-RPC, y eso lo resuelve el SDK.

use rmcp::model::{CallToolResult, ContentBlock};

#[derive(Debug, Clone, PartialEq)]
pub struct ToolError {
    message: String,
}

impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// Resultado MCP con `isError: true`.
    pub fn into_result(self) -> CallToolResult {
        CallToolResult::error(vec![ContentBlock::text(self.message)])
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ToolError {}

/// Los errores de los motores (`tlaku-*`) llegan como `String` ya traducida.
impl From<String> for ToolError {
    fn from(message: String) -> Self {
        Self { message }
    }
}

impl From<&str> for ToolError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

pub type ToolResult<T> = Result<T, ToolError>;

/// `Err(ToolError)` con formato: `fail!("la capa {name} no existe")`.
#[macro_export]
macro_rules! fail {
    ($($arg:tt)*) => {
        return Err($crate::error::ToolError::new(format!($($arg)*)))
    };
}
