//! Errores de un script: qué pasó (`kind`) y dónde (línea y columna del código del usuario).
//!
//! Los mensajes de aquí están en inglés y son técnicos (los del motor de JavaScript y los del
//! lenguaje de operaciones ya lo son). La app traduce los `kind` fijos al idioma de la interfaz
//! (`apps/desktop/src-tauri/src/script/`) y muestra el `message` tal cual en los demás.

use serde::{Deserialize, Deserializer, Serialize};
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

/// Se leen a mano (del proceso hijo, `worker.rs`): `TooBig::what` es un `&'static str`, que `derive` no
/// deja leer, y `kind` va aplanado en `ScriptError`.
impl<'de> Deserialize<'de> for ErrorKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let v = serde_json::Value::deserialize(d)?;
        Self::from_json(&v).ok_or_else(|| D::Error::custom("unknown or malformed error kind"))
    }
}

impl ErrorKind {
    fn from_json(v: &serde_json::Value) -> Option<Self> {
        let num = |k: &str| v.get(k).and_then(serde_json::Value::as_u64);
        let size = |k: &str| num(k).and_then(|n| usize::try_from(n).ok());
        Some(match v.get("kind")?.as_str()? {
            "syntax" => Self::Syntax,
            "runtime" => Self::Runtime,
            "timeout" => Self::Timeout {
                limit_ms: num("limit_ms")?,
            },
            "memory" => Self::Memory {
                limit_mib: num("limit_mib")?,
            },
            "stack" => Self::Stack,
            "too_many_ops" => Self::TooManyOps { max: size("max")? },
            "too_big" => Self::TooBig {
                what: if v.get("what")?.as_str()? == "script" {
                    "script"
                } else {
                    "operations"
                },
                max_bytes: size("max_bytes")?,
            },
            "api_too_new" => Self::ApiTooNew {
                api: num("api")?,
                max: num("max")?,
            },
            "no_script" => Self::NoScript,
            "script_twice" => Self::ScriptTwice,
            "bad_script" => Self::BadScript,
            "bad_param" => Self::BadParam {
                name: v.get("name")?.as_str()?.to_string(),
            },
            "bad_op" => Self::BadOp,
            "batch" => Self::Batch,
            "batch_timeout" => Self::BatchTimeout {
                limit_ms: num("limit_ms")?,
            },
            "internal" => Self::Internal,
            _ => return None,
        })
    }
}

impl<'de> Deserialize<'de> for ScriptError {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let value = serde_json::Value::deserialize(d)?;
        let kind = ErrorKind::from_json(&value)
            .ok_or_else(|| D::Error::custom("unknown or malformed error kind"))?;
        let number = |key: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
        };
        Ok(Self {
            kind,
            message: value
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            line: number("line"),
            column: number("column"),
        })
    }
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
