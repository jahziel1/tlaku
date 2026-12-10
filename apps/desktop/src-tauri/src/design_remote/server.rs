//! Servidor de la tablet de diseño: sirve la interfaz y atiende el WebSocket de edición.
//!
//! # Seguridad (el diseño completo está en `docs/diseno-tablet-t2.md`)
//!
//! - Escucha en **una** dirección privada de la red local, nunca en `0.0.0.0` (ver `remote::net`).
//!   Cada petición se rechaza si el par no es una dirección local o si `Host` no es una IP (defensa
//!   contra el "DNS rebinding"); si el navegador manda `Origin`, debe ser este mismo servidor.
//! - La interfaz (archivos estáticos) se sirve sin autenticar: es el mismo código de la app, sin
//!   datos del usuario. Todo lo demás exige una sesión de diseño, que se obtiene canjeando el
//!   código de un solo uso del QR (`POST /design/pair`).
//! - Por el WebSocket (`GET /design/ws`; la sesión y el candado se resuelven dentro del canal, ver
//!   [`ws`]) **solo** pasan los comandos de la lista blanca de
//!   [`super::dispatch`]; cualquier otro se rechaza con `forbidden`. Y solo una sesión a la vez
//!   puede editar (candado, ver [`super::pairing`]).
//! - El documento viaja por mensajes aparte (`get_document`, `apply_document`, evento `document`;
//!   ver [`super::docsync`]): sin rutas del disco y solo sobre la pestaña que la tablet cargó.
//! - Respuestas con `Cache-Control: no-store` (salvo los archivos con huella), `nosniff`, sin
//!   `Referer`, sin ningún encabezado CORS y con una política de contenido que solo deja ejecutar
//!   el código de la propia interfaz y conectar con este mismo servidor.
//! - **HTTPS (T3-2):** con un [`TlsConfig`] el servidor habla TLS (`axum-server` con `rustls`, solo
//!   ALPN `http/1.1`); el origen debe ser `https://<host>`, la CSP conecta por `wss://` y la cookie
//!   lleva `Secure` y el prefijo `__Host-`. Sin él, todo queda como en T2 (HTTP). No hay vuelta
//!   silenciosa de un modo al otro: quien arma el servidor decide y el resultado es uno solo.

use super::dispatch::{CmdError, dispatch};
use super::docsync::{self, Conn, DocLink};
use super::pairing::{EditorBusy, EditorTicket, PairError, Pairing, SessionInfo};
use super::tls::serve::TlsConfig;
use super::tls::store::TrustedOnce;
use crate::remote::auth::friendly_agent;
use crate::remote::net::is_local_peer;
use crate::remote::server::{header_str, host_is_ip};
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use serde_json::{Value, json};
use std::io;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tlaku_i18n::tr;
use tokio::sync::{broadcast, mpsc, oneshot};

/// Versión del protocolo del WebSocket.
pub const PROTOCOL: u32 = 1;
/// Nombre de la cookie de sesión de diseño en HTTP.
pub const COOKIE: &str = "tlaku_design";
/// En HTTPS la cookie lleva el prefijo `__Host-`: el navegador la acepta solo con `Secure`, `Path=/` y
/// sin `Domain`, y ningún otro origen del mismo equipo puede pisarla.
pub const COOKIE_TLS: &str = "__Host-tlaku_design";
/// Identificador de compilación que ve la tablet en el `hello`: versión y commit corto (`0.1.4-ab12cd3`).
/// Es la misma fórmula de `apps/desktop/scripts/gen-sw.mjs` (`buildId`), que la interfaz usa como
/// `__TLAKU_BUILD__`; el commit lo pone `build.rs`.
pub const BUILD: &str = concat!(env!("CARGO_PKG_VERSION"), "-", env!("TLAKU_GIT_COMMIT"));
/// Tamaño máximo de un mensaje del cliente: un documento grande cabe, un abuso no.
pub const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// Comandos en curso a la vez por conexión.
pub const MAX_INFLIGHT: usize = 4;
/// Cada cuánto el servidor manda un ping y renueva la sesión.
const HEARTBEAT: Duration = Duration::from_secs(10);
/// Una conexión que no da señales de vida (ni mensajes ni pongs) en este tiempo se cierra.
const SILENCE: Duration = Duration::from_secs(45);
/// Tamaño máximo del cuerpo de `POST /design/pair`.
const MAX_PAIR_BODY: usize = 1024;

/// Un archivo de la interfaz.
pub struct Asset {
    pub bytes: Vec<u8>,
    pub mime: String,
}

/// De dónde salen los archivos de la interfaz (los embebidos en la app; en pruebas, un doble).
pub trait Assets: Send + Sync {
    /// El archivo en `path` (sin barra inicial, `index.html` para la raíz).
    fn get(&self, path: &str) -> Option<Asset>;
}

/// Lo que el servidor necesita de la ventana de la computadora: pedirle el documento y avisar a las
/// tablets cuando cambia.
#[derive(Clone)]
pub struct DocBus {
    /// Cómo se le pide el documento a la ventana (en pruebas, un doble).
    pub link: Arc<dyn DocLink>,
    /// Eventos `document` hacia las tablets conectadas.
    pub events: broadcast::Sender<Value>,
}

impl DocBus {
    pub fn new(link: Arc<dyn DocLink>) -> Self {
        Self {
            link,
            events: broadcast::channel(64).0,
        }
    }
}

pub(crate) struct Shared {
    pub pairing: Arc<Pairing>,
    pub assets: Arc<dyn Assets>,
    pub bus: DocBus,
    /// ¿Se sirve por HTTPS? Cambia el origen válido, la CSP y la cookie.
    pub tls: bool,
    /// En HTTPS: se marca cuando una tablet emparejada abre el canal (T3-3).
    pub trusted: Option<Arc<TrustedOnce>>,
}

/// Nombre de la cookie según el modo.
fn cookie_name(tls: bool) -> &'static str {
    if tls { COOKIE_TLS } else { COOKIE }
}

/// Si el navegador manda `Origin`, debe ser este mismo servidor **y con el esquema del modo** (en HTTPS
/// solo `https://<host>`: un origen `http://` del mismo host es otro origen y se rechaza).
fn origin_matches(h: &HeaderMap, tls: bool) -> bool {
    let Some(origin) = header_str(h, header::ORIGIN) else {
        return true;
    };
    let Some(host) = header_str(h, header::HOST) else {
        return false;
    };
    let scheme = if tls { "https://" } else { "http://" };
    origin.strip_prefix(scheme).is_some_and(|o| o == host)
}

type SharedRef = Arc<Shared>;

// ---------------------------------------------------------------------------
// Respuestas y filtros
// ---------------------------------------------------------------------------

pub(super) fn json_response(status: StatusCode, value: Value) -> Response {
    let mut r = Response::new(Body::from(value.to_string()));
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    r
}

pub(super) fn fail(status: StatusCode, code: &str, message: &str) -> Response {
    json_response(
        status,
        json!({ "ok": false, "code": code, "message": message }),
    )
}

/// Valor de la cookie de sesión de diseño, si viene (con el nombre del modo).
fn session_cookie(h: &HeaderMap, tls: bool) -> Option<String> {
    let raw = header_str(h, header::COOKIE)?;
    let wanted = cookie_name(tls);
    raw.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == wanted).then(|| value.trim().to_string())
    })
}

/// Primer filtro: par local, `Host` válido, origen propio y, en las acciones, la marca de la página.
async fn gate(
    State(sh): State<SharedRef>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    if !is_local_peer(peer.ip()) {
        return fail(
            StatusCode::FORBIDDEN,
            "not_local",
            &tr!("desktop.remote.only_local"),
        );
    }
    let h = req.headers();
    if !host_is_ip(h) {
        return fail(
            StatusCode::BAD_REQUEST,
            "bad_host",
            &tr!("desktop.remote.use_ip"),
        );
    }
    let marked = h.contains_key("x-requested-with");
    let is_read = req.method() == Method::GET || req.method() == Method::HEAD;
    if !origin_matches(h, sh.tls) || (!is_read && !marked) {
        return fail(
            StatusCode::FORBIDDEN,
            "bad_origin",
            &tr!("desktop.remote.request_not_allowed"),
        );
    }
    next.run(req).await
}

/// Encabezados de seguridad en todas las respuestas.
async fn harden(State(sh): State<SharedRef>, req: Request, next: Next) -> Response {
    // `Host` ya está validado como IP por `gate` (corre antes); aquí solo se copia.
    let host = header_str(req.headers(), header::HOST).map(str::to_owned);
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    // `ws://<host>` (o `wss://` en HTTPS) va explícito: no todos los navegadores toman `'self'` para WebSocket.
    let scheme = if sh.tls { "wss" } else { "ws" };
    let ws = host
        .as_deref()
        .map_or(String::new(), |h| format!(" {scheme}://{h}"));
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'{ws}; \
         worker-src 'self' blob:; manifest-src 'self'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'none'"
    );
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    r
}

// ---------------------------------------------------------------------------
// Interfaz (archivos estáticos)
// ---------------------------------------------------------------------------

/// Un segmento de ruta de archivo permitido: letras, números y `._@-`, sin ser `.` ni `..`.
fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'-'))
}

/// Tipo de contenido del archivo. Dos se fijan por nombre porque los navegadores los exigen exactos: el
/// manifiesto (`application/manifest+json`) y el service worker (`text/javascript`).
fn mime_for(key: &str, given: &str) -> String {
    if key.ends_with(".webmanifest") {
        "application/manifest+json".into()
    } else if key == "sw.js" {
        "text/javascript".into()
    } else {
        given.to_string()
    }
}

fn serve_asset(sh: &Shared, path: &str) -> Response {
    let clean = path.trim_start_matches('/');
    let key = if clean.is_empty() {
        "index.html"
    } else {
        clean
    };
    if !key.split('/').all(safe_segment) {
        return fail(
            StatusCode::NOT_FOUND,
            "not_found",
            &tr!("desktop.remote.not_found"),
        );
    }
    let has_ext = key.rsplit('/').next().is_some_and(|f| f.contains('.'));
    let found = sh.assets.get(key).filter(|a| {
        // El motor de archivos de Tauri cae en `index.html` para rutas que no existen: un script
        // o una fuente que falta no debe responder con la página. Se reconoce porque devuelve los
        // mismos bytes que `index.html`. El tipo no sirve para saberlo (visto en la app compilada):
        // Tauri lo adivina por la ruta pedida (`text/javascript` para un `.js` que falta) y da
        // `text/html` a extensiones que no conoce, como `.webmanifest`. `diag.html` (T3-6) es la otra
        // página real; las rutas sin extensión son de la app y sí reciben la página.
        if matches!(key, "index.html" | "diag.html") || !has_ext {
            return true;
        }
        sh.assets
            .get("index.html")
            .is_none_or(|index| index.bytes != a.bytes)
    });
    match found {
        Some(a) => {
            let mut r = Response::new(Body::from(a.bytes));
            if let Ok(v) = HeaderValue::from_str(&mime_for(key, &a.mime)) {
                r.headers_mut().insert(header::CONTENT_TYPE, v);
            }
            // Los archivos de `assets/` llevan huella en el nombre: pueden guardarse.
            if key.starts_with("assets/") {
                r.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, max-age=86400"),
                );
            } else if key == "sw.js" {
                // El navegador revisa el service worker en cada carga: que nunca salga de una caché vieja.
                r.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            }
            r
        }
        None => fail(
            StatusCode::NOT_FOUND,
            "not_found",
            &tr!("desktop.remote.not_found"),
        ),
    }
}

async fn root(State(sh): State<SharedRef>) -> Response {
    serve_asset(&sh, "")
}

async fn file(State(sh): State<SharedRef>, Path(path): Path<String>) -> Response {
    serve_asset(&sh, &path)
}

async fn not_found() -> Response {
    fail(
        StatusCode::NOT_FOUND,
        "not_found",
        &tr!("desktop.remote.not_found"),
    )
}

// ---------------------------------------------------------------------------
// Emparejamiento
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
struct PairBody {
    code: String,
}

/// `POST /design/pair`: cambia el código de un solo uso del QR por una cookie de sesión.
async fn pair(
    State(sh): State<SharedRef>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(parsed) = serde_json::from_slice::<PairBody>(&body) else {
        return fail(
            StatusCode::BAD_REQUEST,
            "bad_request",
            &tr!("desktop.design_remote.missing_code"),
        );
    };
    let agent: String = header_str(&headers, header::USER_AGENT)
        .unwrap_or("")
        .chars()
        .take(300)
        .collect();
    match sh.pairing.redeem(
        peer.ip(),
        &friendly_agent(&agent),
        &parsed.code,
        Instant::now(),
    ) {
        Ok(grant) => {
            let mut r = json_response(
                StatusCode::OK,
                json!({ "ok": true, "protocol": PROTOCOL, "session": grant.id }),
            );
            // En HTTPS: `Secure` y prefijo `__Host-` (exige `Path=/` y ningún `Domain`).
            let secure = if sh.tls { "; Secure" } else { "" };
            let value = format!(
                "{}={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=43200{secure}",
                cookie_name(sh.tls),
                grant.secret
            );
            if let Ok(v) = HeaderValue::from_str(&value) {
                r.headers_mut().insert(header::SET_COOKIE, v);
            }
            r
        }
        Err(PairError::BadCode) => fail(
            StatusCode::UNAUTHORIZED,
            "bad_code",
            &tr!("desktop.design_remote.bad_code"),
        ),
        Err(PairError::Locked { retry_after_s }) => {
            let mut r = fail(
                StatusCode::TOO_MANY_REQUESTS,
                "locked",
                &tr!("desktop.remote.locked"),
            );
            if let Ok(v) = HeaderValue::from_str(&retry_after_s.to_string()) {
                r.headers_mut().insert(header::RETRY_AFTER, v);
            }
            r
        }
    }
}

// ---------------------------------------------------------------------------
// WebSocket de edición
// ---------------------------------------------------------------------------

/// Suelta el candado de editor (con gracia) al terminar la conexión, pase lo que pase. Si el
/// cliente se va antes de completar el "upgrade", el cierre que lo contiene se descarta y esto
/// también se ejecuta.
struct EditorGuard {
    pairing: Arc<Pairing>,
    conn: u64,
}

impl Drop for EditorGuard {
    fn drop(&mut self) {
        self.pairing.release_editor(self.conn, Instant::now());
    }
}

/// `GET /design/ws`: la sesión de edición. El navegador no puede leer el estado HTTP de un
/// "upgrade" fallido, así que la autenticación y el candado se resuelven **dentro** del canal: el
/// primer mensaje es `hello` (entró), `unauthorized` o `busy` (con quién edita), y en los dos
/// últimos el servidor cierra enseguida con el código 4401 o 4409.
async fn ws(
    State(sh): State<SharedRef>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let cookie = session_cookie(&headers, sh.tls);
    upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| enter(sh, cookie, socket))
}

/// Códigos de cierre propios del protocolo (rango 4000 a 4999).
const CLOSE_UNAUTHORIZED: u16 = 4401;
const CLOSE_BUSY: u16 = 4409;

async fn refuse(mut socket: WebSocket, event: Value, code: u16) {
    let reason = event["event"].as_str().unwrap_or("").to_string();
    let _ = socket.send(text(&event)).await;
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await;
}

/// Autentica la sesión, pide el candado de editor y, si todo va bien, atiende el canal.
async fn enter(sh: SharedRef, cookie: Option<String>, socket: WebSocket) {
    let now = Instant::now();
    let Some(session) = cookie.and_then(|c| sh.pairing.authenticate(&c, now)) else {
        let event = json!({
            "event": "unauthorized",
            "message": tr!("desktop.design_remote.unauthorized"),
        });
        return refuse(socket, event, CLOSE_UNAUTHORIZED).await;
    };
    // Una tablet con sesión pudo hablar TLS con nuestra raíz: ya confía en ella.
    if let Some(t) = &sh.trusted {
        t.mark();
    }
    let ticket = match sh.pairing.acquire_editor(&session.id, now) {
        Ok(t) => t,
        Err(EditorBusy::Held { holder }) => {
            let event = json!({
                "event": "busy",
                "holder": holder,
                "message": tr!(
                    "desktop.design_remote.busy",
                    who = if holder.is_empty() { "?" } else { &holder }
                ),
            });
            return refuse(socket, event, CLOSE_BUSY).await;
        }
    };
    let guard = EditorGuard {
        pairing: sh.pairing.clone(),
        conn: ticket.conn,
    };
    run_socket(sh, session, ticket, guard, socket).await;
}

fn text(v: &Value) -> Message {
    Message::Text(v.to_string().into())
}

/// Decrementa los comandos en curso al terminar su tarea.
struct Inflight(Arc<AtomicUsize>);

impl Drop for Inflight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Respuesta a un mensaje: `{id, ok, result}` o `{id, ok: false, error}`.
fn reply(id: &Value, out: Result<Value, CmdError>) -> Value {
    match out {
        Ok(result) => json!({ "id": id, "ok": true, "result": result }),
        Err(e) => {
            let mut error = json!({ "code": e.code, "message": e.message });
            if let Some(data) = e.data {
                error["data"] = data;
            }
            json!({ "id": id, "ok": false, "error": error })
        }
    }
}

fn error_reply(id: &Value, code: &str, message: &str) -> Value {
    json!({ "id": id, "ok": false, "error": { "code": code, "message": message } })
}

async fn run_socket(
    sh: SharedRef,
    session: SessionInfo,
    ticket: EditorTicket,
    _guard: EditorGuard,
    mut socket: WebSocket,
) {
    // Se suscribe **antes** del hola: quien vea el hola y expulse enseguida no se nos escapa.
    let mut changed = sh.pairing.subscribe();
    let mut events = sh.bus.events.subscribe();
    let conn = Arc::new(Conn::new(sh.bus.link.clone()));
    if !sh.pairing.is_current(&session.id, ticket.conn) {
        return;
    }
    let hello = json!({
        "event": "hello",
        "protocol": PROTOCOL,
        "app_version": env!("CARGO_PKG_VERSION"),
        // Versión y commit de esta compilación: la tablet los compara con los de su service worker.
        "build": BUILD,
        "session": session.id,
    });
    if socket.send(text(&hello)).await.is_err() {
        return;
    }
    let (tx, mut done) = mpsc::unbounded_channel::<Value>();
    let inflight = Arc::new(AtomicUsize::new(0));
    let mut beat = tokio::time::interval(HEARTBEAT);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_heard = Instant::now();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                last_heard = Instant::now();
                match msg {
                    Message::Text(t) => {
                        handle_text(&t, &tx, &inflight, &conn);
                    }
                    Message::Binary(_) => {
                        let e = tlaku_i18n::with_locale(conn.locale(), || {
                            error_reply(&Value::Null, "bad_request", &tr!("desktop.design_remote.text_only"))
                        });
                        let _ = tx.send(e);
                    }
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => {}
                }
            }
            Some(v) = done.recv() => {
                if socket.send(text(&v)).await.is_err() {
                    break;
                }
            }
            event = events.recv() => {
                match event {
                    // Solo lo que pasa en la pestaña que esta tablet cargó.
                    Ok(v) => {
                        let mine = conn.bound();
                        if mine.is_some() && v["tab_id"].as_str() == mine.as_deref()
                            && socket.send(text(&v)).await.is_err()
                        {
                            break;
                        }
                    }
                    // Si se perdieron avisos, el siguiente (o la próxima lectura) pone al día.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = changed.changed() => {
                if !sh.pairing.is_current(&session.id, ticket.conn) {
                    let bye = json!({ "event": "closed", "reason": "revoked" });
                    let _ = socket.send(text(&bye)).await;
                    break;
                }
            }
            _ = beat.tick() => {
                if last_heard.elapsed() > SILENCE {
                    break;
                }
                sh.pairing.touch(&session.id, Instant::now());
                if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
            }
        }
    }
}

/// Atiende un mensaje de texto: lo valida y lanza el comando en una tarea (el WebSocket sigue
/// atendiendo mientras se calcula).
pub(super) fn handle_text(
    raw: &str,
    tx: &mpsc::UnboundedSender<Value>,
    inflight: &Arc<AtomicUsize>,
    conn: &Arc<Conn>,
) {
    // Los textos de error salen en el idioma de la tablet.
    tlaku_i18n::with_locale(conn.locale(), || handle_text_in(raw, tx, inflight, conn));
}

fn handle_text_in(
    raw: &str,
    tx: &mpsc::UnboundedSender<Value>,
    inflight: &Arc<AtomicUsize>,
    conn: &Arc<Conn>,
) {
    let Ok(msg) = serde_json::from_str::<Value>(raw) else {
        let _ = tx.send(error_reply(
            &Value::Null,
            "bad_request",
            &tr!("desktop.design_remote.bad_json"),
        ));
        return;
    };
    // El saludo de la tablet (`{"event":"hello","lang":"en"}`): no lleva `id` y no tiene respuesta.
    if msg.get("event").and_then(Value::as_str) == Some("hello") {
        conn.greet(&msg);
        return;
    }
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    if !(id.is_u64() || id.is_string()) {
        let _ = tx.send(error_reply(
            &Value::Null,
            "bad_request",
            &tr!("desktop.design_remote.bad_id"),
        ));
        return;
    }
    let Some(cmd) = msg.get("cmd").and_then(Value::as_str).map(str::to_owned) else {
        let _ = tx.send(error_reply(
            &id,
            "bad_request",
            &tr!("desktop.design_remote.missing_cmd"),
        ));
        return;
    };
    // La lista blanca se aplica antes de ocupar un cupo: lo prohibido responde siempre. Los mensajes
    // del documento (`get_document`, `apply_document`) no son comandos: los atiende `docsync`.
    let sync = docsync::is_sync_cmd(&cmd);
    if !sync && !super::dispatch::is_allowed(&cmd) {
        let _ = tx.send(reply(&id, Err(CmdError::forbidden(&cmd))));
        return;
    }
    if inflight.fetch_add(1, Ordering::SeqCst) >= MAX_INFLIGHT {
        inflight.fetch_sub(1, Ordering::SeqCst);
        let _ = tx.send(error_reply(
            &id,
            "too_many_requests",
            &tr!("desktop.design_remote.too_many"),
        ));
        return;
    }
    let slot = Inflight(inflight.clone());
    let args = msg.get("args").cloned().unwrap_or(Value::Null);
    let tx = tx.clone();
    let conn = conn.clone();
    let locale = conn.locale();
    tokio::spawn(docsync::in_locale(locale, async move {
        let _slot = slot;
        let out = if sync {
            docsync::handle(&conn, &cmd, args).await
        } else {
            dispatch(&cmd, args).await
        };
        let _ = tx.send(reply(&id, out));
    }));
}

// ---------------------------------------------------------------------------
// Servidor
// ---------------------------------------------------------------------------

fn router(sh: SharedRef) -> Router {
    Router::new()
        .route("/", get(root))
        .route(
            "/design/pair",
            post(pair).layer(DefaultBodyLimit::max(MAX_PAIR_BODY)),
        )
        .route("/design/ws", get(ws))
        .route("/design/{*rest}", get(not_found).post(not_found))
        .route("/{*path}", get(file))
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(sh.clone(), gate))
        .layer(middleware::from_fn_with_state(sh.clone(), harden))
        .with_state(sh)
}

/// Servidor en marcha. Soltarlo lo detiene, corta las conexiones y libera el puerto.
pub struct Server {
    addr: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Escucha en `addr` (puerto 0 = uno libre, para las pruebas). El error de abrir el puerto se
    /// devuelve aquí, no en el hilo. Con `tls` habla HTTPS; sin él, HTTP.
    pub fn start(
        pairing: Arc<Pairing>,
        assets: Arc<dyn Assets>,
        bus: DocBus,
        addr: SocketAddr,
        tls: Option<TlsConfig>,
    ) -> io::Result<Self> {
        // La configuración de `rustls` se arma antes de abrir el puerto: si falla, no queda nada abierto.
        let tls = tls
            .map(|t| {
                t.server_config()
                    .map(|cfg| (t, cfg))
                    .map_err(|e| io::Error::other(e.to_string()))
            })
            .transpose()?;
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let (stop, stopped) = oneshot::channel::<()>();
        let shared: SharedRef = Arc::new(Shared {
            pairing,
            assets,
            bus,
            tls: tls.is_some(),
            trusted: tls.as_ref().map(|(t, _)| t.trusted.clone()),
        });
        let thread = thread::Builder::new()
            .name("tlaku-design-remote".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let app = router(shared).into_make_service_with_connect_info::<SocketAddr>();
                    match tls {
                        Some((tls, cfg)) => {
                            let config = axum_server::tls_rustls::RustlsConfig::from_config(cfg);
                            let Ok(server) =
                                axum_server::tls_rustls::from_tcp_rustls(listener, config)
                            else {
                                return;
                            };
                            let rejects = tls.rejects.clone();
                            let server = server.accept_error_handler(move |peer, e| {
                                rejects.note(peer.map(SocketAddr::ip), e);
                            });
                            tokio::select! {
                                _ = server.serve(app) => {}
                                _ = stopped => {}
                            }
                        }
                        None => {
                            let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                                return;
                            };
                            tokio::select! {
                                _ = axum::serve(listener, app) => {}
                                _ = stopped => {}
                            }
                        }
                    }
                });
                // Al soltar el motor se cancelan las conexiones que sigan abiertas.
                drop(rt);
            })?;
        Ok(Self {
            addr,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn only_plain_file_names_are_served() {
        for ok in [
            "index.html",
            "assets",
            "index-Ab_1.js",
            "a@2x.png",
            "favicon.svg",
            "manifest.webmanifest",
            "sw.js",
            "icons",
            "icon-192.png",
            "apple-touch-icon.png",
        ] {
            assert!(safe_segment(ok), "{ok}");
        }
        for bad in [
            "", ".", "..", "a b", "a%2e", "a\\b", "a:b", "a\0", "é", "a/b",
        ] {
            assert!(!safe_segment(bad), "{bad:?}");
        }
    }

    #[test]
    fn cookie_parsing() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; tlaku_design=abc123; tlaku_session=zzz"),
        );
        assert_eq!(session_cookie(&h, false).as_deref(), Some("abc123"));
        // En HTTPS la cookie sin prefijo no vale: solo la `__Host-`.
        assert_eq!(session_cookie(&h, true), None);
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("x=1; __Host-tlaku_design=abc123"),
        );
        assert_eq!(session_cookie(&h, true).as_deref(), Some("abc123"));
        assert_eq!(session_cookie(&h, false), None);
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("tlaku_session=zzz"),
        );
        assert_eq!(session_cookie(&h, false), None);
    }
}
