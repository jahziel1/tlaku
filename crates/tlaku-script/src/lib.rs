//! Scripts de Tlaku: JavaScript que solo **propone** operaciones de diseño.
//!
//! Un script corre dentro de un motor embebido y aislado (QuickJS), **no hace nada por sí mismo** y
//! termina entregando un lote de las mismas operaciones de `tlaku_apply_ops` (el enum `Op` de
//! `tlaku-mcp`, una sola lista). La app aplica ese lote sobre una copia del documento y lo muestra con
//! el diálogo Antes/Propuesta. Diseño y decisiones: `docs/diseno-scripts.md`.
//!
//! **Un script nunca toca la máquina**: este crate no depende de ningún crate de máquina ni de red,
//! `Op` no tiene variantes de máquina y el motor no tiene `fetch`, archivos ni temporizadores. Pruebas:
//! `tests/safety.rs`.
//!
//! Mapa:
//! - `engine.rs`: el trait [`ScriptEngine`] y lo que entra y sale del motor.
//! - `quickjs.rs`: la implementación con QuickJS, límites y funciones nativas.
//! - `prelude.js`: el objeto global `tlaku` (`script`, `doc`, `ops`) y el cierre del código dinámico.
//! - `apply.rs`: aplicar el lote sobre una copia del documento ([`run_script`]).
//! - `limits.rs`, `error.rs`.

mod apply;
mod engine;
mod error;
mod limits;
mod quickjs;

pub use apply::{ScriptRun, Summary, run_script};
pub use engine::{EngineInput, EngineOutput, RegisteredOp, ScriptEngine, ScriptMeta};
pub use error::{ErrorKind, ScriptError};
pub use limits::Limits;
pub use quickjs::QuickJsEngine;

/// Versión más alta del contrato (`api` de `tlaku.script`) que esta versión de Tlaku entiende.
pub const API_VERSION: u64 = 1;
