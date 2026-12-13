//! Servidor MCP de Tlaku (fase M1, modo archivo; fase M2, modo en vivo con la app abierta).
//!
//! Deja que un agente (Claude, Cursor, VS Code, Antigravity...) diseñe para láser con el motor de
//! Tlaku: abre o crea documentos en memoria, los edita con lotes atómicos de operaciones, los
//! mira en una imagen pequeña y los guarda o exporta **solo dentro de las carpetas que el usuario
//! autorizó** (`--allow-dir`). Se lanza como `tlaku mcp` (CLI) o como `<app> mcp` (el ejecutable de
//! la app de escritorio; ver `args.rs`) y habla JSON-RPC por stdio (los registros
//! van a stderr, nunca a stdout); opcionalmente, por HTTP local con `--http` (ver `http.rs`).
//!
//! **No hay herramientas de máquina**: nada mueve, encuadra, inicia ni pausa; no hay consola,
//! G-code, macros ni preferencias, ni se ejecuta código. Una prueba automática recorre la lista
//! de herramientas y falla si aparece algo así.
//!
//! Mapa del crate:
//! - `args.rs`: argumentos de la línea de comandos y `main_from_args` (sin dependencias).
//! - `http.rs`: transporte HTTP local opcional (`--http`): solo loopback, token, `Host`/`Origin`.
//! - `server.rs`: estado compartido y enrutador; ahí se explica cómo agregar una herramienta.
//! - `tools/`: las herramientas, agrupadas por tema.
//! - `prompts.rs`: los atajos (`image_to_part`, `box_to_size`, `text_to_engrave`).
//! - `ops/`: el lenguaje de `tlaku_apply_ops` (una operación = un struct documentado).
//! - `state.rs`: documentos abiertos, `revision` y deshacer.
//! - `paths.rs`: carpetas permitidas. `project.rs`: leer y escribir `.tlaku`.
//! - `render.rs`: la vista PNG y el calco sobre el original. `describe.rs`: cajas, nodos y capas
//!   para el agente.
//! - `quality.rs`: `tlaku_check_design` (con el ancho mínimo real). `measure.rs`: `tlaku_measure`.
//! - `inspect.rs` y `compare.rs`: el análisis de imagen y la comparación de máscaras detrás de
//!   `tlaku_inspect_image` y `tlaku_compare_with_reference`.
//! - `bridge.rs`: cliente del puente con la app abierta (modo en vivo, protocolo v1). `live.rs`:
//!   documentos vinculados a una pestaña de la app y cómo se confirman los cambios allí.
//!
//! El plan completo (modo en vivo con la app, imagen a pieza, calidad) está en
//! `docs/plan-mcp-y-tablet.md`, sección 1.

mod apps;
mod args;
mod bridge;
mod compare;
mod config;
mod describe;
mod digits;
mod error;
mod http;
mod inspect;
mod layers;
mod live;
mod measure;
mod ops;
mod paths;
mod project;
mod prompts;
mod quality;
mod render;
mod schema;
mod server;
mod state;
mod svg_names;
mod tones;
mod tools;

pub use args::{MAX_IMAGE_PX, MIN_IMAGE_PX, USAGE, main_from_args, parse_args, parse_args_http};
pub use bridge::{BRIDGE_FILE_ENV, BridgeOptions, DEFAULT_TIMEOUT, default_discovery_path};
pub use config::{Config, DEFAULT_MAX_RENDER_PX};
pub use http::{
    DEFAULT_HTTP_PORT, HttpOptions, HttpServer, MAX_BODY_BYTES, MIN_TOKEN_CHARS, TOKEN_ENV,
    bind_http, bind_http_server, parse_http_addr, run_http, serve_http, token_from_env,
    validate_token,
};
pub use server::TlakuServer;

/// Lo que reutilizan los scripts (`tlaku-script`): el **mismo** lenguaje de operaciones que
/// `tlaku_apply_ops` y las mismas descripciones de objetos y capas. Una sola lista de operaciones:
/// la del enum `Op`.
pub mod design_ops {
    pub use crate::describe::{LayerInfo, ObjectInfo, doc_bbox, layer_infos, object_info};
    pub use crate::error::ToolError;
    pub use crate::ops::{
        Batch, BatchFailure, Effects, MAX_OBJECTS, MAX_OPS, MeasureText, Op, measure_text,
        op_names, parse_op, parse_ops, parse_ops_limit,
    };
    pub use crate::paths::AllowedDirs;
}

use rmcp::ServiceExt;

/// Atiende un cliente MCP por la entrada y salida estándar hasta que se cierre.
///
/// Nunca escribe nada propio en stdout: ese canal es solo del protocolo.
pub async fn serve_stdio(config: Config) -> Result<(), String> {
    let server = TlakuServer::new(config)?;
    let running = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| format!("could not start the MCP server: {e}"))?;
    running
        .waiting()
        .await
        .map_err(|e| format!("MCP server stopped with an error: {e}"))?;
    Ok(())
}

/// Como [`serve_stdio`], creando el motor asíncrono: para quien no usa `tokio` (el CLI).
pub fn run_stdio(config: Config) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("could not start the async runtime: {e}"))?;
    rt.block_on(serve_stdio(config))
}
