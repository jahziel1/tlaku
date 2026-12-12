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
//! - `prelude.js`: el objeto global `tlaku` (`script`, `doc`, `ops`, `geo`, `measure`, `rng`) y el cierre del código dinámico.
//! - `params.rs`: los siete tipos de `params`, su validación y el acotado de los valores (S2).
//! - `apply.rs`: aplicar el lote sobre una copia del documento ([`run_script`]).
//! - `worker.rs`: el motor en un proceso hijo que se mata si se pasa del tiempo (S3): `serve` (el hijo) y
//!   `run_in_child` (el padre). Lo usa la app; `src/bin/tlaku-script-worker.rs` es solo para las pruebas.
//! - `limits.rs`, `error.rs`.

mod apply;
mod engine;
mod error;
mod limits;
mod params;
mod quickjs;
pub mod worker;

pub use apply::{ScriptRun, Summary, run_script, run_script_full, run_script_with};
pub use engine::{EngineInput, EngineOutput, RegisteredOp, ScriptEngine, ScriptMeta};
pub use error::{ErrorKind, ScriptError};
pub use limits::Limits;
pub use params::{ChoiceOption, MAX_PARAMS, ParamDecl, ParamSpec, resolve_values};
pub use quickjs::QuickJsEngine;

/// Versión más alta del contrato (`api` de `tlaku.script`) que esta versión de Tlaku entiende.
pub const API_VERSION: u64 = 1;
