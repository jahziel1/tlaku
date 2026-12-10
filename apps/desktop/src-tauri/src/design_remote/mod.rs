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
//! - [`setup`]: servidor HTTP aparte y temporal (puerto 47804, máximo 10 minutos) que reparte la raíz a la
//!   tablet: página `/setup`, perfil de iOS y `.cer` de Android.
//!
//! Comparte con el control remoto del celular (`remote/`) las direcciones de la red local y los
//! filtros de red (par local, `Host` IP, origen propio), pero es **otro servidor, otro puerto y
//! otra autenticación**: encender uno no enciende el otro. Apagado de fábrica; se enciende desde
//! «Diseñar desde una tablet…». Diseño y riesgos: `docs/diseno-tablet-t2.md`.
//!
//! # HTTPS (fase T3)
//!
//! Por omisión el servidor habla **HTTPS** con una raíz propia de la instalación ([`tls`]); la tablet
//! debe instalar esa raíz una vez (etapas T3-3 y T3-4). Con `tls: false` en la configuración vuelve el
//! modo HTTP de la fase T2, en el que el código y la cookie viajan en claro por la Wi-Fi: usa solo redes de
//! confianza. **No hay vuelta silenciosa**: si la raíz no se puede cargar o crear, el servidor no
//! arranca y el error llega al diálogo.

pub mod dispatch;
pub mod docsync;
pub mod pairing;
pub mod server;
pub mod setup;
// Autoridad de certificados (T3-1), lo que el servidor usa de ella (T3-2) y su instalación en la tablet (T3-3).
// Algunas piezas solo las usan las pruebas.
#[allow(dead_code)]
mod tls;

#[cfg(test)]
mod tests;

use crate::remote::net::{self, LocalAddr};
use docsync::{DocLink, DocPending, TauriDocLink};
use pairing::{Pairing, SessionView};
use serde::{Deserialize, Serialize};
use server::{Asset, Assets, DocBus, Server};
use setup::{SETUP_PORT, SETUP_TTL, SetupInfo, SetupServer};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use time::OffsetDateTime;
use tlaku_i18n::tr;
use tls::serve::{LeafResolver, RENEW_CHECK_EVERY, Renewer, TlsConfig, TlsRejects, first_leaf};
use tls::store::{RootOrigin, RootStore, TrustedOnce};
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
    /// HTTPS (por omisión) o HTTP sin cifrar.
    #[serde(default = "default_tls")]
    pub tls: bool,
}

fn default_tls() -> bool {
    true
}

/// Estado del servidor, que la interfaz de la PC muestra en el diálogo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DesignStatus {
    pub running: bool,
    pub port: u16,
    pub ip: Option<String>,
    /// Dirección sin el código (`https://192.168.1.20:47803/`, o `http://` en modo sin cifrar).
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
    /// Modo de la última configuración: `true` = HTTPS, `false` = HTTP. (Apagado, el que se usará al encender.)
    pub tls: bool,
    /// Huella SHA-256 de la raíz (`AB:CD:…`); solo con el servidor encendido en HTTPS.
    pub root_fingerprint: Option<String>,
    /// Fin de la validez de la raíz, en milisegundos desde 1970; solo con el servidor encendido en HTTPS.
    pub root_not_after: Option<i64>,
    /// La raíz es **nueva** (se regeneró, o la guardada faltaba o no servía): las tablets deben instalar
    /// la nueva. Solo con el servidor encendido en HTTPS; dura hasta apagar el servidor.
    pub root_regenerated: bool,
    /// `http://<ip>:<puerto>/setup` mientras el panel de instalación está abierto (T3-3); si no, `None`.
    pub setup_url: Option<String>,
    /// El QR de `setup_url` como imagen SVG.
    pub setup_qr_svg: Option<String>,
    /// Segundos que le quedan al puerto de instalación (máximo 600).
    pub setup_expires_in_s: Option<u64>,
    /// Apretones TLS rechazados por una tablet que no confía en la raíz, desde que arrancó el servidor.
    pub tls_rejects: u32,
    /// IP del último de esos rechazos.
    pub tls_last_reject_ip: Option<String>,
    /// Una tablet ya abrió una sesión HTTPS con éxito. Se guarda junto a la raíz y se borra al regenerarla;
    /// sirve para plegar el paso de instalar el certificado. Solo con el servidor encendido en HTTPS.
    pub tls_trusted_once: bool,
}

/// Lo que se sabe de la raíz mientras el servidor corre en HTTPS.
struct TlsInfo {
    fingerprint: String,
    not_after_ms: Option<i64>,
    /// Certificado raíz en DER (público): lo que reparte el servidor de instalación y guarda «Guardar certificado».
    root_der: Vec<u8>,
    /// Apretones rechazados por falta de confianza.
    rejects: Arc<TlsRejects>,
    /// Una tablet ya abrió una sesión HTTPS.
    trusted: Arc<TrustedOnce>,
    /// Revisa cada hora si hay que firmar otra hoja; al soltarse se detiene.
    _renewer: Renewer,
}

struct Running {
    pairing: Arc<Pairing>,
    /// Se mantiene vivo mientras corre; soltarlo apaga el servidor.
    _server: Server,
    ip: Ipv4Addr,
    port: u16,
    requested_ip: Option<String>,
    /// `Some` si corre en HTTPS.
    tls: Option<TlsInfo>,
    /// Servidor de instalación del certificado, mientras el panel está abierto. Se cierra solo; apagar el
    /// servidor de diseño lo suelta (y con él, el puerto).
    setup: Option<SetupServer>,
    /// El código que sigue vigente, para armar el QR.
    code: Option<String>,
    /// Avisos `document` hacia las tablets conectadas.
    events: broadcast::Sender<serde_json::Value>,
}

struct Inner {
    running: Option<Running>,
    error: Option<String>,
    /// Modo de la última configuración (HTTPS por omisión).
    tls_pref: bool,
    /// Ver [`DesignStatus::root_regenerated`].
    root_regenerated: bool,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            running: None,
            error: None,
            tls_pref: true,
            root_regenerated: false,
        }
    }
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
    tls: Option<TlsConfig>,
) -> io::Result<Server> {
    match Server::start(
        pairing.clone(),
        assets.clone(),
        bus.clone(),
        SocketAddr::from((ip, port)),
        tls.clone(),
    ) {
        Err(e) if e.kind() == io::ErrorKind::AddrInUse && port != 0 => {
            Server::start(pairing, assets, bus, SocketAddr::from((ip, 0)), tls)
        }
        other => other,
    }
}

/// Nombre de la PC para el nombre legible de la raíz (`Tlaku (<nombre>) <8 hex>`).
fn pc_name() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            let out = std::process::Command::new("hostname").output().ok()?;
            let name = String::from_utf8(out.stdout).ok()?.trim().to_string();
            (!name.is_empty()).then_some(name)
        })
        .unwrap_or_else(|| "PC".into())
}

fn tls_error(e: impl std::fmt::Display) -> String {
    tr!("desktop.design_remote.tls_failed", err = e)
}

/// Carga o crea la raíz y arma lo que el servidor necesita para HTTPS: la hoja para estas IP y su
/// renovación. Si algo falla devuelve el texto para el diálogo; **no hay vuelta a HTTP**.
fn prepare_tls(
    dir: Option<&Path>,
    addrs: &[LocalAddr],
    ip: Ipv4Addr,
) -> Result<(TlsConfig, TlsInfo, bool), String> {
    let dir = dir.ok_or_else(|| tr!("desktop.design_remote.tls_no_dir"))?;
    let now = OffsetDateTime::now_utc();
    let loaded = RootStore::new(dir)
        .load_or_create(&pc_name(), now)
        .map_err(tls_error)?;
    let regenerated = matches!(loaded.origin, RootOrigin::Replaced);
    let root = Arc::new(loaded.root);
    let leaf = first_leaf(&root, addrs, ip, now).map_err(tls_error)?;
    let resolver = LeafResolver::new(leaf).map_err(tls_error)?;
    let renewer = Renewer::start(
        resolver.clone(),
        root.clone(),
        ip,
        RENEW_CHECK_EVERY,
        net::local_addrs,
    )
    .map_err(tls_error)?;
    let trusted = Arc::new(TrustedOnce::load(dir));
    let config = TlsConfig::new(resolver).with_trusted(trusted.clone());
    let info = TlsInfo {
        fingerprint: root.fingerprint_hex(),
        not_after_ms: root.not_after().map(|t| t.unix_timestamp() * 1000),
        root_der: root.cert_der().to_vec(),
        rejects: config.rejects.clone(),
        trusted,
        _renewer: renewer,
    };
    Ok((config, info, regenerated))
}

impl DesignRemoteState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Estado actual para la interfaz de la PC.
    pub fn status(&self, addrs: Vec<LocalAddr>) -> DesignStatus {
        let now = Instant::now();
        let mut g = self.lock();
        // El puerto de instalación se cierra solo al vencer: se suelta lo que ya terminó.
        if let Some(r) = g.running.as_mut()
            && r.setup.as_ref().is_some_and(|s| !s.is_open())
        {
            r.setup = None;
        }
        match &g.running {
            Some(r) => {
                let sessions = r.pairing.views(now);
                let remaining = r.pairing.code_remaining(now);
                let scheme = if r.tls.is_some() { "https" } else { "http" };
                let pair_url = remaining
                    .and(r.code.as_ref())
                    .map(|c| format!("{scheme}://{}:{}/#pair={c}", r.ip, r.port));
                let setup = r.setup.as_ref();
                let setup_url = setup.map(|s| format!("http://{}/setup", s.addr()));
                DesignStatus {
                    running: true,
                    port: r.port,
                    ip: Some(r.ip.to_string()),
                    url: Some(format!("{scheme}://{}:{}/", r.ip, r.port)),
                    qr_svg: pair_url
                        .as_deref()
                        .and_then(|u| crate::remote::qr_svg(u).ok()),
                    pair_url,
                    code_expires_in_s: remaining,
                    editor: sessions.iter().find(|s| s.editor && s.connected).cloned(),
                    sessions,
                    error: None,
                    addrs,
                    tls: r.tls.is_some(),
                    root_fingerprint: r.tls.as_ref().map(|t| t.fingerprint.clone()),
                    root_not_after: r.tls.as_ref().and_then(|t| t.not_after_ms),
                    root_regenerated: r.tls.is_some() && g.root_regenerated,
                    setup_qr_svg: setup_url
                        .as_deref()
                        .and_then(|u| crate::remote::qr_svg(u).ok()),
                    setup_url,
                    setup_expires_in_s: setup
                        .and_then(SetupServer::remaining)
                        .map(|d| d.as_secs_f64().ceil() as u64),
                    tls_rejects: r
                        .tls
                        .as_ref()
                        .map_or(0, |t| u32::try_from(t.rejects.count()).unwrap_or(u32::MAX)),
                    tls_last_reject_ip: r
                        .tls
                        .as_ref()
                        .and_then(|t| t.rejects.last_peer())
                        .map(|ip| ip.to_string()),
                    tls_trusted_once: r.tls.as_ref().is_some_and(|t| t.trusted.get()),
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
                tls: g.tls_pref,
                root_fingerprint: None,
                root_not_after: None,
                root_regenerated: false,
                setup_url: None,
                setup_qr_svg: None,
                setup_expires_in_s: None,
                tls_rejects: 0,
                tls_last_reject_ip: None,
                tls_trusted_once: false,
            },
        }
    }

    /// Enciende, apaga o mueve el servidor. `addrs` son las direcciones locales del equipo (en las
    /// pruebas, las que se quiera). `tls_dir` es la carpeta de la raíz
    /// (`<app_local_data_dir>/design_remote/tls`); sin ella no se puede encender en HTTPS.
    ///
    /// Cambiar la IP **o el modo** reinicia el servidor y expulsa a todas las tablets.
    pub fn configure(
        &self,
        config: &DesignConfig,
        assets: Arc<dyn Assets>,
        link: Arc<dyn DocLink>,
        addrs: Vec<LocalAddr>,
        port: u16,
        tls_dir: Option<&Path>,
    ) -> DesignStatus {
        {
            let mut g = self.lock();
            g.tls_pref = config.tls;
            if !config.enabled {
                // Al apagar, todas las tablets quedan fuera: encender de nuevo pide emparejar otra vez.
                if let Some(r) = g.running.take() {
                    r.pairing.revoke_all();
                }
                g.error = None;
                g.root_regenerated = false;
                drop(g);
                return self.status(addrs);
            }
            if g.running
                .as_ref()
                .is_some_and(|r| r.requested_ip == config.ip && r.tls.is_some() == config.tls)
            {
                drop(g);
                return self.status(addrs);
            }
            if let Some(r) = g.running.take() {
                r.pairing.revoke_all();
            }
            g.error = None;
            g.root_regenerated = false;
        }
        let mut regenerated = false;
        let result = net::pick_addr(config.ip.as_deref(), &addrs).and_then(|ip| {
            let tls = if config.tls {
                let (cfg, info, new_root) = prepare_tls(tls_dir, &addrs, ip)?;
                regenerated = new_root;
                Some((cfg, info))
            } else {
                None
            };
            let pairing = Arc::new(Pairing::new());
            let bus = DocBus::new(link);
            let events = bus.events.clone();
            let server = start_server(
                pairing.clone(),
                assets,
                bus,
                ip,
                port,
                tls.as_ref().map(|(cfg, _)| cfg.clone()),
            )
            .map_err(|e| open_error(&e, ip))?;
            let (code, _) = pairing.new_code(Instant::now());
            Ok(Running {
                pairing,
                port: server.addr().port(),
                _server: server,
                ip,
                requested_ip: config.ip.clone(),
                tls: tls.map(|(_, info)| info),
                setup: None,
                code: Some(code),
                events,
            })
        });
        let mut g = self.lock();
        match result {
            Ok(r) => {
                g.running = Some(r);
                g.root_regenerated = regenerated;
            }
            Err(e) => g.error = Some(e),
        }
        drop(g);
        self.status(addrs)
    }

    /// «Regenerar certificado de confianza»: borra la raíz y crea otra, expulsa todas las sesiones y
    /// reinicia el servidor con la misma configuración. Las raíces viejas quedan inútiles: nadie más
    /// tiene su clave. Con el servidor apagado solo cambia la raíz. Si no se pudo crear la raíz nueva no
    /// se toca nada (el servidor sigue con la que tenía) y se devuelve el error.
    pub fn tls_regenerate(
        &self,
        assets: Arc<dyn Assets>,
        link: Arc<dyn DocLink>,
        addrs: Vec<LocalAddr>,
        port: u16,
        tls_dir: Option<&Path>,
    ) -> Result<DesignStatus, String> {
        let dir = tls_dir.ok_or_else(|| tr!("desktop.design_remote.tls_no_dir"))?;
        RootStore::new(dir)
            .regenerate(&pc_name(), OffsetDateTime::now_utc())
            .map_err(tls_error)?;
        // El servidor que corría tiene la raíz vieja en memoria: se apaga y se arma de nuevo.
        let previous = {
            let mut g = self.lock();
            let config = g.running.as_ref().map(|r| DesignConfig {
                enabled: true,
                ip: r.requested_ip.clone(),
                tls: r.tls.is_some(),
            });
            config.map(|c| (c, g.running.take()))
        };
        let Some((config, running)) = previous else {
            return Ok(self.status(addrs));
        };
        if let Some(r) = running {
            r.pairing.revoke_all();
            // Soltar el servidor espera a su hilo: se hace sin el candado del estado.
            drop(r);
        }
        let status = self.configure(&config, assets, link, addrs, port, tls_dir);
        // La raíz es nueva en HTTPS: las tablets deben instalarla.
        self.lock().root_regenerated = status.running && status.tls;
        Ok(self.status(status.addrs))
    }

    /// Abre el servidor de instalación del certificado (puerto 47804 o uno libre, en la IP del servidor
    /// principal) por 10 minutos. Si ya estaba abierto, lo reinicia con otros 10 minutos. Error si el servidor
    /// está apagado o en HTTP (no hay raíz que instalar).
    pub fn setup_open(&self, addrs: Vec<LocalAddr>) -> Result<DesignStatus, String> {
        self.setup_open_for(addrs, SETUP_PORT, SETUP_TTL)
    }

    /// [`Self::setup_open`] con puerto y duración a elegir (las pruebas usan un tiempo corto y el puerto 0).
    pub(crate) fn setup_open_for(
        &self,
        addrs: Vec<LocalAddr>,
        port: u16,
        ttl: Duration,
    ) -> Result<DesignStatus, String> {
        let (previous, info) = {
            let mut g = self.lock();
            let r = g
                .running
                .as_mut()
                .ok_or_else(|| tr!("desktop.design_remote.setup_needs_server"))?;
            let tls = r
                .tls
                .as_ref()
                .ok_or_else(|| tr!("desktop.design_remote.setup_needs_https"))?;
            let info = SetupInfo {
                der: tls.root_der.clone(),
                fingerprint: tls.fingerprint.clone(),
            };
            (r.setup.take(), info)
        };
        // Soltar el anterior espera a su hilo (sin el candado) y libera el puerto antes de volver a abrirlo.
        drop(previous);
        let mut g = self.lock();
        let Some(r) = g.running.as_mut() else {
            return Err(tr!("desktop.design_remote.setup_needs_server"));
        };
        let server = SetupServer::start(r.ip, port, info, ttl).map_err(|e| {
            tr!(
                "desktop.design_remote.setup_open_failed",
                ip = r.ip,
                err = e
            )
        })?;
        r.setup = Some(server);
        drop(g);
        Ok(self.status(addrs))
    }

    /// Cierra el servidor de instalación (si estaba abierto).
    pub fn setup_close(&self, addrs: Vec<LocalAddr>) -> DesignStatus {
        let previous = self.lock().running.as_mut().and_then(|r| r.setup.take());
        // Soltarlo espera a su hilo: sin el candado del estado.
        drop(previous);
        self.status(addrs)
    }

    /// Escribe el certificado raíz en DER en `dest` (elegido con el diálogo de guardar). Es el mismo que
    /// reparte el servidor de instalación; la clave nunca sale de su carpeta. Con el servidor apagado lee o
    /// crea la raíz de `tls_dir`.
    pub fn save_root(&self, dest: &Path, tls_dir: Option<&Path>) -> Result<(), String> {
        let running = self
            .lock()
            .running
            .as_ref()
            .and_then(|r| r.tls.as_ref().map(|t| t.root_der.clone()));
        let der = match running {
            Some(der) => der,
            None => {
                let dir = tls_dir.ok_or_else(|| tr!("desktop.design_remote.tls_no_dir"))?;
                RootStore::new(dir)
                    .load_or_create(&pc_name(), OffsetDateTime::now_utc())
                    .map_err(tls_error)?
                    .root
                    .cert_der()
                    .to_vec()
            }
        };
        std::fs::write(dest, der).map_err(|e| {
            tr!(
                "desktop.design_remote.save_root_failed",
                path = dest.display(),
                err = e
            )
        })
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

/// Carpeta de la raíz: `<app_local_data_dir>/design_remote/tls`. Local, **no** `app_data_dir` (en Windows el
/// Roaming se copia entre equipos).
fn tls_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|d| d.join("design_remote").join("tls"))
}

/// Enciende o apaga el servidor de diseño para tablets, o cambia su dirección o su modo (HTTPS o HTTP).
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
    let dir = tls_dir(&app);
    state.configure(
        &config,
        Arc::new(TauriAssets(app)),
        Arc::new(link),
        net::local_addrs(),
        DEFAULT_PORT,
        dir.as_deref(),
    )
}

/// «Regenerar certificado de confianza»: borra la raíz y crea otra, expulsa todas las sesiones y reinicia
/// el servidor. Las tablets deben instalar la raíz nueva.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_tls_regenerate(
    app: AppHandle,
    state: State<'_, DesignRemoteState>,
) -> Result<DesignStatus, String> {
    let link = TauriDocLink {
        app: app.clone(),
        pending: state.pending.clone(),
    };
    let dir = tls_dir(&app);
    state.tls_regenerate(
        Arc::new(TauriAssets(app)),
        Arc::new(link),
        net::local_addrs(),
        DEFAULT_PORT,
        dir.as_deref(),
    )
}

/// Abre el panel «Instalar certificado»: levanta el servidor HTTP temporal (puerto 47804 o uno libre,
/// 10 minutos) que reparte la raíz a la tablet. Falla si el servidor está apagado o en modo HTTP.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_setup_open(
    state: State<'_, DesignRemoteState>,
) -> Result<DesignStatus, String> {
    state.setup_open(net::local_addrs())
}

/// Cierra el servidor de instalación (también se cierra solo a los 10 minutos y al apagar el servidor).
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_setup_close(state: State<'_, DesignRemoteState>) -> DesignStatus {
    state.setup_close(net::local_addrs())
}

/// Guarda el certificado raíz (DER, sin la clave) en la ruta elegida con el diálogo de guardar. Nombre
/// sugerido: `tlaku-root-<8 hex de la huella>.cer`.
#[tauri::command(rename_all = "snake_case")]
pub fn design_remote_save_root(
    app: AppHandle,
    state: State<'_, DesignRemoteState>,
    path: String,
) -> Result<(), String> {
    state.save_root(Path::new(&path), tls_dir(&app).as_deref())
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
