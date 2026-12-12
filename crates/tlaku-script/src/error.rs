//! Errores de un script: qué pasó (`kind`) y dónde (línea y columna del código del usuario).
//!
//! Los mensajes de aquí están en inglés y son técnicos (los del motor de JavaScript y los del
//! lenguaje de operaciones ya lo son). La app traduce los `kind` fijos al idioma de la interfaz
//! (`apps/desktop/src-tauri/src/script/`) y muestra el `message` tal cual en los demás.

use serde::Serialize;
use std::fmt;

/// La clase de fallo; lo que la interfaz necesita para decir algo útil.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ErrorKind {
    /// El código no se puede leer (sintaxis).
    Syntax,
    /// El script lanzó un error al ejecutarse.
    Runtime,
    /// Pasó el tiempo permitido; el script se detuvo.
    Timeout { limit_ms: u64 },
    /// Pasó el tope de memoria.
    Memory { limit_mib: u64 },
    /// Recursión sin fin.
    Stack,
    /// Más operaciones de las permitidas.
    TooManyOps { max: usize },
    /// Un texto (script, operaciones) pasa su tope.
    TooBig {
        what: &'static str,
        max_bytes: usize,
    },
    /// El script pide una versión del contrato más nueva que la de la app.
    ApiTooNew { api: u64, max: u64 },
    /// El archivo no llamó a `tlaku.script`.
    NoScript,
    /// El archivo llamó a `tlaku.script` más de una vez.
    ScriptTwice,
    /// `tlaku.script` recibió algo mal formado (nombre, `run`...).
    BadScript,
    /// Un valor de `params` no cuadra con lo que el script declaró (tipo equivocado, opción desconocida).
    BadParam { name: String },
    /// Una operación no es válida (campos, tipos). Se detecta al llamarla.
    BadOp,
    /// Una operación válida falló al aplicarse (un id que no existe, una unión de contornos abiertos).
    Batch,
    /// Aplicar el lote pasó el tiempo permitido.
    BatchTimeout { limit_ms: u64 },
    /// Fallo interno del motor (no es culpa del script).
    Internal,
}

/// Un fallo de un script, con su posición si se conoce.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScriptError {
    #[serde(flatten)]
    pub kind: ErrorKind,
    /// Mensaje técnico (en inglés), sin la línea.
    pub message: String,
    /// Línea del código del usuario (desde 1).
    pub line: Option<u32>,
    /// Columna (desde 1) cuando el motor la da.
    pub column: Option<u32>,
}

impl ScriptError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            line: None,
            column: None,
        }
    }

    pub fn at(mut self, line: Option<u32>, column: Option<u32>) -> Self {
        self.line = line;
        self.column = column;
        self
    }
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.line, self.column) {
            (Some(l), Some(c)) => write!(f, "line {l}, column {c}: {}", self.message),
            (Some(l), None) => write!(f, "line {l}: {}", self.message),
            _ => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ScriptError {}
