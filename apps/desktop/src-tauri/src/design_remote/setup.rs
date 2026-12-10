//! Instalar el certificado en la tablet (fase T3-3): un servidor HTTP **aparte y temporal**.
//!
//! El servidor de diseño habla HTTPS con una raíz propia de la instalación; la tablet debe confiar en ella
//! una vez. Como no puede abrir `https://` sin confiar, la raíz (pública: sin su clave) se reparte por un
//! puerto HTTP que solo vive mientras el panel «Instalar certificado» está abierto, máximo 10 minutos.
//! Diseño y riesgos: `docs/diseno-tablet-t3.md`, secciones 4.4, 4.5 y 5.
//!
//! - `/setup`: página estática bilingüe (es/en según `Accept-Language`; en por omisión), **sin JavaScript**,
//!   con los pasos para iPad o Android según el `User-Agent`, la huella y los enlaces de descarga.
//! - `/tlaku.mobileconfig`: perfil de iOS sin firmar con la raíz (`com.apple.security.root`).
//! - `/tlaku-root.cer`: la raíz en DER para Android.
//!
//! Mismos filtros de red que el servidor principal (par local y `Host` IP; reutiliza `is_local_peer` y
//! `host_is_ip`), solo `GET` y `HEAD`, sin cookies y con una CSP estricta. Cualquier otra ruta da 404.
//!
//! Los textos de `/setup` son constantes bilingües de este archivo ([`TEXTS_ES`] y [`TEXTS_EN`]) y no
//! entradas de `crates/tlaku-i18n`: son páginas enteras con marcado, que el catálogo de una línea por clave no
//! sirve bien. Los mensajes cortos (errores, 404) sí usan `tr!`, como el resto de `design_remote`.

use super::server::fail;
use crate::remote::net::is_local_peer;
use crate::remote::server::{header_str, host_is_ip};
use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::get;
use base64::Engine;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tlaku_i18n::tr;
use tokio::sync::oneshot;

/// Puerto de preferencia del servidor de instalación (si está ocupado se usa uno libre).
pub const SETUP_PORT: u16 = 47804;
/// Cuánto vive como máximo.
pub const SETUP_TTL: Duration = Duration::from_secs(600);

/// CSP de las tres rutas: nada se carga ni se ejecuta; solo estilos en la propia página.
const CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; \
                   form-action 'none'; frame-ancestors 'none'";

/// Lo que el servidor de instalación reparte: la raíz **sin su clave** y su huella.
#[derive(Clone)]
pub struct SetupInfo {
    /// Certificado raíz en DER.
    pub der: Vec<u8>,
    /// Huella SHA-256 con el formato `AB:CD:…`.
    pub fingerprint: String,
}

struct SetupShared {
    info: SetupInfo,
    /// Los 8 primeros caracteres hexadecimales de la huella, en minúsculas (nombre del archivo).
    short: String,
    /// Identificadores del perfil de iOS: aleatorios por servidor, sin relación con el usuario ni la red.
    uuid_profile: String,
    uuid_payload: String,
}

/// Los 8 primeros caracteres hexadecimales de una huella `AB:CD:…`, en minúsculas.
pub fn short_fingerprint(fingerprint: &str) -> String {
    fingerprint
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Nombre sugerido del archivo de la raíz (`tlaku-root-<8 hex>.cer`).
pub fn root_file_name(fingerprint: &str) -> String {
    format!("tlaku-root-{}.cer", short_fingerprint(fingerprint))
}

// ---------------------------------------------------------------------------
// Textos de /setup
// ---------------------------------------------------------------------------

/// Todos los textos de la página en un idioma.
struct Texts {
    lang: &'static str,
    title: &'static str,
    intro: &'static str,
    fingerprint_label: &'static str,
    fingerprint_note: &'static str,
    ios_title: &'static str,
    ios_steps: [&'static str; 4],
    ios_button: &'static str,
    ios_note: &'static str,
    android_title: &'static str,
    android_steps: [&'static str; 4],
    android_button: &'static str,
    android_note: &'static str,
    plain_http: &'static str,
    next: &'static str,
}

impl Texts {
    /// Todos los textos, para comprobar que los dos idiomas no sean iguales.
    #[cfg(test)]
    fn all(&self) -> Vec<&'static str> {
        let mut v = vec![
            self.title,
            self.intro,
            self.fingerprint_label,
            self.fingerprint_note,
            self.ios_title,
            self.ios_button,
            self.ios_note,
            self.android_title,
            self.android_button,
            self.android_note,
            self.plain_http,
            self.next,
        ];
        v.extend(self.ios_steps);
        v.extend(self.android_steps);
        v
    }
}

const TEXTS_ES: Texts = Texts {
    lang: "es",
    title: "Instalar el certificado de Tlaku",
    intro: "Tu tablet debe confiar una vez en el certificado de Tlaku para abrir el diseño de forma cifrada. \
            El archivo es público: no lleva ninguna clave privada.",
    fingerprint_label: "Huella SHA-256 del certificado",
    fingerprint_note: "Compárala con la que muestra Tlaku en la computadora y con la que enseña la tablet \
                       antes de confiar. Si no coinciden, no lo instales.",
    ios_title: "iPad o iPhone (iPadOS o iOS 16.4 o posterior)",
    ios_steps: [
        "Abre esta página en Safari.",
        "Toca «Descargar perfil» y luego «Permitir».",
        "Ve a Ajustes, toca «Perfil descargado» y elige Instalar. Pedirá el código del iPad y marcará el \
         perfil como «No firmado» en rojo: es normal, lo generó tu computadora. Tienes 8 minutos desde la descarga.",
        "Ve a Ajustes > General > Información > Ajustes de confianza de certificados y activa «Tlaku (…)».",
    ],
    ios_button: "Descargar perfil",
    ios_note: "Si la protección de dispositivo robado está activa, el iPad puede pedir Face ID o esperar \
               fuera de los lugares conocidos.",
    android_title: "Android 11 a 15",
    android_steps: [
        "Descarga el certificado: queda en Descargas.",
        "Ve a Ajustes > Seguridad y privacidad > Más seguridad > Cifrado y credenciales > Instalar un certificado \
         > Certificado de CA y toca «Instalar de todos modos».",
        "Elige el archivo descargado.",
        "Comprueba la huella en Credenciales de usuario.",
    ],
    android_button: "Descargar certificado",
    android_note: "Los nombres de los menús cambian según el fabricante y la versión. Se necesita un bloqueo \
                   de pantalla.",
    plain_http: "Esta página viaja sin cifrar por la Wi-Fi y se cierra sola a los 10 minutos. Si la red no es \
                 de confianza, envía el archivo desde Tlaku con AirDrop o cable y compara la huella.",
    next: "Al terminar, vuelve a Tlaku y escanea el segundo código QR para emparejar la tablet.",
};

const TEXTS_EN: Texts = Texts {
    lang: "en",
    title: "Install the Tlaku certificate",
    intro: "Your tablet must trust the Tlaku certificate once before it can open the design page over an \
            encrypted connection. The file is public: it carries no private key.",
    fingerprint_label: "Certificate SHA-256 fingerprint",
    fingerprint_note: "Check it against the one Tlaku shows on the computer and the one the tablet shows \
                       before you trust it. If they differ, do not install it.",
    ios_title: "iPad or iPhone (iPadOS or iOS 16.4 or later)",
    ios_steps: [
        "Open this page in Safari.",
        "Tap \"Download profile\", then \"Allow\".",
        "Open Settings, tap \"Profile Downloaded\" and choose Install. It asks for the device passcode and \
         flags the profile as \"Not Signed\" in red: that is expected, your computer made it. You have 8 \
         minutes after the download.",
        "Go to Settings > General > About > Certificate Trust Settings and turn on \"Tlaku (...)\".",
    ],
    ios_button: "Download profile",
    ios_note: "With Stolen Device Protection on, the iPad may ask for Face ID or wait when away from \
               familiar places.",
    android_title: "Android 11 to 15",
    android_steps: [
        "Download the certificate: it is saved in Downloads.",
        "Go to Settings > Security & privacy > More security settings > Encryption & credentials > Install a \
         certificate > CA certificate and tap \"Install anyway\".",
        "Pick the file you downloaded.",
        "Check the fingerprint under User credentials.",
    ],
    android_button: "Download certificate",
    android_note: "Menu names vary by manufacturer and version. A screen lock is required.",
    plain_http: "This page travels unencrypted over Wi-Fi and closes by itself after 10 minutes. If the \
                 network is not trusted, send the file from Tlaku by AirDrop or cable and compare the \
                 fingerprint.",
    next: "When you are done, go back to Tlaku and scan the second QR code to pair the tablet.",
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lang {
    Es,
    En,
}

impl Lang {
    fn texts(self) -> &'static Texts {
        match self {
            Lang::Es => &TEXTS_ES,
            Lang::En => &TEXTS_EN,
        }
    }
}

/// Idioma de `Accept-Language`: el de mayor `q` entre es y en (el primero si empatan); en por omisión.
fn pick_lang(h: &HeaderMap) -> Lang {
    let raw = header_str(h, header::ACCEPT_LANGUAGE).unwrap_or("");
    let mut best: Option<(f32, Lang)> = None;
    for part in raw.split(',') {
        let mut it = part.split(';');
        let tag = it.next().unwrap_or("").trim().to_ascii_lowercase();
        let q = it
            .find_map(|p| p.trim().strip_prefix("q=")?.trim().parse::<f32>().ok())
            .unwrap_or(1.0);
        let lang = if tag == "es" || tag.starts_with("es-") {
            Lang::Es
        } else if tag == "en" || tag.starts_with("en-") {
            Lang::En
        } else {
            continue;
        };
        if q > 0.0 && best.is_none_or(|(b, _)| q > b) {
            best = Some((q, lang));
        }
    }
    best.map_or(Lang::En, |(_, l)| l)
}

/// Qué pasos mostrar según el `User-Agent`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Platform {
    Ios,
    Android,
    /// No se sabe (un iPad con Safari «de escritorio» se presenta como Mac): se muestran ambos.
    Both,
}

fn pick_platform(h: &HeaderMap) -> Platform {
    let ua = header_str(h, header::USER_AGENT).unwrap_or("");
    if ua.contains("iPad") || ua.contains("iPhone") || ua.contains("iPod") {
        Platform::Ios
    } else if ua.contains("Android") {
        Platform::Android
    } else {
        Platform::Both
    }
}

/// Escapa texto para XML y HTML.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn steps_html(title: &str, steps: &[&str], button: &str, href: &str, note: &str) -> String {
    let items: String = steps
        .iter()
        .map(|s| format!("<li>{}</li>", esc(s)))
        .collect();
    format!(
        "<section><h2>{}</h2><ol>{items}</ol><p><a class=\"btn\" href=\"{href}\">{}</a></p>\
         <p class=\"note\">{}</p></section>",
        esc(title),
        esc(button),
        esc(note)
    )
}

/// La página `/setup`.
fn render_page(lang: Lang, platform: Platform, fingerprint: &str) -> String {
    let t = lang.texts();
    let ios = steps_html(
        t.ios_title,
        &t.ios_steps,
        t.ios_button,
        "/tlaku.mobileconfig",
        t.ios_note,
    );
    let android = steps_html(
        t.android_title,
        &t.android_steps,
        t.android_button,
        "/tlaku-root.cer",
        t.android_note,
    );
    let sections = match platform {
        Platform::Ios => ios,
        Platform::Android => android,
        Platform::Both => format!("{ios}{android}"),
    };
    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light dark\"><title>{title}</title><style>\
         body{{font:16px/1.5 system-ui,sans-serif;margin:0 auto;max-width:36rem;padding:1rem}}\
         h1{{font-size:1.4rem}}h2{{font-size:1.1rem;margin-top:1.5rem}}\
         code{{display:block;word-break:break-all;padding:.6rem;border:1px solid #8886;border-radius:.4rem}}\
         .btn{{display:inline-block;padding:.7rem 1.1rem;border-radius:.5rem;background:#0a6cff;\
         color:#fff;text-decoration:none;font-weight:600}}\
         .note{{opacity:.75;font-size:.9rem}}\
         </style></head><body><h1>{title}</h1><p>{intro}</p>\
         <p><strong>{fp_label}</strong></p><code>{fp}</code><p class=\"note\">{fp_note}</p>\
         {sections}<p class=\"note\">{plain}</p><p>{next}</p></body></html>",
        lang = t.lang,
        title = esc(t.title),
        intro = esc(t.intro),
        fp_label = esc(t.fingerprint_label),
        fp = esc(fingerprint),
        fp_note = esc(t.fingerprint_note),
        plain = esc(t.plain_http),
        next = esc(t.next),
    )
}

// ---------------------------------------------------------------------------
// El perfil de iOS
// ---------------------------------------------------------------------------

/// UUID versión 4 al azar, en mayúsculas (`8-4-4-4-12`).
fn random_uuid() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("el sistema no pudo generar números aleatorios");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// El perfil de configuración sin firmar con una carga `com.apple.security.root`. Se arma a mano con
/// escape XML. No lleva nombre del usuario ni de la red: solo el certificado público y datos fijos.
pub fn mobileconfig(der: &[u8], short: &str, uuid_profile: &str, uuid_payload: &str) -> String {
    let data = base64::engine::general_purpose::STANDARD.encode(der);
    // Una línea larga de base64 la acepta cualquier lector de listas de propiedades; se parte para leerla.
    let data: String = data
        .as_bytes()
        .chunks(64)
        .map(|c| format!("\t\t\t\t{}\n", String::from_utf8_lossy(c)))
        .collect();
    let id = esc(short);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>PayloadContent</key>\n\t<array>\n\t\t<dict>\n\
         \t\t\t<key>PayloadCertificateFileName</key>\n\t\t\t<string>tlaku-root-{id}.cer</string>\n\
         \t\t\t<key>PayloadContent</key>\n\t\t\t<data>\n{data}\t\t\t</data>\n\
         \t\t\t<key>PayloadDescription</key>\n\t\t\t<string>Tlaku</string>\n\
         \t\t\t<key>PayloadDisplayName</key>\n\t\t\t<string>Tlaku</string>\n\
         \t\t\t<key>PayloadIdentifier</key>\n\t\t\t<string>io.github.jahziel1.tlaku.design-root.{id}.cert</string>\n\
         \t\t\t<key>PayloadType</key>\n\t\t\t<string>com.apple.security.root</string>\n\
         \t\t\t<key>PayloadUUID</key>\n\t\t\t<string>{payload}</string>\n\
         \t\t\t<key>PayloadVersion</key>\n\t\t\t<integer>1</integer>\n\
         \t\t</dict>\n\t</array>\n\
         \t<key>PayloadDescription</key>\n\t<string>Tlaku</string>\n\
         \t<key>PayloadDisplayName</key>\n\t<string>Tlaku</string>\n\
         \t<key>PayloadIdentifier</key>\n\t<string>io.github.jahziel1.tlaku.design-root.{id}</string>\n\
         \t<key>PayloadRemovalDisallowed</key>\n\t<false/>\n\
         \t<key>PayloadType</key>\n\t<string>Configuration</string>\n\
         \t<key>PayloadUUID</key>\n\t<string>{profile}</string>\n\
         \t<key>PayloadVersion</key>\n\t<integer>1</integer>\n\
         </dict>\n</plist>\n",
        payload = esc(uuid_payload),
        profile = esc(uuid_profile),
    )
}

// ---------------------------------------------------------------------------
// Rutas y filtros
// ---------------------------------------------------------------------------

type SharedRef = Arc<SetupShared>;

fn not_found() -> Response {
    fail(
        StatusCode::NOT_FOUND,
        "not_found",
        &tr!("desktop.remote.not_found"),
    )
}

/// Filtros: par local, `Host` IP y solo `GET` o `HEAD` (sin cuerpos, sin cookies, sin acciones). `Err` lleva
/// la respuesta de rechazo.
fn check(peer: IpAddr, headers: &HeaderMap, method: &Method) -> Result<(), Box<Response>> {
    if !is_local_peer(peer) {
        return Err(Box::new(fail(
            StatusCode::FORBIDDEN,
            "not_local",
            &tr!("desktop.remote.only_local"),
        )));
    }
    if !host_is_ip(headers) {
        return Err(Box::new(fail(
            StatusCode::BAD_REQUEST,
            "bad_host",
            &tr!("desktop.remote.use_ip"),
        )));
    }
    if method != Method::GET && method != Method::HEAD {
        let mut r = fail(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            &tr!("desktop.remote.request_not_allowed"),
        );
        r.headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return Err(Box::new(r));
    }
    Ok(())
}

async fn gate(ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    match check(peer.ip(), req.headers(), req.method()) {
        Ok(()) => next.run(req).await,
        Err(r) => *r,
    }
}

/// Cabeceras de seguridad en toda respuesta.
async fn harden(req: Request, next: Next) -> Response {
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    r
}

fn bytes_response(content_type: &'static str, body: Vec<u8>) -> Response {
    let mut r = Response::new(Body::from(body));
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    r
}

async fn page(State(sh): State<SharedRef>, headers: HeaderMap) -> Response {
    let html = render_page(
        pick_lang(&headers),
        pick_platform(&headers),
        &sh.info.fingerprint,
    );
    let mut r = bytes_response("text/html; charset=utf-8", html.into_bytes());
    r.headers_mut().insert(
        header::VARY,
        HeaderValue::from_static("Accept-Language, User-Agent"),
    );
    r
}

async fn profile(State(sh): State<SharedRef>) -> Response {
    let body = mobileconfig(&sh.info.der, &sh.short, &sh.uuid_profile, &sh.uuid_payload);
    bytes_response("application/x-apple-aspen-config", body.into_bytes())
}

async fn certificate(State(sh): State<SharedRef>) -> Response {
    let mut r = bytes_response("application/x-x509-ca-cert", sh.info.der.clone());
    let disposition = format!(
        "attachment; filename=\"{}\"",
        root_file_name(&sh.info.fingerprint)
    );
    if let Ok(v) = HeaderValue::from_str(&disposition) {
        r.headers_mut().insert(header::CONTENT_DISPOSITION, v);
    }
    r
}

async fn fallback() -> Response {
    not_found()
}

fn router(sh: SharedRef) -> Router {
    Router::new()
        .route("/setup", get(page))
        .route("/tlaku.mobileconfig", get(profile))
        .route("/tlaku-root.cer", get(certificate))
        .fallback(fallback)
        .layer(middleware::from_fn(gate))
        .layer(middleware::from_fn(harden))
        .with_state(sh)
}

// ---------------------------------------------------------------------------
// El servidor temporal
// ---------------------------------------------------------------------------

/// Marca que el hilo del servidor terminó, salga por donde salga.
struct DoneGuard(Arc<AtomicBool>);

impl Drop for DoneGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Servidor de instalación en marcha. Se cierra solo al vencer `ttl`; soltarlo lo cierra enseguida.
pub struct SetupServer {
    addr: SocketAddr,
    deadline: Instant,
    done: Arc<AtomicBool>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl SetupServer {
    /// Escucha en `ip` y `preferred` (si está ocupado, en un puerto libre; 0 = uno libre, para las pruebas).
    /// El error de abrir el puerto se devuelve aquí.
    pub fn start(ip: Ipv4Addr, preferred: u16, info: SetupInfo, ttl: Duration) -> io::Result<Self> {
        let listener = match TcpListener::bind(SocketAddr::from((ip, preferred))) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse && preferred != 0 => {
                TcpListener::bind(SocketAddr::from((ip, 0)))?
            }
            other => other?,
        };
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let shared: SharedRef = Arc::new(SetupShared {
            short: short_fingerprint(&info.fingerprint),
            info,
            uuid_profile: random_uuid(),
            uuid_payload: random_uuid(),
        });
        let (stop, stopped) = oneshot::channel::<()>();
        let done = Arc::new(AtomicBool::new(false));
        let guard = DoneGuard(done.clone());
        let thread = thread::Builder::new()
            .name("tlaku-design-setup".into())
            .spawn(move || {
                let _guard = guard;
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                        return;
                    };
                    let app = router(shared).into_make_service_with_connect_info::<SocketAddr>();
                    tokio::select! {
                        _ = axum::serve(listener, app) => {}
                        _ = stopped => {}
                        _ = tokio::time::sleep(ttl) => {}
                    }
                });
                // Al soltar el motor se cancelan las conexiones que sigan abiertas y se libera el puerto.
                drop(rt);
            })?;
        Ok(Self {
            addr,
            deadline: Instant::now() + ttl,
            done,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Lo que le queda de vida; `None` si ya se cerró o venció.
    pub fn remaining(&self) -> Option<Duration> {
        if self.done.load(Ordering::SeqCst) {
            return None;
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    }

    pub fn is_open(&self) -> bool {
        self.remaining().is_some()
    }
}

impl Drop for SetupServer {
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
    fn the_two_languages_are_never_the_same_text() {
        let (es, en) = (TEXTS_ES.all(), TEXTS_EN.all());
        assert_eq!(es.len(), en.len());
        for (a, b) in es.iter().zip(&en) {
            assert_ne!(a, b, "texto sin traducir: {a}");
            assert!(!a.is_empty() && !b.is_empty());
        }
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn the_language_follows_accept_language() {
        let lang = |v: &'static str| pick_lang(&headers(&[("accept-language", v)]));
        assert_eq!(lang("es-MX,es;q=0.9,en;q=0.5"), Lang::Es);
        assert_eq!(lang("en-US,en;q=0.9,es;q=0.8"), Lang::En);
        assert_eq!(lang("fr-FR,es;q=0.4,en;q=0.2"), Lang::Es);
        assert_eq!(lang("en;q=0.3,es;q=0.9"), Lang::Es);
        assert_eq!(lang("fr,de"), Lang::En);
        assert_eq!(lang(""), Lang::En);
        assert_eq!(pick_lang(&HeaderMap::new()), Lang::En);
    }

    #[test]
    fn the_platform_follows_the_user_agent() {
        let ua = |v: &'static str| pick_platform(&headers(&[("user-agent", v)]));
        assert_eq!(
            ua("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) Safari/605.1.15"),
            Platform::Ios
        );
        assert_eq!(
            ua("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)"),
            Platform::Ios
        );
        assert_eq!(
            ua("Mozilla/5.0 (Linux; Android 14; Pixel 8) Chrome/120"),
            Platform::Android
        );
        // Un iPad con Safari de escritorio se presenta como Mac: se muestran los dos.
        assert_eq!(
            ua("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15"),
            Platform::Both
        );
        assert_eq!(pick_platform(&HeaderMap::new()), Platform::Both);
    }

    #[test]
    fn the_filters_refuse_foreign_peers_bad_hosts_and_other_methods() {
        let ok = headers(&[("host", "192.168.1.20:47804")]);
        let lan: IpAddr = "192.168.1.30".parse().unwrap();
        assert!(check(lan, &ok, &Method::GET).is_ok());
        assert!(check(lan, &ok, &Method::HEAD).is_ok());
        let status = |r: Result<(), Box<Response>>| r.unwrap_err().status();
        // Un par de internet.
        let foreign: IpAddr = "8.8.8.8".parse().unwrap();
        assert_eq!(
            status(check(foreign, &ok, &Method::GET)),
            StatusCode::FORBIDDEN
        );
        // Un nombre en lugar de una IP.
        let named = headers(&[("host", "tlaku.example:47804")]);
        assert_eq!(
            status(check(lan, &named, &Method::GET)),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            status(check(lan, &HeaderMap::new(), &Method::GET)),
            StatusCode::BAD_REQUEST
        );
        // Cualquier método que no sea de lectura.
        for m in [Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS] {
            assert_eq!(
                status(check(lan, &ok, &m)),
                StatusCode::METHOD_NOT_ALLOWED,
                "{m}"
            );
        }
    }

    #[test]
    fn the_short_fingerprint_is_eight_lowercase_hex() {
        assert_eq!(short_fingerprint("AB:CD:EF:01:23:45:67:89"), "abcdef01");
        assert_eq!(root_file_name("AB:CD:EF:01:23"), "tlaku-root-abcdef01.cer");
    }

    #[test]
    fn escaping_covers_the_xml_specials() {
        assert_eq!(esc("a&b<c>\"d'"), "a&amp;b&lt;c&gt;&quot;d&apos;");
    }

    #[test]
    fn uuids_are_random_and_well_formed() {
        let a = random_uuid();
        assert_ne!(a, random_uuid());
        assert_eq!(a.len(), 36);
        assert_eq!(a.as_bytes()[14], b'4');
        assert!(
            a.chars()
                .all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        );
    }
}
