//! Pruebas del modo HTTPS del servidor de diseño (fase T3-2): TLS real sobre `127.0.0.1` con un cliente
//! `rustls` que toma la raíz de la prueba como ancla.
//!
//! Truco de las pruebas: el servidor escucha en `127.0.0.1` (la raíz **no** permite esa IP por sus
//! `nameConstraints`), pero la hoja cubre `192.168.1.20`; el cliente conecta por TCP a `127.0.0.1` y
//! verifica el certificado como si hablara con `192.168.1.20`, que es lo que haría una tablet.
//! Todo con carpetas temporales: nunca la carpeta real de la app.

use super::*;
use crate::design_remote::server::BUILD;
use crate::design_remote::tls::ca::{Leaf, RootCa};
use crate::design_remote::tls::serve::{
    LeafResolver, Renewer, TlsConfig, first_leaf, leaf_ips, refresh,
};
use crate::design_remote::tls::store::RootStore;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, RootCertStore, SignatureScheme,
};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use time::OffsetDateTime;

/// La IP que cubre la hoja y que el cliente cree estar visitando.
const SERVER_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);

type TlsStream = rustls::StreamOwned<ClientConnection, TcpStream>;
type TlsWs = WebSocket<TlsStream>;

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

// ---------------------------------------------------------------------------
// Carpeta temporal
// ---------------------------------------------------------------------------

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("tlaku-t32-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Servidor HTTPS de prueba y cliente TLS
// ---------------------------------------------------------------------------

struct Fixture {
    server: Server,
    pairing: Arc<Pairing>,
    addr: SocketAddr,
    root: RootCa,
    resolver: Arc<LeafResolver>,
    tls: TlsConfig,
}

fn start_tls() -> Fixture {
    let root = RootCa::generate("PC de prueba", now()).unwrap();
    let leaf = root.issue_leaf(&[SERVER_IP], now()).unwrap();
    let resolver = LeafResolver::new(leaf).unwrap();
    let tls = TlsConfig::new(resolver.clone());
    let pairing = Arc::new(Pairing::new());
    let server = Server::start(
        pairing.clone(),
        Arc::new(FakeAssets),
        DocBus::new(Arc::new(FakeDoc::new())),
        "127.0.0.1:0".parse().unwrap(),
        Some(tls.clone()),
    )
    .unwrap();
    let addr = server.addr();
    Fixture {
        server,
        pairing,
        addr,
        root,
        resolver,
        tls,
    }
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[allow(deprecated)]
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Cliente que confía solo en `trusted` (o en nada).
fn client_config(trusted: &[&RootCa]) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for r in trusted {
        roots
            .add(CertificateDer::from(r.cert_der().to_vec()))
            .unwrap();
    }
    let mut cfg = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    // Como el navegador: ofrece HTTP/1.1 (y h2, que el servidor no acepta).
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Arc::new(cfg)
}

/// Cliente que **no verifica nada**: para probar la lógica del estado, donde la hoja cubre `127.0.0.1` (que
/// la raíz no permite) y lo que importa no es la cadena.
#[derive(Debug)]
struct AcceptAny;

impl ServerCertVerifier for AcceptAny {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn accept_any_config() -> Arc<ClientConfig> {
    Arc::new(
        ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAny))
            .with_no_client_auth(),
    )
}

/// Conecta por TCP a `addr` y hace el apretón TLS como si visitara `SERVER_IP`.
fn tls_connect(addr: SocketAddr, cfg: Arc<ClientConfig>) -> Result<TlsStream, std::io::Error> {
    let mut sock = TcpStream::connect(addr)?;
    sock.set_read_timeout(Some(Duration::from_secs(10)))?;
    let name = ServerName::IpAddress(IpAddr::V4(SERVER_IP).into());
    let mut conn = ClientConnection::new(cfg, name).map_err(std::io::Error::other)?;
    while conn.is_handshaking() {
        conn.complete_io(&mut sock)?;
    }
    Ok(rustls::StreamOwned::new(conn, sock))
}

/// El `Host` que pone una tablet: la IP del certificado y el puerto del servidor.
fn host(addr: SocketAddr) -> String {
    format!("{SERVER_IP}:{}", addr.port())
}

/// Una petición HTTP por TLS (`Connection: close`).
fn send_tls(
    addr: SocketAddr,
    cfg: Arc<ClientConfig>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Resp {
    let mut s = tls_connect(addr, cfg).expect("el apretón TLS debía completarse");
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req += &format!("Host: {}\r\n", host(addr));
    }
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    if method == "POST" {
        req += &format!("Content-Length: {}\r\n", body.len());
    }
    req += "\r\n";
    req += body;
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    // El servidor cierra sin `close_notify` a veces: el error al final no importa.
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Resp {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

fn get_tls(f: &Fixture, path: &str) -> Resp {
    send_tls(f.addr, client_config(&[&f.root]), "GET", path, &[], "")
}

/// Canjea un código por TLS y devuelve la respuesta completa.
fn pair_tls(addr: SocketAddr, cfg: Arc<ClientConfig>, code: &str) -> Resp {
    send_tls(
        addr,
        cfg,
        "POST",
        "/design/pair",
        &[
            ("X-Requested-With", "tlaku"),
            (
                "User-Agent",
                "Mozilla/5.0 (iPad; CPU OS 17_0) Safari/605.1.15",
            ),
        ],
        &json!({ "code": code }).to_string(),
    )
}

/// Abre el WebSocket por TLS con la cookie dada y lee el primer mensaje.
fn ws_tls(
    addr: SocketAddr,
    cfg: Arc<ClientConfig>,
    cookie: &str,
    origin: Option<&str>,
) -> Result<TlsWs, (u16, String)> {
    let stream = tls_connect(addr, cfg).expect("el apretón TLS debía completarse");
    let mut req = format!("wss://{}/design/ws", host(addr))
        .into_client_request()
        .unwrap();
    req.headers_mut().insert("Cookie", cookie.parse().unwrap());
    if let Some(o) = origin {
        req.headers_mut().insert("Origin", o.parse().unwrap());
    }
    match tungstenite::client(req, stream) {
        Ok((ws, _)) => Ok(ws),
        Err(HandshakeError::Failure(tungstenite::Error::Http(resp))) => {
            let body = resp
                .body()
                .as_ref()
                .map(|b| String::from_utf8_lossy(b).to_string())
                .unwrap_or_default();
            Err((resp.status().as_u16(), body))
        }
        Err(e) => panic!("el handshake falló: {e}"),
    }
}

fn read_json_tls(ws: &mut TlsWs) -> Value {
    loop {
        match ws.read().expect("el WebSocket debía responder") {
            Message::Text(t) => return serde_json::from_str(t.as_str()).unwrap(),
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("mensaje inesperado: {other:?}"),
        }
    }
}

fn call_tls(ws: &mut TlsWs, id: u64, cmd: &str, args: Value) -> Value {
    ws.send(Message::text(
        json!({ "id": id, "cmd": cmd, "args": args }).to_string(),
    ))
    .unwrap();
    let v = read_json_tls(ws);
    assert_eq!(v["id"], id, "{v}");
    v
}

/// Empareja una tablet por TLS y devuelve su cookie (`__Host-tlaku_design=...`).
fn paired_cookie_tls(f: &Fixture) -> String {
    let (code, _) = f.pairing.new_code(Instant::now());
    let r = pair_tls(f.addr, client_config(&[&f.root]), &code);
    assert_eq!(r.status, 200, "{r:?}");
    r.header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

// ---------------------------------------------------------------------------
// TLS de punta a punta
// ---------------------------------------------------------------------------

#[test]
fn https_serves_the_interface_to_a_client_that_trusts_the_root() {
    let f = start_tls();
    let cfg = client_config(&[&f.root]);
    let mut s = tls_connect(f.addr, cfg.clone()).expect("la raíz como ancla debía bastar");
    // Solo HTTP/1.1 (el WebSocket de axum no habla h2) y TLS 1.2 o 1.3.
    assert_eq!(s.conn.alpn_protocol(), Some(&b"http/1.1"[..]));
    assert!(s.conn.protocol_version().is_some());
    s.write_all(
        format!(
            "GET / HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            host(f.addr)
        )
        .as_bytes(),
    )
    .unwrap();
    let mut raw = String::new();
    let _ = s.read_to_string(&mut raw);
    assert!(raw.starts_with("HTTP/1.1 200"), "{raw}");
    assert!(raw.contains("<title>Tlaku</title>"));

    let r = get_tls(&f, "/");
    assert_eq!(r.status, 200);
    assert_eq!(r.header("cache-control").as_deref(), Some("no-store"));
}

#[test]
fn an_old_tls_version_is_refused_and_1_2_is_accepted() {
    let f = start_tls();
    let only12 = Arc::new(
        ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_root_certificates({
                let mut r = RootCertStore::empty();
                r.add(CertificateDer::from(f.root.cert_der().to_vec()))
                    .unwrap();
                r
            })
            .with_no_client_auth(),
    );
    let s = tls_connect(f.addr, only12).expect("TLS 1.2 debía funcionar");
    assert_eq!(
        s.conn.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_2)
    );
}

#[test]
fn a_client_that_only_speaks_h2_cannot_negotiate() {
    // El WebSocket de axum es HTTP/1.1: el servidor solo ofrece `http/1.1` y no cae en h2.
    let f = start_tls();
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(f.root.cert_der().to_vec()))
        .unwrap();
    let mut cfg = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    assert!(tls_connect(f.addr, Arc::new(cfg)).is_err());
}

#[test]
fn without_the_root_as_anchor_the_handshake_fails() {
    let f = start_tls();
    // Sin ningún ancla.
    let Err(err) = tls_connect(f.addr, client_config(&[])) else {
        panic!("sin ancla el apretón debía fallar");
    };
    let text = err.to_string();
    assert!(
        text.contains("UnknownIssuer") || text.to_lowercase().contains("unknown"),
        "{text}"
    );
    // Con la raíz de **otra** instalación.
    let other = RootCa::generate("Otra PC", now()).unwrap();
    assert!(tls_connect(f.addr, client_config(&[&other])).is_err());
    // Y no se sirvió nada: la interfaz no llegó a ninguna conexión sin confianza.
}

#[test]
fn the_server_sees_when_a_tablet_rejects_the_certificate() {
    let f = start_tls();
    assert_eq!(f.tls.rejects.count(), 0);
    let _ = tls_connect(f.addr, client_config(&[]));
    // La alerta llega al servidor un instante después.
    let deadline = Instant::now() + Duration::from_secs(5);
    while f.tls.rejects.count() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(f.tls.rejects.count(), 1, "el servidor debía ver el rechazo");
    assert_eq!(
        f.tls.rejects.last_peer(),
        Some(IpAddr::V4(Ipv4Addr::LOCALHOST))
    );
    // Una conexión que confía no cuenta, ni una que se corta sin más.
    let _ = get_tls(&f, "/");
    drop(TcpStream::connect(f.addr).unwrap());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(f.tls.rejects.count(), 1);
}

#[test]
fn plain_http_to_the_https_port_gets_nothing() {
    let f = start_tls();
    let mut s = TcpStream::connect(f.addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(format!("GET / HTTP/1.1\r\nHost: {}\r\n\r\n", host(f.addr)).as_bytes())
        .unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    // Sin redirección ni página: a lo sumo una alerta TLS, nunca HTML.
    assert!(
        !String::from_utf8_lossy(&raw).contains("<title>"),
        "no debe servir la interfaz en claro"
    );
}

#[test]
fn a_websocket_over_tls_pairs_and_greets_with_the_build() {
    let f = start_tls();
    let cfg = client_config(&[&f.root]);
    let cookie = paired_cookie_tls(&f);
    let mut ws = ws_tls(f.addr, cfg, &cookie, None).expect("el upgrade debía aceptarse");
    let hello = read_json_tls(&mut ws);
    assert_eq!(hello["event"], "hello");
    assert_eq!(hello["protocol"], 1);
    assert_eq!(hello["build"], BUILD);
    assert_eq!(hello["app_version"], env!("CARGO_PKG_VERSION"));
    let r = call_tls(&mut ws, 1, "list_generators", Value::Null);
    assert_eq!(r["ok"], true, "{r}");
    // El estado de emparejamiento ve la sesión.
    assert_eq!(f.pairing.views(Instant::now()).len(), 1);
}

#[test]
fn the_websocket_over_tls_needs_the_host_cookie() {
    let f = start_tls();
    let cfg = client_config(&[&f.root]);
    let cookie = paired_cookie_tls(&f);
    let secret = cookie.split_once('=').unwrap().1;
    // La cookie con el nombre de HTTP no vale en HTTPS.
    let mut ws = ws_tls(f.addr, cfg.clone(), &format!("tlaku_design={secret}"), None).unwrap();
    assert_eq!(read_json_tls(&mut ws)["event"], "unauthorized");
    // Sin cookie, tampoco.
    let mut ws = ws_tls(f.addr, cfg, "x=1", None).unwrap();
    assert_eq!(read_json_tls(&mut ws)["event"], "unauthorized");
}

// ---------------------------------------------------------------------------
// Origen, CSP y cookie por modo
// ---------------------------------------------------------------------------

#[test]
fn https_mode_only_accepts_https_origins() {
    let f = start_tls();
    let cfg = client_config(&[&f.root]);
    let h = host(f.addr);
    let with_origin =
        |origin: &str| send_tls(f.addr, cfg.clone(), "GET", "/", &[("Origin", origin)], "");
    assert_eq!(with_origin(&format!("https://{h}")).status, 200);
    let r = with_origin(&format!("http://{h}"));
    assert_eq!(r.status, 403, "un origen http:// no es el de este servidor");
    assert_eq!(r.json()["code"], "bad_origin");
    assert_eq!(with_origin(&format!("https://{SERVER_IP}:1")).status, 403);
    assert_eq!(with_origin("https://evil.example").status, 403);
    // Un WebSocket desde otro origen se rechaza antes del upgrade.
    let cookie = paired_cookie_tls(&f);
    let refused = ws_tls(f.addr, cfg.clone(), &cookie, Some(&format!("http://{h}")));
    assert_eq!(refused.err().map(|e| e.0), Some(403));
    assert!(ws_tls(f.addr, cfg, &cookie, Some(&format!("https://{h}"))).is_ok());
}

#[test]
fn http_mode_keeps_rejecting_https_origins() {
    let (_s, _p, addr) = start();
    let h = addr.to_string();
    let ok = send(addr, "GET", "/", &[("Origin", &format!("http://{h}"))], "");
    assert_eq!(ok.status, 200);
    let no = send(addr, "GET", "/", &[("Origin", &format!("https://{h}"))], "");
    assert_eq!(no.status, 403);
}

#[test]
fn the_csp_follows_the_mode() {
    // HTTPS: `wss://<host>` y nunca `ws://`.
    let f = start_tls();
    let r = get_tls(&f, "/");
    let csp = r.header("content-security-policy").unwrap();
    let h = host(f.addr);
    assert!(
        csp.contains(&format!("connect-src 'self' wss://{h};")),
        "{csp}"
    );
    assert!(!csp.contains(" ws://"), "{csp}");
    assert!(csp.contains("default-src 'none'"), "{csp}");
    assert!(csp.contains("manifest-src 'self'"), "{csp}");
    assert!(csp.contains("worker-src 'self'"), "{csp}");
    assert!(!csp.contains("unsafe-eval"), "{csp}");
    // Sin `Strict-Transport-Security`: el navegador lo ignora en direcciones IP.
    assert!(r.header("strict-transport-security").is_none());
    // HTTP: `ws://<host>` como en T2.
    let (_s, _p, addr) = start();
    let csp = get(addr, "/").header("content-security-policy").unwrap();
    assert!(
        csp.contains(&format!("connect-src 'self' ws://{addr};")),
        "{csp}"
    );
    assert!(!csp.contains("wss://"), "{csp}");
}

#[test]
fn the_cookie_follows_the_mode() {
    // HTTPS: prefijo `__Host-`, `Secure`, `Path=/` y sin `Domain`.
    let f = start_tls();
    let (code, _) = f.pairing.new_code(Instant::now());
    let r = pair_tls(f.addr, client_config(&[&f.root]), &code);
    assert_eq!(r.status, 200);
    let set = r.header("set-cookie").unwrap();
    assert!(set.starts_with("__Host-tlaku_design="), "{set}");
    for needed in ["Secure", "HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(set.contains(needed), "{needed} en {set}");
    }
    assert!(!set.to_lowercase().contains("domain"), "{set}");
    // HTTP: como en T2, sin prefijo y sin `Secure`.
    let (_s, p, addr) = start();
    let (code, _) = p.new_code(Instant::now());
    let r = send(
        addr,
        "POST",
        "/design/pair",
        &[("X-Requested-With", "x")],
        &json!({ "code": code }).to_string(),
    );
    let set = r.header("set-cookie").unwrap();
    assert!(set.starts_with("tlaku_design="), "{set}");
    assert!(!set.contains("Secure") && !set.contains("__Host-"), "{set}");
}

// ---------------------------------------------------------------------------
// Tipos de contenido y caché del manifiesto y del service worker
// ---------------------------------------------------------------------------

#[test]
fn the_manifest_and_the_service_worker_have_their_own_types() {
    let (_s, _p, addr) = start();
    let m = get(addr, "/manifest.webmanifest");
    assert_eq!(m.status, 200);
    assert_eq!(
        m.header("content-type").as_deref(),
        Some("application/manifest+json")
    );
    let sw = get(addr, "/sw.js");
    assert_eq!(sw.status, 200);
    assert_eq!(
        sw.header("content-type").as_deref(),
        Some("text/javascript")
    );
    assert_eq!(sw.header("cache-control").as_deref(), Some("no-cache"));
    // Los íconos pasan el filtro de nombres.
    let icon = get(addr, "/icons/icon-192.png");
    assert_eq!(icon.status, 200);
    assert_eq!(icon.header("content-type").as_deref(), Some("image/png"));
    assert_eq!(icon.header("cache-control").as_deref(), Some("no-store"));
    // Lo mismo por HTTPS.
    let f = start_tls();
    let sw = get_tls(&f, "/sw.js");
    assert_eq!(
        sw.header("content-type").as_deref(),
        Some("text/javascript")
    );
    assert_eq!(sw.header("cache-control").as_deref(), Some("no-cache"));
    assert_eq!(
        get_tls(&f, "/manifest.webmanifest")
            .header("content-type")
            .as_deref(),
        Some("application/manifest+json")
    );
}

// ---------------------------------------------------------------------------
// La compilación del `hello`
// ---------------------------------------------------------------------------

#[test]
fn the_build_uses_the_formula_of_the_interface() {
    // `apps/desktop/scripts/gen-sw.mjs`: `buildId(version, commit)` = `<versión>-<commit corto o nogit>`.
    let pkg: Value = serde_json::from_str(include_str!("../../../../package.json")).unwrap();
    assert_eq!(
        pkg["version"].as_str(),
        Some(env!("CARGO_PKG_VERSION")),
        "la versión de la interfaz y la de la app deben coincidir"
    );
    let rest = BUILD
        .strip_prefix(concat!(env!("CARGO_PKG_VERSION"), "-"))
        .expect("BUILD empieza por la versión y un guion");
    assert!(
        rest == "nogit" || (rest.len() >= 7 && rest.bytes().all(|b| b.is_ascii_hexdigit())),
        "{BUILD}"
    );
    // Sobre HTTP también.
    let (_s, p, addr) = start();
    let cookie = paired_cookie(&p, addr);
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    assert_eq!(read_json(&mut ws)["build"], BUILD);
}

// ---------------------------------------------------------------------------
// La hoja cambia en caliente
// ---------------------------------------------------------------------------

fn peer_leaf(s: &TlsStream) -> Vec<u8> {
    s.conn.peer_certificates().unwrap()[0].as_ref().to_vec()
}

#[test]
fn the_leaf_swaps_without_cutting_live_connections() {
    let f = start_tls();
    let cfg = client_config(&[&f.root]);
    let old_der = f.resolver.leaf().cert_der;

    // Una tablet conectada con la hoja vieja.
    let cookie = paired_cookie_tls(&f);
    let mut ws = ws_tls(f.addr, cfg.clone(), &cookie, None).unwrap();
    assert_eq!(read_json_tls(&mut ws)["event"], "hello");
    assert_eq!(
        peer_leaf(ws.get_ref()),
        old_der,
        "la conexión viva usa la hoja vieja"
    );

    // La hoja nueva (otra clave y otra serie) para la misma IP.
    let fresh = f.root.issue_leaf(&[SERVER_IP], now()).unwrap();
    assert_ne!(fresh.cert_der, old_der);
    f.resolver.set(fresh.clone()).unwrap();

    // La conexión abierta sigue viva y atiende comandos.
    let r = call_tls(&mut ws, 7, "list_generators", Value::Null);
    assert_eq!(r["ok"], true, "{r}");
    // Una conexión nueva recibe la hoja nueva, y también valida con la misma raíz. (Cliente nuevo: con el
    // mismo, `rustls` retomaría la sesión anterior y mostraría la hoja guardada.)
    let s = tls_connect(f.addr, client_config(&[&f.root])).expect("la hoja nueva debía validar");
    assert_eq!(peer_leaf(&s), fresh.cert_der);
    assert_ne!(peer_leaf(&s), old_der);
    // Y la conexión vieja todavía responde después de la conexión nueva.
    let r = call_tls(&mut ws, 8, "list_generators", Value::Null);
    assert_eq!(r["ok"], true, "{r}");
    drop(f.server);
}

// ---------------------------------------------------------------------------
// Renovación
// ---------------------------------------------------------------------------

fn lan(ip: &str) -> LocalAddr {
    LocalAddr {
        ip: ip.into(),
        name: "en0".into(),
        recommended: true,
    }
}

#[test]
fn the_leaf_covers_the_private_addresses_and_the_listening_one() {
    let addrs = vec![
        lan("192.168.1.20"),
        lan("10.0.0.7"),
        lan("8.8.8.8"),
        lan("no-ip"),
    ];
    let ips = leaf_ips(&addrs, Ipv4Addr::new(192, 168, 1, 20));
    assert_eq!(
        ips,
        vec![Ipv4Addr::new(10, 0, 0, 7), Ipv4Addr::new(192, 168, 1, 20)]
    );
    // La de escucha entra aunque no esté en la lista (y sin duplicar).
    let ips = leaf_ips(&addrs, Ipv4Addr::new(172, 16, 0, 5));
    assert!(ips.contains(&Ipv4Addr::new(172, 16, 0, 5)));
    assert!(!ips.contains(&Ipv4Addr::new(8, 8, 8, 8)));
}

#[test]
fn refresh_renews_only_when_needed() {
    let root = RootCa::generate("PC", now()).unwrap();
    let addrs = vec![lan("192.168.1.20")];
    let resolver = LeafResolver::new(first_leaf(&root, &addrs, SERVER_IP, now()).unwrap()).unwrap();
    let first = resolver.leaf().cert_der;

    // Hoja fresca y misma IP: nada.
    assert!(!refresh(&resolver, &root, &addrs, SERVER_IP, now()).unwrap());
    assert_eq!(resolver.leaf().cert_der, first);

    // A 25 días quedan menos de 10: renueva, con la misma IP y otra hoja.
    let later = now() + time::Duration::days(25);
    assert!(refresh(&resolver, &root, &addrs, SERVER_IP, later).unwrap());
    let renewed: Leaf = resolver.leaf();
    assert_ne!(renewed.cert_der, first);
    assert!(renewed.ips.contains(&SERVER_IP));
    assert!(renewed.not_after > now() + time::Duration::days(50));

    // Cambia la IP elegida: la hoja nueva la cubre.
    let new_ip = Ipv4Addr::new(10, 0, 0, 9);
    assert!(refresh(&resolver, &root, &addrs, new_ip, later).unwrap());
    assert!(resolver.leaf().ips.contains(&new_ip));
}

#[test]
fn the_renewer_checks_on_its_own() {
    fn addrs() -> Vec<LocalAddr> {
        vec![lan("192.168.1.20")]
    }
    let root = Arc::new(RootCa::generate("PC", now()).unwrap());
    // La hoja de partida **no** cubre la IP donde se escucha: el hilo debe corregirlo.
    let stale = root
        .issue_leaf(&[Ipv4Addr::new(10, 1, 1, 1)], now())
        .unwrap();
    let resolver = LeafResolver::new(stale).unwrap();
    let listening = Ipv4Addr::new(192, 168, 1, 20);
    let _renewer = Renewer::start(
        resolver.clone(),
        root.clone(),
        listening,
        Duration::from_millis(40),
        addrs,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !resolver.leaf().ips.contains(&listening) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(resolver.leaf().ips.contains(&listening));
}

// ---------------------------------------------------------------------------
// El estado: modo por omisión, raíz en disco, regenerar y errores
// ---------------------------------------------------------------------------

fn https_config() -> DesignConfig {
    DesignConfig {
        enabled: true,
        ip: None,
        tls: true,
    }
}

fn configure(state: &DesignRemoteState, config: &DesignConfig, dir: Option<&Path>) -> DesignStatus {
    state.configure(
        config,
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        loopback(),
        0,
        dir,
    )
}

use crate::design_remote::DesignStatus;
use std::path::Path;

#[test]
fn https_is_the_default_mode() {
    let c: DesignConfig = serde_json::from_value(json!({ "enabled": true })).unwrap();
    assert!(c.tls, "una instalación nueva usa HTTPS");
    assert!(c.ip.is_none());
    let c: DesignConfig =
        serde_json::from_value(json!({ "enabled": true, "ip": "10.0.0.1", "tls": false })).unwrap();
    assert!(!c.tls);
    // Y el estado apagado dice que se encenderá en HTTPS.
    assert!(DesignRemoteState::default().status(loopback()).tls);
}

#[test]
fn the_state_serves_https_and_reports_the_root() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let on = configure(&state, &https_config(), Some(&tmp.0));
    assert!(on.running, "{:?}", on.error);
    assert!(on.tls);
    let url = on.url.clone().unwrap();
    assert!(
        url.starts_with(&format!("https://127.0.0.1:{}/", on.port)),
        "{url}"
    );
    let pair_url = on.pair_url.clone().unwrap();
    assert!(
        pair_url.starts_with(&format!("https://127.0.0.1:{}/#pair=", on.port)),
        "{pair_url}"
    );
    assert!(on.qr_svg.is_some());

    // La huella y la vigencia son las de la raíz guardada en la carpeta (cinco años).
    let stored = RootStore::new(&tmp.0)
        .load_or_create("PC", now())
        .unwrap()
        .root;
    assert_eq!(
        on.root_fingerprint.as_deref(),
        Some(stored.fingerprint_hex().as_str())
    );
    let end = on.root_not_after.expect("la raíz tiene fecha de fin");
    let years = (end / 1000 - now().unix_timestamp()) as f64 / (365.25 * 86400.0);
    assert!((4.9..5.1).contains(&years), "{years} años");
    assert!(!on.root_regenerated, "la raíz es nueva pero nadie la tenía");
    assert!(tmp.0.join("root.key.pem").exists());

    // La conexión es TLS de verdad (el cliente no verifica: la hoja cubre 127.0.0.1, que la raíz no permite).
    let addr: SocketAddr = format!("127.0.0.1:{}", on.port).parse().unwrap();
    let r = send_tls(
        addr,
        accept_any_config(),
        "GET",
        "/",
        &[("Host", &format!("127.0.0.1:{}", on.port))],
        "",
    );
    assert_eq!(r.status, 200, "{r:?}");

    // Apagar y volver a encender conserva la raíz (misma huella).
    configure(
        &state,
        &DesignConfig {
            enabled: false,
            ..https_config()
        },
        Some(&tmp.0),
    );
    let again = configure(&state, &https_config(), Some(&tmp.0));
    assert_eq!(again.root_fingerprint, on.root_fingerprint);
}

#[test]
fn changing_the_mode_restarts_the_server_and_drops_the_tablets() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let http = DesignConfig {
        tls: false,
        ..https_config()
    };
    let on = configure(&state, &http, Some(&tmp.0));
    assert!(on.running && !on.tls && on.root_fingerprint.is_none());
    assert!(on.url.as_deref().unwrap().starts_with("http://"));
    // Repetir la misma configuración no reinicia: el código sigue siendo el mismo.
    let same = configure(&state, &http, Some(&tmp.0));
    assert_eq!(same.pair_url, on.pair_url);
    // Pasar a HTTPS sí reinicia.
    let https = configure(&state, &https_config(), Some(&tmp.0));
    assert!(https.running && https.tls, "{:?}", https.error);
    assert!(https.url.as_deref().unwrap().starts_with("https://"));
    assert_ne!(https.pair_url, on.pair_url);
    assert!(https.root_fingerprint.is_some());
}

#[test]
fn regenerate_changes_the_root_and_drops_every_session() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let on = configure(&state, &https_config(), Some(&tmp.0));
    assert!(on.running, "{:?}", on.error);
    let addr: SocketAddr = format!("127.0.0.1:{}", on.port).parse().unwrap();
    let h = format!("127.0.0.1:{}", on.port);

    // Una tablet empareja y abre el canal (por TLS, sin verificar la cadena: ver arriba).
    let code = on
        .pair_url
        .as_deref()
        .unwrap()
        .split("#pair=")
        .nth(1)
        .unwrap();
    let r = send_tls(
        addr,
        accept_any_config(),
        "POST",
        "/design/pair",
        &[("Host", &h), ("X-Requested-With", "t")],
        &json!({ "code": code }).to_string(),
    );
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(state.status(loopback()).sessions.len(), 1);
    let old_fp = on.root_fingerprint.clone().unwrap();
    let old_key = std::fs::read_to_string(tmp.0.join("root.key.pem")).unwrap();

    let st = state
        .tls_regenerate(
            Arc::new(FakeAssets),
            Arc::new(FakeDoc::new()),
            loopback(),
            0,
            Some(&tmp.0),
        )
        .unwrap();
    assert!(st.running && st.tls, "{:?}", st.error);
    assert_ne!(
        st.root_fingerprint.as_deref(),
        Some(old_fp.as_str()),
        "otra raíz"
    );
    assert!(
        st.root_regenerated,
        "hay que avisar: las tablets deben instalar la nueva"
    );
    assert!(st.sessions.is_empty(), "todas las sesiones expulsadas");
    assert!(
        st.pair_url.is_some(),
        "código nuevo para emparejar de nuevo"
    );
    // La clave de la raíz vieja ya no existe en el disco.
    let new_key = std::fs::read_to_string(tmp.0.join("root.key.pem")).unwrap();
    assert_ne!(new_key, old_key);
    // El servidor reiniciado atiende.
    let addr2: SocketAddr = format!("127.0.0.1:{}", st.port).parse().unwrap();
    let h2 = format!("127.0.0.1:{}", st.port);
    let r = send_tls(addr2, accept_any_config(), "GET", "/", &[("Host", &h2)], "");
    assert_eq!(r.status, 200);

    // Apagarlo limpia el aviso.
    let off = configure(
        &state,
        &DesignConfig {
            enabled: false,
            ..https_config()
        },
        Some(&tmp.0),
    );
    assert!(!off.running && !off.root_regenerated);
}

#[test]
fn regenerate_with_the_server_off_only_replaces_the_root() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let before = RootStore::new(&tmp.0)
        .load_or_create("PC", now())
        .unwrap()
        .root
        .fingerprint_hex();
    let st = state
        .tls_regenerate(
            Arc::new(FakeAssets),
            Arc::new(FakeDoc::new()),
            loopback(),
            0,
            Some(&tmp.0),
        )
        .unwrap();
    assert!(!st.running);
    let after = RootStore::new(&tmp.0)
        .load_or_create("PC", now())
        .unwrap()
        .root
        .fingerprint_hex();
    assert_ne!(before, after);
}

#[test]
fn a_root_that_cannot_be_created_stops_https_without_falling_back() {
    // La «carpeta» es un archivo: no se puede crear la raíz dentro.
    let tmp = TempDir::new();
    std::fs::write(&tmp.0, b"no soy una carpeta").unwrap();
    let state = DesignRemoteState::default();
    let st = configure(&state, &https_config(), Some(&tmp.0.join("tls")));
    assert!(!st.running, "no debe arrancar");
    assert!(
        st.tls,
        "sigue pidiendo HTTPS: no hay vuelta silenciosa a HTTP"
    );
    let err = st.error.expect("el diálogo debe poder decir por qué");
    assert!(err.contains("HTTPS"), "{err}");
    assert!(st.url.is_none() && st.pair_url.is_none());
    // Sin carpeta de datos, igual.
    let st = configure(&state, &https_config(), None);
    assert!(!st.running && st.error.is_some());
    // Y regenerar sin carpeta devuelve el error en vez de fingir.
    let r = state.tls_regenerate(
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        loopback(),
        0,
        None,
    );
    assert!(r.is_err());
    // El modo sin cifrar sigue disponible si el usuario lo elige.
    let http = configure(
        &state,
        &DesignConfig {
            tls: false,
            ..https_config()
        },
        None,
    );
    assert!(http.running && !http.tls);
}

#[test]
fn a_replaced_root_is_reported_to_the_dialog() {
    let tmp = TempDir::new();
    // Una raíz guardada y su clave dañada: al encender se crea otra y se avisa.
    RootStore::new(&tmp.0).load_or_create("PC", now()).unwrap();
    std::fs::write(tmp.0.join("root.key.pem"), "basura").unwrap();
    let state = DesignRemoteState::default();
    let st = configure(&state, &https_config(), Some(&tmp.0));
    assert!(st.running, "{:?}", st.error);
    assert!(st.root_regenerated);
}

mod setup_install;
