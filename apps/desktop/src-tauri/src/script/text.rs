//! Los errores del script en el idioma de la interfaz.

use serde::Serialize;
use tlaku_i18n::tr;
use tlaku_script::{ErrorKind, ScriptError};

/// Lo que ve la interfaz de un fallo: el texto ya traducido y dónde pasó.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorView {
    pub message: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// Segundos con hasta un decimal, sin ceros de sobra (`2`, `0.5`).
fn secs(ms: u64) -> String {
    let s = ms as f64 / 1000.0;
    if (s - s.round()).abs() < 1e-9 {
        format!("{}", s.round() as u64)
    } else {
        format!("{s:.1}")
    }
}

pub fn view(e: &ScriptError) -> ErrorView {
    let message = match &e.kind {
        ErrorKind::Syntax | ErrorKind::Runtime => e.message.clone(),
        ErrorKind::Timeout { limit_ms } => tr!("desktop.script.timeout", secs = secs(*limit_ms)),
        ErrorKind::Memory { limit_mib } => tr!("desktop.script.memory", mib = limit_mib),
        ErrorKind::Stack => tr!("desktop.script.stack"),
        ErrorKind::TooManyOps { max } => tr!("desktop.script.too_many_ops", max = max),
        ErrorKind::TooBig { what, max_bytes } => {
            if *what == "script" {
                tr!("desktop.script.too_big_script", kib = max_bytes / 1024)
            } else {
                tr!(
                    "desktop.script.too_big_ops",
                    mib = max_bytes / (1024 * 1024)
                )
            }
        }
        ErrorKind::ApiTooNew { api, max } => {
            tr!("desktop.script.api_too_new", api = api, max = max)
        }
        ErrorKind::NoScript => tr!("desktop.script.no_script"),
        ErrorKind::ScriptTwice => tr!("desktop.script.script_twice"),
        ErrorKind::BadScript => tr!("desktop.script.bad_script", detail = &e.message),
        ErrorKind::BadParam { .. } => tr!("desktop.script.bad_param", detail = &e.message),
        ErrorKind::BadOp => tr!("desktop.script.bad_op", detail = &e.message),
        ErrorKind::Batch => tr!("desktop.script.batch", detail = &e.message),
        ErrorKind::BatchTimeout { limit_ms } => {
            tr!("desktop.script.batch_timeout", secs = secs(*limit_ms))
        }
        ErrorKind::Internal => tr!("desktop.script.internal", detail = &e.message),
    };
    ErrorView {
        message,
        line: e.line,
        column: e.column,
    }
}

pub fn busy() -> ErrorView {
    ErrorView {
        message: tr!("desktop.script.busy"),
        line: None,
        column: None,
    }
}
