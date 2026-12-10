//! Puente entre la app y el servidor MCP (`tlaku mcp`): el «modo en vivo».
//!
//! Con el interruptor «Conexión en vivo» encendido (preferencia `mcpLive`, apagada de fábrica), la
//! app abre un socket local (Unix o tubería con nombre) y deja un archivo `mcp-bridge.json` en su
//! carpeta de datos con el socket y un token nuevo en cada arranque. El cliente MCP lo lee, conecta,
//! se identifica con `hello` y desde ahí puede **ver y editar el diseño abierto**: leer el
//! documento de una pestaña, reemplazarlo (una sola entrada de historial «Agente: …», así un
//! deshacer quita el lote entero), proponerlo (la interfaz lo muestra con Aplicar / Descartar y
//! la respuesta llega cuando el usuario decide; el cliente también puede decidir por él con
//! `decide_proposal`, desde otra conexión, para la vista dentro del chat), abrir un archivo en pestaña nueva y traer la ventana al frente.
//! Protocolo completo: `docs/app-api/mcp-puente.md`.
//!
//! # Seguridad
//!
//! - **Ningún método toca la máquina** (`decide_proposal` tampoco: solo aplica o descarta un diseño que ya
//!   estaba propuesto). La lista de métodos es cerrada (`protocol::Method`); todo
//!   lo demás se rechaza aquí, en el servidor, con `bad_request` y no llega a la interfaz.
//! - Sin el interruptor no hay socket ni archivo de descubrimiento. El socket vive en una carpeta
//!   privada (0700) y el archivo es 0600; el token es de 256 bits y se compara en tiempo
//!   constante. Un token malo o un primer mensaje que no es `hello` cierra la conexión sin
//!   responder. Un solo cliente a la vez (`busy`).
//! - La interfaz tiene la última palabra: si hay un trabajo en curso desde una pestaña, no se la
//!   cambia (`job_running`).
//!
//! # Piezas
//!
//! - [`protocol`]: formato, métodos, validación (pura).
//! - [`session`]: una conexión como máquina de estados (pura).
//! - [`server`]: el socket (`interprocess`) y sus hilos.
//! - [`discovery`]: el archivo `mcp-bridge.json`.
//! - Este módulo: el estado de Tauri, el reenvío a la interfaz (evento `mcp://request` y comando
//!   `mcp_bridge_reply`, con tiempo de espera) y los comandos `mcp_bridge_configure`/`_reply`.

pub mod discovery;
pub mod protocol;
pub mod server;
pub mod session;

#[cfg(test)]
mod tests;

use protocol::{BridgeError, Code, Method, UiReply, UiRequest};
use serde::Serialize;
use serde_json::{Value, json};
use server::{BridgeServer, ServerConfig, new_token};
use session::Backend;
use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// Evento hacia la ventana principal con una petición del cliente.
pub const EVENT_REQUEST: &str = "mcp://request";
/// Cuánto espera el puente la respuesta de la interfaz (leer, aplicar, estado).
pub const UI_TIMEOUT: Duration = Duration::from_secs(10);
/// `open_path` puede importar archivos grandes.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
/// Margen que se suma a la espera de una propuesta: la interfaz caduca la suya a los `timeout_s`
/// exactos y contesta `expired`; este plazo solo cubre una interfaz que no responde.
pub const PROPOSE_GRACE: Duration = Duration::from_secs(15);

// ---------------------------------------------------------------------------
// Peticiones en vuelo hacia la interfaz
// ---------------------------------------------------------------------------

/// Peticiones reenviadas a la interfaz que esperan respuesta.
#[derive(Default)]
pub struct Pending {
    next: Mutex<u64>,
    waiting: Mutex<HashMap<u64, Sender<UiReply>>>,
}

impl Pending {
    /// Registra una petición nueva; devuelve su número y por dónde llegará la respuesta.
    pub fn register(&self) -> (u64, mpsc::Receiver<UiReply>) {
        let (tx, rx) = mpsc::channel();
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        *next += 1;
        let id = *next;
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        (id, rx)
    }

    /// Entrega la respuesta de la interfaz. `false` si nadie la espera ya (venció o no existe).
    pub fn fulfil(&self, id: u64, reply: UiReply) -> bool {
        let tx = self
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        tx.is_some_and(|tx| tx.send(reply).is_ok())
    }

    /// Olvida una petición (venció el tiempo o no se pudo mandar).
    pub fn cancel(&self, id: u64) {
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }
}

/// Quién envía una petición a la interfaz y espera su respuesta (la app real, o un doble).
pub trait UiLink: Send + Sync + 'static {
    fn send(&self, req: u64, method: &str, params: &Value) -> Result<(), String>;
    fn focus(&self);
}

/// El `Backend` de la app: valida, reenvía a la interfaz y espera.
pub struct AppBackend<L: UiLink> {
    pub link: L,
    pub pending: Arc<Pending>,
    pub timeout: Duration,
    pub open_timeout: Duration,
    /// Cuánto vale un «segundo» de `timeout_s` en una propuesta (1 s de verdad; las pruebas lo acortan).
    pub propose_second: Duration,
    pub propose_grace: Duration,
}

impl<L: UiLink> AppBackend<L> {
    fn forward(&self, method: Method, params: Value) -> Result<Value, BridgeError> {
        let wait = if method == Method::OpenPath {
            self.open_timeout
        } else {
            self.timeout
        };
        self.forward_wait(method, params, wait)
    }

    fn forward_wait(
        &self,
        method: Method,
        params: Value,
        wait: Duration,
    ) -> Result<Value, BridgeError> {
        let (req, rx) = self.pending.register();
        if let Err(e) = self.link.send(req, method.name(), &params) {
            self.pending.cancel(req);
            return Err(BridgeError::new(
                Code::Internal,
                format!("could not reach the Tlaku window: {e}"),
            ));
        }
        match rx.recv_timeout(wait) {
            Ok(reply) => reply.into_result(),
            Err(_) => {
                self.pending.cancel(req);
                Err(BridgeError::new(
                    Code::Internal,
                    "the Tlaku window did not answer in time",
                ))
            }
        }
    }
}

impl<L: UiLink> Backend for AppBackend<L> {
    fn call(&self, method: Method, params: Value) -> Result<Value, BridgeError> {
        match method {
            // `hello` lo resuelve la sesión; no debería llegar.
            Method::Hello => Err(BridgeError::new(Code::Internal, "unexpected hello")),
            Method::Focus => {
                self.link.focus();
                Ok(json!({}))
            }
            Method::ApplyDocument => {
                // Se valida con la misma lectura que al abrir un `.tlaku` antes de molestar a la interfaz.
                let mut params = params;
                let doc = protocol::normalize_document(&params["document"])?;
                params["document"] = doc;
                self.forward(method, params)
            }
            Method::ProposeDocument => {
                // Igual que `apply_document`, pero la respuesta llega cuando el usuario decide: este
                // hilo es el de la conexión (no el de la interfaz ni el de otras ventanas), así que
                // esperar aquí no bloquea la app; la interfaz caduca la propuesta a los `timeout_s`.
                let mut params = params;
                let doc = protocol::normalize_document(&params["document"])?;
                params["document"] = doc;
                let secs = params["timeout_s"]
                    .as_u64()
                    .unwrap_or(protocol::PROPOSE_DEFAULT_S);
                let wait = self
                    .propose_second
                    .saturating_mul(u32::try_from(secs).unwrap_or(u32::MAX))
                    .saturating_add(self.propose_grace);
                self.forward_wait(method, params, wait)
            }
            Method::Status | Method::GetDocument | Method::DecideProposal | Method::OpenPath => {
                self.forward(method, params)
            }
        }
    }
}

/// Enlace real con la ventana principal de Tauri.
struct TauriLink(AppHandle);

impl UiLink for TauriLink {
    fn send(&self, req: u64, method: &str, params: &Value) -> Result<(), String> {
        let payload = UiRequest {
            req,
            method,
            params,
        };
        self.0
            .emit_to("main", EVENT_REQUEST, payload)
            .map_err(|e| e.to_string())
    }

    fn focus(&self) {
        focus_main(&self.0);
    }
}

/// Trae la ventana principal al frente (la saca del minimizado si hace falta).
pub fn focus_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

// ---------------------------------------------------------------------------
// Estado y comandos
// ---------------------------------------------------------------------------

/// Estado del puente dentro de la app.
#[derive(Default)]
pub struct BridgeState {
    server: Mutex<Option<BridgeServer>>,
    pending: Arc<Pending>,
}

/// Lo que ve la interfaz tras configurar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BridgeStatus {
    pub running: bool,
    /// Por qué no pudo arrancar (otra instancia lo tiene, sin carpeta de datos, etc.).
    pub error: Option<String>,
}

impl BridgeState {
    /// Enciende o apaga el puente. Encender dos veces no hace nada; apagar sin estar encendido, tampoco.
    pub fn configure(&self, app: &AppHandle, enabled: bool) -> BridgeStatus {
        let mut slot = self.server.lock().unwrap_or_else(|e| e.into_inner());
        if !enabled {
            if let Some(s) = slot.take() {
                s.stop();
            }
            return BridgeStatus {
                running: false,
                error: None,
            };
        }
        if slot.is_some() {
            return BridgeStatus {
                running: true,
                error: None,
            };
        }
        match start(app, &self.pending) {
            Ok(s) => {
                *slot = Some(s);
                BridgeStatus {
                    running: true,
                    error: None,
                }
            }
            Err(e) => BridgeStatus {
                running: false,
                error: Some(e),
            },
        }
    }

    /// Apaga el puente al cerrar la app.
    pub fn shutdown(&self) {
        let taken = self.server.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(s) = taken {
            s.stop();
        }
    }
}

fn start(app: &AppHandle, pending: &Arc<Pending>) -> Result<BridgeServer, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("sin carpeta de datos: {e}"))?;
    let env = std::env::var(discovery::ENV_OVERRIDE).ok();
    let backend = AppBackend {
        link: TauriLink(app.clone()),
        pending: Arc::clone(pending),
        timeout: UI_TIMEOUT,
        open_timeout: OPEN_TIMEOUT,
        propose_second: Duration::from_secs(1),
        propose_grace: PROPOSE_GRACE,
    };
    BridgeServer::start(
        ServerConfig {
            discovery_path: discovery::file_path(&dir, env.as_deref()),
            app_data_dir: dir,
            token: new_token(),
            app_version: app.package_info().version.to_string(),
        },
        Arc::new(backend),
    )
    .map_err(|e| e.to_string())
}

/// Enciende o apaga el puente según el interruptor «Conexión en vivo» (preferencia `mcpLive`).
#[tauri::command(rename_all = "snake_case")]
pub fn mcp_bridge_configure(
    app: AppHandle,
    state: State<'_, BridgeState>,
    enabled: bool,
) -> BridgeStatus {
    state.configure(&app, enabled)
}

/// La interfaz contesta una petición del puente (`mcp://request`). `false` si ya nadie la esperaba.
#[tauri::command(rename_all = "snake_case")]
pub fn mcp_bridge_reply(state: State<'_, BridgeState>, req: u64, reply: UiReply) -> bool {
    state.pending.fulfil(req, reply)
}
