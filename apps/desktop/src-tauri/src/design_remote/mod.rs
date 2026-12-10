//! Diseñar desde una tablet por la red local (fase T2 del plan de tablet).
//!
//! La app de escritorio sirve **su propia interfaz** a la tablet y atiende un WebSocket por el que
//! la tablet llama a los comandos de edición (ajuste de trazo, booleanas, texto, generadores...).
//! La máquina sigue conectada a la computadora: **ningún cliente de diseño puede conectar, mover,
//! enviar ni arrancar la máquina**, y eso se rechaza en el servidor ([`dispatch`]).
//!
//! # Piezas
//!
//! - [`pairing`]: código de un solo uso con caducidad, sesiones, límite de intentos y el **candado
//!   de editor** (una tablet a la vez). Puro: el tiempo entra como parámetro.
//! - [`dispatch`]: la **lista blanca** de comandos y su despacho a las mismas funciones que los
//!   comandos de Tauri.
//! - [`server`]: HTTP con `axum` (interfaz estática, `POST /design/pair`, `GET /design/ws`).
//!
//! Comparte con el control remoto del celular (`remote/`) las direcciones de la red local y los
//! filtros de red (par local, `Host` IP, origen propio), pero es **otro servidor, otro puerto y
//! otra autenticación**: encender uno no enciende el otro. Apagado de fábrica; se enciende desde
//! «Diseñar desde una tablet…». Diseño y riesgos: `docs/diseno-tablet-t2.md`.
//!
//! No hay HTTPS (lo trae la fase T3): el código y la cookie viajan en claro por la Wi-Fi. Usa solo
//! redes de confianza.

pub mod dispatch;
pub mod docsync;
pub mod pairing;
pub mod server;
// Autoridad de certificados de la fase T3-1: el servidor TLS que la usa llega en T3-2, así que por ahora
// nada la llama desde fuera.
#[allow(dead_code)]
mod tls;

#[cfg(test)]
mod tests;

use crate::remote::net::{self, LocalAddr};
use docsync::{DocLink, DocPending, TauriDocLink};
use pairing::{Pairing, SessionView};
use serde::{Deserialize, Serialize};
use server::{Asset, Assets, DocBus, Server};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, State};
use tlaku_i18n::tr;
use tokio::sync::broadcast;

use crate::mcp_bridge::protocol::UiReply;

/// Puerto de preferencia (si está ocupado se usa uno libre).
pub const DEFAULT_PORT: u16 = 47803;

/// Lo que la interfaz de la PC configura.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DesignConfig {
    pub enabled: bool,
    /// IP donde escuchar; `None` o una que ya no existe = la recomendada.
    #[serde(default)]
    pub ip: Option<String>,
}

/// Estado del servidor, que la interfaz de la PC muestra en el diálogo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DesignStatus {
    pub running: bool,
    pub port: u16,
    pub ip: Option<String>,
    /// Dirección sin el código (`http://192.168.1.20:47803/`).
    pub url: Option<String>,
    /// Dirección con el código de un solo uso, la del QR (`…/#pair=<código>`). `None` si el código
    /// ya se usó o caducó: pide uno nuevo.
    pub pair_url: Option<String>,
    /// El QR de `pair_url` como imagen SVG.
    pub qr_svg: Option<String>,
    /// Segundos que le quedan al código.
    pub code_expires_in_s: Option<u64>,
    /// La tablet que está editando ahora (conexión abierta), si hay una.
    pub editor: Option<SessionView>,
    /// Todas las tablets emparejadas.
    pub sessions: Vec<SessionView>,
    /// Por qué no pudo arrancar (puerto ocupado, sin red, etc.).
    pub error: Option<String>,
    /// Direcciones de este equipo donde se puede escuchar.
    pub addrs: Vec<LocalAddr>,
}

struct Running {
    pairing: Arc<Pairing>,
    /// Se mantiene vivo mientras corre; soltarlo apaga el servidor.
    _server: Server,
    ip: Ipv4Addr,
    port: u16,
    requested_ip: Option<String>,
    /// El código que sigue vigente, para armar el QR.
    code: Option<String>,
    /// Avisos `document` hacia las tablets conectadas.
    events: broadcast::Sender<serde_json::Value>,
}

#[derive(Default)]
struct Inner {
    running: Option<Running>,
    error: Option<String>,
}

/// Estado administrado por Tauri: el servidor de diseño (si está encendido).
#[derive(Default)]
pub struct DesignRemoteState {
    inner: Mutex<Inner>,
    /// Peticiones de las tablets que esperan la respuesta de la ventana (`design_remote_reply`).
    pending: Arc<DocPending>,
}

fn open_error(e: &io::Error, ip: Ipv4Addr) -> String {
    match e.kind() {
        io::ErrorKind::AddrNotAvailable => tr!("desktop.remote.addr_unavailable", ip = ip),
        _ => tr!(
            "desktop.remote.open_failed",
            port = DEFAULT_PORT,
            ip = ip,
            err = e
        ),
    }
}

/// Abre el puerto de preferencia o, si está ocupado, uno libre.
fn start_server(
    pairing: Arc<Pairing>,
    assets: Arc<dyn Assets>,
    bus: DocBus,
    ip: Ipv4Addr,
    port: u16,
) -> io::Result<Server> {
    match Server::start(
        pairing.clone(),
        assets.clone(),
        bus.clone(),
        SocketAddr::from((ip, port)),
    ) {
        Err(e) if e.kind() == io::ErrorKind::AddrInUse && port != 0 => {
            Server::start(pairing, assets, bus, SocketAddr::from((ip, 0)))
        }
        other => other,
    }
}

impl DesignRemoteState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Estado actual para la interfaz de la PC.
    pub fn status(&self, addrs: Vec<LocalAddr>) -> DesignStatus {
        let now = Instant::now();
        let g = self.lock();
        match &g.running {
            Some(r) => {
                let sessions = r.pairing.views(now);
                let remaining = r.pairing.code_remaining(now);
                let pair_url = remaining
                    .and(r.code.as_ref())
                    .map(|c| format!("http://{}:{}/#pair={c}", r.ip, r.port));
                DesignStatus {
                    running: true,
                    port: r.port,
                    ip: Some(r.ip.to_string()),
                    url: Some(format!("http://{}:{}/", r.ip, r.port)),
                    qr_svg: pair_url
                        .as_deref()
                        .and_then(|u| crate::remote::qr_svg(u).ok()),
                    pair_url,
                    code_expires_in_s: remaining,
                    editor: sessions.iter().find(|s| s.editor && s.connected).cloned(),
                    sessions,
                    error: None,
                    addrs,
                }
            }
            None => DesignStatus {
                running: false,
                port: DEFAULT_PORT,
                ip: None,
                url: None,
                pair_url: None,
                qr_svg: None,
                code_expires_in_s: None,
                editor: None,
                sessions: Vec::new(),
                error: g.error.clone(),
                addrs,
            },
        }
    }

    /// Enciende, apaga o mueve el servidor. `addrs` son las direcciones locales del equipo (en las
    /// pruebas, las que se quiera).
    pub fn configure(
        &self,
        config: &DesignConfig,
        assets: Arc<dyn Assets>,
        link: Arc<dyn DocLink>,
        addrs: Vec<LocalAddr>,
        port: u16,
    ) -> DesignStatus {
        {
            let mut g = self.lock();
            if !config.enabled {
                // Al apagar, todas las tablets quedan fuera: encender de nuevo pide emparejar otra vez.
                if let Some(r) = g.running.take() {
                    r.pairing.revoke_all();
                }
                g.error = None;
                drop(g);
                return self.status(addrs);
            }
            if g.running
                .as_ref()
                .is_some_and(|r| r.requested_ip == config.ip)
            {
                drop(g);
                return self.status(addrs);
            }
            if let Some(r) = g.running.take() {
                r.pairing.revoke_all();
            }
            g.error = None;
        }
        let result = net::pick_addr(config.ip.as_deref(), &addrs).and_then(|ip| {
            let pairing = Arc::new(Pairing::new());
            let bus = DocBus::new(link);
            let events = bus.events.clone();
            let server = start_server(pairing.clone(), assets, bus, ip, port)
                .map_err(|e| open_error(&e, ip))?;
            let (code, _) = pairing.new_code(Instant::now());
            Ok(Running {
                pairing,
                port: server.addr().port(),
                _server: server,
                ip,
                requested_ip: config.ip.clone(),
                code: Some(code),
                events,
            })
        });
        let mut g = self.lock();
        match result {
            Ok(r) => g.running = Some(r),
            Err(e) => g.error = Some(e),
        }
        drop(g);
        self.status(addrs)
    }

    /// Código nuevo (anula el anterior). No hace nada si el servidor está apagado.
    pub fn new_code(&self, addrs: Vec<LocalAddr>) -> DesignStatus {
        if let Some(r) = self.lock().running.as_mut() {
            let (code, _) = r.pairing.new_code(Instant::now());
            r.code = Some(code);
        }
        self.status(addrs)
    }

    /// El documento de una pestaña cambió en la computadora: avisa a las tablets que la tienen
    /// cargada. `true` si hay alguna tablet conectada escuchando (si no, la ventana puede dejar de avisar).
    pub fn notify_document(&self, tab_id: &str, revision: u64) -> bool {
        self.lock().running.as_ref().is_some_and(|r| {
            r.events
                .send(docsync::document_event(tab_id, revision))
                .is_ok()
        })
    }

    /// Entrega la respuesta de la ventana a una petición de la tablet.
    pub fn reply(&self, req: u64, reply: UiReply) -> bool {
        self.pending.fulfil(req, reply)
    }

    /// Expulsa a una tablet por su id. `true` si existía.
    pub fn kick(&self, id: &str) -> bool {
        self.lock()
            .running
            .as_ref()
            .is_some_and(|r| r.pairing.kick(id))
    }
}

// ---------------------------------------------------------------------------
// Interfaz embebida (Tauri)
// ---------------------------------------------------------------------------

/// Los archivos de la interfaz que Tauri trae embebidos (en desarrollo, los de `frontendDist`).
struct TauriAssets(AppHandle);

impl Assets for TauriAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        self.0
            .asset_resolver()
            .get(path.to_string())
            .map(|a| Asset {
                bytes: a.bytes,
                mime: a.mime_type,
            })
    }
}

// ---------------------------------------------------------------------------
// Comandos de Tauri (solo la ventana de la PC; no están en la lista blanca de la tablet)
// ---------------------------------------------------------------------------

/// Estado actual (QR, tablets, direcciones disponibles).
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_status(state: State<'_, DesignRemoteState>) -> DesignStatus {
    state.status(net::local_addrs())
}

/// Enciende o apaga el servidor de diseño para tablets, o cambia su dirección.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_configure(
    app: AppHandle,
    state: State<'_, DesignRemoteState>,
    config: DesignConfig,
) -> DesignStatus {
    let link = TauriDocLink {
        app: app.clone(),
        pending: state.pending.clone(),
    };
    state.configure(
        &config,
        Arc::new(TauriAssets(app)),
        Arc::new(link),
        net::local_addrs(),
        DEFAULT_PORT,
    )
}

/// Código de emparejamiento nuevo: el anterior deja de valer.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_new_code(state: State<'_, DesignRemoteState>) -> DesignStatus {
    state.new_code(net::local_addrs())
}

/// Desconecta a una tablet por su id (y libera el candado de editor si lo tenía).
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_kick(state: State<'_, DesignRemoteState>, id: String) -> DesignStatus {
    state.kick(&id);
    state.status(net::local_addrs())
}

/// La ventana contesta una petición de la tablet (`design://request`). `false` si ya nadie la esperaba.
/// Solo la ventana de la computadora puede llamarlo; no está en la lista blanca de la tablet.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_reply(state: State<'_, DesignRemoteState>, req: u64, reply: UiReply) -> bool {
    state.reply(req, reply)
}

/// El documento de una pestaña cambió en la computadora. Avisa a las tablets que la tienen cargada
/// (evento `document`). Devuelve si hay alguna tablet escuchando: con `false` la ventana deja de avisar
/// hasta que una tablet vuelva a pedir el documento.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_document_changed(
    state: State<'_, DesignRemoteState>,
    tab_id: String,
    revision: u64,
) -> bool {
    state.notify_document(&tab_id, revision)
}
