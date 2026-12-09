//! El servidor MCP: estado compartido, enrutador de herramientas e información del protocolo.
//!
//! **Cómo agregar una herramienta:** crea (o abre) un archivo en `tools/`, escribe una función
//! `async fn` dentro de un `impl TlakuServer` marcado con `#[tool_router(router = <nombre>_router,
//! vis = "pub(crate)")]` y anótala con `#[tool(name = "tlaku_...", description = ..., input_schema
//! = schema_of::<Entrada>(), output_schema = schema_of::<Salida>(), annotations(...))]`. Devuelve
//! `Result<CallToolResult, ErrorData>` con `finish(...)` y `reply(resumen, &salida)`. Después suma
//! su enrutador en [`TlakuServer::new`] y actualiza la captura `tests/golden/tools.json`.

use crate::config::Config;
use crate::error::ToolResult;
use crate::paths::AllowedDirs;
use crate::state::{OpenDoc, Workspace};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, tool_handler};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Lo que comparten todas las herramientas.
pub(crate) struct Shared {
    pub allowed: AllowedDirs,
    pub max_render_px: u32,
    pub workspace: Mutex<Workspace>,
    /// Carpeta de los PNG de `tlaku_render_view` cuando no se pide otra.
    pub render_dir: PathBuf,
}

#[derive(Clone)]
pub struct TlakuServer {
    pub(crate) shared: Arc<Shared>,
    tool_router: ToolRouter<Self>,
}

/// Instrucciones que el cliente puede mostrar al modelo al conectarse.
const INSTRUCTIONS: &str = "\
Tlaku MCP: design for laser cutters and engravers. File mode: you edit in-memory copies of documents; \
nothing here controls a machine.\n\
Workflow: tlaku_open_document (open a file or create an empty one; keep the returned doc_id) -> \
tlaku_apply_ops (atomic batches of operations) -> tlaku_render_view (look at the result) -> \
tlaku_save_as / tlaku_export.\n\
Units: millimeters. Origin: bottom-left, Y points up. Rotation: counter-clockwise degrees.\n\
Layers carry the cut/engrave settings (speed in mm/min, power in percent); change them with tlaku_set_layer. \
Files can only be read or written inside the folders the user allowed with --allow-dir.\n\
Every edit returns a new revision; pass base_revision to detect that something changed in between, \
and use tlaku_undo to revert your last batch.";

impl TlakuServer {
    pub fn new(config: Config) -> Result<Self, String> {
        let allowed = AllowedDirs::new(&config.allow_dirs)?;
        let render_dir = std::env::temp_dir()
            .join(format!("tlaku-mcp-{}", std::process::id()))
            .join("renders");
        let shared = Shared {
            allowed,
            max_render_px: config.max_render_px.clamp(64, 4096),
            workspace: Mutex::new(Workspace::default()),
            render_dir,
        };
        Ok(Self {
            shared: Arc::new(shared),
            tool_router: Self::document_router()
                + Self::objects_router()
                + Self::edit_router()
                + Self::parts_router()
                + Self::render_router()
                + Self::fonts_router(),
        })
    }

    fn workspace(&self) -> MutexGuard<'_, Workspace> {
        self.shared
            .workspace
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Ejecuta `f` con el documento `doc_id` (con el bloqueo del espacio de trabajo tomado).
    pub(crate) fn with_doc<R>(
        &self,
        doc_id: &str,
        f: impl FnOnce(&mut OpenDoc) -> ToolResult<R>,
    ) -> ToolResult<R> {
        let mut ws = self.workspace();
        f(ws.get_mut(doc_id)?)
    }

    /// Nombres de todas las herramientas, en el orden en que se publican.
    pub fn tool_names(&self) -> Vec<String> {
        self.tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TlakuServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tlaku-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}
