//! Pruebas de la instalación del certificado en la tablet (fase T3-3): el servidor HTTP temporal de
//! `/setup`, lo que reparte, sus filtros, «Guardar certificado» y la marca «una tablet ya confía».
//! Todo con carpetas temporales y sobre `127.0.0.1`; el puerto 47804 real no se toca (puerto 0).

use super::*;
use crate::design_remote::setup::{
    SETUP_PORT, SETUP_TTL, SetupInfo, SetupServer, root_file_name, short_fingerprint,
};
use crate::design_remote::tls::ca::{fingerprint_hex, pem_decode};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::net::TcpStream;

const CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; \
                   form-action 'none'; frame-ancestors 'none'";
const IPAD: &str =
    "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Safari/604.1";
const ANDROID: &str =
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/120 Mobile";
const MAC: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Safari/605.1.15";

// ---------------------------------------------------------------------------
// Cliente HTTP con cuerpo en bytes (el `.cer` es binario)
// ---------------------------------------------------------------------------

struct Raw {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Raw {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_string())
        })
    }

    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("el cuerpo debía ser texto")
    }
}

fn raw(addr: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)]) -> Raw {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req += &format!("Host: {addr}\r\n");
    }
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    if method == "POST" {
        req += "Content-Length: 0\r\n";
    }
    req += "\r\n";
    s.write_all(req.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let split = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("la respuesta debía tener cabeceras");
    let head = String::from_utf8_lossy(&buf[..split]).to_string();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Raw {
        status,
        head,
        body: buf[split + 4..].to_vec(),
    }
}

fn get_raw(addr: SocketAddr, path: &str) -> Raw {
    raw(addr, "GET", path, &[])
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

// ---------------------------------------------------------------------------
// Armado
// ---------------------------------------------------------------------------

/// Servidor de diseño en HTTPS con el panel de instalación abierto en un puerto libre.
struct Open {
    tmp: TempDir,
    state: DesignRemoteState,
    status: DesignStatus,
    setup: SocketAddr,
}

fn open_with(ttl: Duration) -> Open {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let on = configure(&state, &https_config(), Some(&tmp.0));
    assert!(on.running, "{:?}", on.error);
    let status = state.setup_open_for(loopback(), 0, ttl).unwrap();
    let setup = setup_addr(&status);
    Open {
        tmp,
        state,
        status,
        setup,
    }
}

fn open() -> Open {
    open_with(SETUP_TTL)
}

fn setup_addr(st: &DesignStatus) -> SocketAddr {
    let url = st.setup_url.as_deref().expect("debía haber setup_url");
    url.strip_prefix("http://")
        .and_then(|u| u.strip_suffix("/setup"))
        .unwrap_or_else(|| panic!("setup_url inesperada: {url}"))
        .parse()
        .unwrap()
}

fn refused(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_secs(2)).is_err()
}

fn wait_until_refused(addr: SocketAddr) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if refused(addr) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn root_der(tmp: &TempDir) -> Vec<u8> {
    RootStore::new(&tmp.0)
        .load_or_create("PC", now())
        .unwrap()
        .root
        .cert_der()
        .to_vec()
}

/// Los bytes de la clave privada de la raíz (PKCS#8) que quedaron en la carpeta.
fn root_key_der(tmp: &TempDir) -> Vec<u8> {
    let pem = std::fs::read_to_string(tmp.0.join("root.key.pem")).unwrap();
    pem_decode("PRIVATE KEY", &pem).expect("root.key.pem debía ser PKCS#8")
}

fn assert_no_key_material(tmp: &TempDir, what: &str, bytes: &[u8]) {
    let key = root_key_der(tmp);
    assert!(key.len() > 32);
    assert!(!contains(bytes, b"PRIVATE KEY"), "{what}: dice PRIVATE KEY");
    assert!(!contains(bytes, &key), "{what}: lleva la clave");
    // Ni siquiera la clave en base64 (con o sin saltos de línea).
    let b64 = base64::engine::general_purpose::STANDARD.encode(&key);
    let flat: Vec<u8> = bytes
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    assert!(
        !contains(&flat, b64.as_bytes()),
        "{what}: lleva la clave en base64"
    );
}

// ---------------------------------------------------------------------------
// El puerto de instalación: cuándo existe
// ---------------------------------------------------------------------------

#[test]
fn the_install_port_defaults_are_the_documented_ones() {
    assert_eq!(SETUP_PORT, 47804);
    assert_eq!(SETUP_TTL, Duration::from_secs(600));
}

#[test]
fn the_install_port_only_exists_after_setup_open_and_closes_with_setup_close() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let on = configure(&state, &https_config(), Some(&tmp.0));
    assert!(on.running, "{:?}", on.error);
    assert!(
        on.setup_url.is_none() && on.setup_qr_svg.is_none() && on.setup_expires_in_s.is_none(),
        "encender el servidor no abre el puerto de instalación"
    );

    let st = state.setup_open_for(loopback(), 0, SETUP_TTL).unwrap();
    let addr = setup_addr(&st);
    assert_ne!(addr.port(), st.port, "otro puerto, no el del servidor");
    assert_eq!(addr.ip().to_string(), st.ip.clone().unwrap());
    assert!(st.setup_qr_svg.as_deref().unwrap().contains("<svg"));
    let left = st.setup_expires_in_s.unwrap();
    assert!((598..=600).contains(&left), "{left} s");
    assert_eq!(get_raw(addr, "/setup").status, 200);
    // El estado que lee la interfaz sigue diciendo lo mismo.
    assert_eq!(state.status(loopback()).setup_url, st.setup_url);

    let closed = state.setup_close(loopback());
    assert!(closed.running, "cerrar el panel no apaga el servidor");
    assert!(closed.setup_url.is_none() && closed.setup_qr_svg.is_none());
    assert!(closed.setup_expires_in_s.is_none());
    assert!(refused(addr), "el puerto debía quedar cerrado");
    // Cerrar dos veces no pasa nada.
    assert!(state.setup_close(loopback()).setup_url.is_none());
}

#[test]
fn the_install_port_closes_by_itself_when_its_time_is_up() {
    let o = open_with(Duration::from_millis(400));
    assert!(o.status.setup_expires_in_s.unwrap() <= 1);
    assert_eq!(get_raw(o.setup, "/setup").status, 200);
    assert!(
        wait_until_refused(o.setup),
        "el puerto debía cerrarse solo al vencer"
    );
    let st = o.state.status(loopback());
    assert!(st.running, "el servidor de diseño sigue encendido");
    assert!(st.setup_url.is_none() && st.setup_expires_in_s.is_none());
}

#[test]
fn shutting_the_design_server_down_closes_the_install_port() {
    let o = open();
    assert_eq!(get_raw(o.setup, "/tlaku-root.cer").status, 200);
    let off = configure(
        &o.state,
        &DesignConfig {
            enabled: false,
            ..https_config()
        },
        Some(&o.tmp.0),
    );
    assert!(!off.running && off.setup_url.is_none());
    assert!(refused(o.setup), "apagar el servidor cierra el puerto");
}

#[test]
fn restarting_the_design_server_closes_the_install_port_too() {
    let o = open();
    let http = DesignConfig {
        tls: false,
        ..https_config()
    };
    let st = configure(&o.state, &http, Some(&o.tmp.0));
    assert!(st.running && st.setup_url.is_none());
    assert!(refused(o.setup));
}

#[test]
fn opening_it_with_the_server_off_or_in_http_mode_is_an_error() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let off = state
        .setup_open_for(loopback(), 0, SETUP_TTL)
        .expect_err("apagado");
    let http = configure(
        &state,
        &DesignConfig {
            tls: false,
            ..https_config()
        },
        Some(&tmp.0),
    );
    assert!(http.running && !http.tls);
    let in_http = state
        .setup_open_for(loopback(), 0, SETUP_TTL)
        .expect_err("en HTTP");
    assert!(!off.is_empty() && !in_http.is_empty());
    assert_ne!(off, in_http, "cada caso dice lo suyo");
    assert!(state.status(loopback()).setup_url.is_none());
}

#[test]
fn opening_it_again_restarts_the_clock_and_the_profile_ids() {
    let o = open_with(Duration::from_secs(60));
    let first = get_raw(o.setup, "/tlaku.mobileconfig").text();
    let again = o
        .state
        .setup_open_for(loopback(), 0, Duration::from_secs(600))
        .unwrap();
    let addr = setup_addr(&again);
    assert!(again.setup_expires_in_s.unwrap() > 60);
    assert!(
        refused(o.setup) || addr == o.setup,
        "no quedan dos puertos abiertos"
    );
    let second = get_raw(addr, "/tlaku.mobileconfig").text();
    assert_ne!(
        uuids(&first),
        uuids(&second),
        "los UUID son al azar en cada apertura"
    );
}

#[test]
fn a_busy_install_port_falls_back_to_a_free_one() {
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    let info = SetupInfo {
        der: vec![1, 2, 3],
        fingerprint: "AB:CD:EF:01".into(),
    };
    let server = SetupServer::start("127.0.0.1".parse().unwrap(), port, info, SETUP_TTL).unwrap();
    assert_ne!(server.addr().port(), port);
    assert_eq!(get_raw(server.addr(), "/tlaku-root.cer").body, [1, 2, 3]);
}

// ---------------------------------------------------------------------------
// Lo que sirve
// ---------------------------------------------------------------------------

#[test]
fn the_cer_is_the_root_in_der_and_its_fingerprint_matches_the_api() {
    let o = open();
    let r = get_raw(o.setup, "/tlaku-root.cer");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("content-type").as_deref(),
        Some("application/x-x509-ca-cert")
    );
    let fp = o.status.root_fingerprint.clone().unwrap();
    let name = format!("tlaku-root-{}.cer", short_fingerprint(&fp));
    assert_eq!(name, root_file_name(&fp));
    assert_eq!(
        r.header("content-disposition").as_deref(),
        Some(format!("attachment; filename=\"{name}\"").as_str())
    );
    assert_eq!(name.len(), "tlaku-root-".len() + 8 + ".cer".len());
    // Es el DER de la raíz guardada, y su SHA-256 es la huella que muestra la API.
    assert_eq!(r.body, root_der(&o.tmp));
    let digest: [u8; 32] = Sha256::digest(&r.body).into();
    assert_eq!(fingerprint_hex(&digest), fp);
    assert_eq!(r.header("content-length"), Some(r.body.len().to_string()));
    assert_no_key_material(&o.tmp, ".cer", &r.body);
}

/// Comprobador mínimo de XML bien formado para el plist: etiquetas que cierran en orden, sin `<` ni `&`
/// sueltos en el texto. Devuelve el texto de cada elemento hoja en orden de aparición.
fn check_xml(xml: &str) -> Vec<(String, String)> {
    let mut rest = xml;
    assert!(
        rest.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
        "sin prólogo"
    );
    rest = rest.split_once("?>").unwrap().1;
    let mut stack: Vec<&str> = Vec::new();
    let mut leaves = Vec::new();
    let mut seen_root = false;
    while let Some(lt) = rest.find('<') {
        let text = &rest[..lt];
        assert!(
            !text.contains('>') && !has_bare_ampersand(text),
            "texto mal formado: {text:?}"
        );
        rest = &rest[lt..];
        let gt = rest.find('>').expect("etiqueta sin cerrar");
        let tag = &rest[1..gt];
        assert!(!tag.contains('<'), "etiqueta mal formada: {tag}");
        if tag.starts_with("!DOCTYPE") {
            assert!(stack.is_empty() && !seen_root);
        } else if let Some(name) = tag.strip_prefix('/') {
            let open = stack.pop().expect("cierre sin apertura");
            assert_eq!(open, name, "cierre fuera de orden");
            if !text.trim().is_empty() {
                leaves.push((name.to_string(), text.trim().to_string()));
            }
        } else if tag.ends_with('/') {
            assert!(!stack.is_empty() || !seen_root, "elemento tras la raíz");
        } else {
            seen_root = true;
            stack.push(tag.split_whitespace().next().unwrap());
        }
        rest = &rest[gt + 1..];
    }
    assert!(
        rest.trim().is_empty(),
        "texto tras el último elemento: {rest:?}"
    );
    assert!(stack.is_empty(), "etiquetas sin cerrar: {stack:?}");
    assert!(seen_root);
    leaves
}

fn has_bare_ampersand(text: &str) -> bool {
    text.match_indices('&').any(|(i, _)| {
        !["&amp;", "&lt;", "&gt;", "&quot;", "&apos;"]
            .iter()
            .any(|e| text[i..].starts_with(e))
    })
}

/// Los UUID del perfil, en orden.
fn uuids(xml: &str) -> Vec<String> {
    check_xml(xml)
        .into_iter()
        .filter(|(_, t)| t.len() == 36 && t.matches('-').count() == 4)
        .map(|(_, t)| t)
        .collect()
}

#[test]
fn the_mobileconfig_is_well_formed_carries_the_root_and_nothing_private() {
    let o = open();
    let r = get_raw(o.setup, "/tlaku.mobileconfig");
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("content-type").as_deref(),
        Some("application/x-apple-aspen-config")
    );
    let xml = r.text();
    let leaves = check_xml(&xml);
    let value = |k: &str| {
        leaves
            .iter()
            .filter(|(tag, _)| tag == k)
            .map(|(_, t)| t.as_str())
            .collect::<Vec<_>>()
    };
    // Dos UUID distintos y bien formados (versión 4).
    let ids = uuids(&xml);
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_ne!(ids[0], ids[1]);
    assert!(ids.iter().all(|u| u.as_bytes()[14] == b'4'));
    let strings = value("string");
    assert!(strings.contains(&"com.apple.security.root"), "{strings:?}");
    assert!(strings.contains(&"Configuration"), "{strings:?}");
    // `PayloadContent` (la carga) es el DER de la raíz.
    let data = value("data");
    assert_eq!(data.len(), 1);
    let compact: String = data[0].split_whitespace().collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(compact)
        .unwrap();
    assert_eq!(der, root_der(&o.tmp));
    // Nada del usuario ni de la red: ni la IP, ni el nombre de la PC.
    assert!(!xml.contains("127.0.0.1"));
    let pc = crate::design_remote::pc_name();
    if pc.len() >= 6 {
        assert!(!xml.contains(&pc), "el nombre de la PC no va en el perfil");
    }
    assert_no_key_material(&o.tmp, "mobileconfig", xml.as_bytes());
    assert_no_key_material(&o.tmp, "mobileconfig (carga)", &der);
}

#[test]
fn the_xml_checker_catches_what_it_should() {
    // Para que la prueba anterior valga algo.
    let bad = [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><a><b></a></b>",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><a>x & y</a>",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><a><b>",
    ];
    for b in bad {
        assert!(std::panic::catch_unwind(|| check_xml(b)).is_err(), "{b}");
    }
    assert_eq!(
        check_xml("<?xml version=\"1.0\" encoding=\"UTF-8\"?><a><b>x &amp; y</b></a>"),
        vec![("b".to_string(), "x &amp; y".to_string())]
    );
}

#[test]
fn the_page_follows_the_language_and_the_device() {
    let o = open();
    let fp = o.status.root_fingerprint.clone().unwrap();
    let page = |lang: Option<&str>, ua: &str| {
        let mut h = vec![("User-Agent", ua)];
        if let Some(l) = lang {
            h.push(("Accept-Language", l));
        }
        let r = raw(o.setup, "GET", "/setup", &h);
        assert_eq!(r.status, 200);
        assert_eq!(
            r.header("content-type").as_deref(),
            Some("text/html; charset=utf-8")
        );
        r.text()
    };

    let es = page(Some("es-MX,es;q=0.9,en;q=0.5"), IPAD);
    assert!(es.contains("<html lang=\"es\">"), "{es}");
    assert!(es.contains("Instalar el certificado de Tlaku"));
    let en = page(Some("en-US,en;q=0.9"), IPAD);
    assert!(en.contains("<html lang=\"en\">"));
    assert!(en.contains("Install the Tlaku certificate"));
    // Sin `Accept-Language`, inglés.
    let none = page(None, IPAD);
    assert!(none.contains("<html lang=\"en\">"));
    // Un idioma que no tenemos cae en inglés.
    assert!(page(Some("fr-FR,de;q=0.8"), IPAD).contains("<html lang=\"en\">"));

    // La huella (escapada, igual) y el enlace de descarga según el aparato.
    for html in [&es, &en] {
        assert!(html.contains(&fp), "la página debe mostrar la huella");
        assert!(!html.contains("<script"), "sin JavaScript");
        for js in ["onclick=", "onload=", "onerror=", "javascript:"] {
            assert!(!html.contains(js), "sin JavaScript: {js}");
        }
        assert!(
            !html.contains("http://") && !html.contains("https://"),
            "sin enlaces externos"
        );
        // Solo se enlaza a rutas de este mismo servidor.
        assert!(html.contains("href=\"/tlaku.mobileconfig\""));
        assert!(
            !html.contains("tlaku-root.cer"),
            "un iPad no ve el de Android"
        );
    }
    let android = page(Some("es"), ANDROID);
    assert!(android.contains("href=\"/tlaku-root.cer\""));
    assert!(!android.contains("tlaku.mobileconfig"));
    // iPadOS con Safari «de escritorio» se presenta como Mac: se muestran los dos.
    let mac = page(Some("en"), MAC);
    assert!(mac.contains("/tlaku.mobileconfig") && mac.contains("/tlaku-root.cer"));
    // Los pasos de cada idioma son distintos.
    assert_ne!(es, en);
    assert!(es.contains("Ajustes de confianza de certificados"));
    assert!(en.contains("Certificate Trust Settings"));
    assert!(android.contains("Certificado de CA"));
}

#[test]
fn every_route_has_the_strict_headers_and_no_cookies() {
    let o = open();
    for path in ["/setup", "/tlaku.mobileconfig", "/tlaku-root.cer", "/nope"] {
        let r = get_raw(o.setup, path);
        assert_eq!(
            r.header("content-security-policy").as_deref(),
            Some(CSP),
            "{path}"
        );
        assert_eq!(
            r.header("x-content-type-options").as_deref(),
            Some("nosniff"),
            "{path}"
        );
        assert_eq!(
            r.header("referrer-policy").as_deref(),
            Some("no-referrer"),
            "{path}"
        );
        assert_eq!(
            r.header("x-frame-options").as_deref(),
            Some("DENY"),
            "{path}"
        );
        assert_eq!(
            r.header("cache-control").as_deref(),
            Some("no-store"),
            "{path}"
        );
        assert!(r.header("set-cookie").is_none(), "{path}");
        assert!(r.header("access-control-allow-origin").is_none(), "{path}");
    }
    // HEAD funciona y no trae cuerpo.
    let head = raw(o.setup, "HEAD", "/tlaku-root.cer", &[]);
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
}

// ---------------------------------------------------------------------------
// Filtros
// ---------------------------------------------------------------------------

#[test]
fn the_install_port_refuses_non_ip_hosts_other_methods_and_other_paths() {
    let o = open();
    // `Host` con un nombre en lugar de una IP (DNS rebinding).
    for path in ["/setup", "/tlaku-root.cer", "/tlaku.mobileconfig"] {
        let r = raw(o.setup, "GET", path, &[("Host", "tlaku.example")]);
        assert_eq!(r.status, 400, "{path}");
    }
    // Otros métodos: no se aceptan, y la respuesta no trae el contenido.
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        for path in ["/setup", "/tlaku-root.cer", "/nope"] {
            let r = raw(o.setup, method, path, &[("X-Requested-With", "tlaku")]);
            assert_eq!(r.status, 405, "{method} {path}");
            assert!(!contains(&r.body, b"<html"), "{method} {path}");
        }
    }
    // Cualquier otra ruta, incluso las del servidor principal, da 404.
    for path in [
        "/",
        "/index.html",
        "/diag.html",
        "/design/ws",
        "/design/pair",
        "/setup/",
        "/Setup",
        "/tlaku.mobileconfig/x",
        "/../etc/passwd",
        "/root.key.pem",
        "/root.crt.der",
    ] {
        assert_eq!(get_raw(o.setup, path).status, 404, "{path}");
    }
}

// ---------------------------------------------------------------------------
// «Guardar certificado…»
// ---------------------------------------------------------------------------

#[test]
fn save_root_writes_the_root_in_der_to_the_chosen_path() {
    let o = open();
    let out = TempDir::new();
    std::fs::create_dir_all(&out.0).unwrap();
    let dest = out.0.join("mi-raiz.cer");
    o.state
        .save_root(&dest, Some(&o.tmp.0))
        .expect("debía poder guardar");
    let bytes = std::fs::read(&dest).unwrap();
    assert_eq!(bytes, root_der(&o.tmp));
    assert_eq!(
        bytes,
        get_raw(o.setup, "/tlaku-root.cer").body,
        "lo mismo que se descarga"
    );
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    assert_eq!(
        Some(fingerprint_hex(&digest)),
        o.status.root_fingerprint,
        "la huella del archivo es la de la API"
    );
    assert_no_key_material(&o.tmp, "el archivo guardado", &bytes);

    // Una ruta que no se puede escribir da un error con texto.
    let err = o
        .state
        .save_root(&out.0.join("no-existe").join("x.cer"), Some(&o.tmp.0))
        .unwrap_err();
    assert!(err.contains("x.cer"), "{err}");
}

#[test]
fn save_root_with_the_server_off_reads_the_stored_root() {
    let tmp = TempDir::new();
    let out = TempDir::new();
    std::fs::create_dir_all(&out.0).unwrap();
    let state = DesignRemoteState::default();
    let dest = out.0.join("a.cer");
    state.save_root(&dest, Some(&tmp.0)).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), root_der(&tmp));
    // Sin carpeta de datos no hay nada que guardar.
    assert!(state.save_root(&out.0.join("b.cer"), None).is_err());
    assert!(!out.0.join("b.cer").exists());
}

// ---------------------------------------------------------------------------
// tls_rejects y tls_trusted_once
// ---------------------------------------------------------------------------

#[test]
fn the_status_counts_the_tablets_that_do_not_trust_the_root_yet() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let on = configure(&state, &https_config(), Some(&tmp.0));
    assert_eq!((on.tls_rejects, on.tls_last_reject_ip.clone()), (0, None));
    // Una «tablet» que no confía en la raíz corta el apretón (alerta `unknown ca`).
    let addr: SocketAddr = format!("127.0.0.1:{}", on.port).parse().unwrap();
    let stranger = RootCa::generate("Otra PC", now()).unwrap();
    assert!(tls_connect(addr, client_config(&[&stranger])).is_err());
    let end = Instant::now() + Duration::from_secs(5);
    let st = loop {
        let st = state.status(loopback());
        if st.tls_rejects > 0 || Instant::now() > end {
            break st;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(st.tls_rejects, 1);
    assert_eq!(st.tls_last_reject_ip.as_deref(), Some("127.0.0.1"));
    assert!(!st.tls_trusted_once, "rechazar no es confiar");
    // Con el servidor apagado, en cero.
    let off = configure(
        &state,
        &DesignConfig {
            enabled: false,
            ..https_config()
        },
        Some(&tmp.0),
    );
    assert_eq!((off.tls_rejects, off.tls_last_reject_ip), (0, None));
}

/// Una tablet empareja y abre el canal por TLS (sin verificar la cadena: la hoja cubre 127.0.0.1).
fn tablet_opens_a_session(st: &DesignStatus) -> TlsWs {
    let addr: SocketAddr = format!("127.0.0.1:{}", st.port).parse().unwrap();
    let code = st
        .pair_url
        .as_deref()
        .unwrap()
        .split("#pair=")
        .nth(1)
        .unwrap();
    let r = pair_tls(addr, accept_any_config(), code);
    assert_eq!(r.status, 200, "{r:?}");
    let cookie = r
        .header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let mut ws = ws_tls(addr, accept_any_config(), &cookie, None).expect("debía entrar");
    assert_eq!(read_json_tls(&mut ws)["event"], "hello");
    ws
}

#[test]
fn trusted_once_turns_on_after_an_https_session_survives_a_restart_and_resets_on_regenerate() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let on = configure(&state, &https_config(), Some(&tmp.0));
    assert!(on.running && !on.tls_trusted_once, "{:?}", on.error);
    assert!(!tmp.0.join("tablet-trusted").exists());

    // Emparejar no basta: hay que abrir el canal.
    let addr: SocketAddr = format!("127.0.0.1:{}", on.port).parse().unwrap();
    let code = on
        .pair_url
        .as_deref()
        .unwrap()
        .split("#pair=")
        .nth(1)
        .unwrap();
    assert_eq!(pair_tls(addr, accept_any_config(), code).status, 200);
    assert!(!state.status(loopback()).tls_trusted_once);

    let ws = tablet_opens_a_session(&state.new_code(loopback()));
    assert!(state.status(loopback()).tls_trusted_once);
    assert!(
        tmp.0.join("tablet-trusted").is_file(),
        "se guarda junto a la raíz"
    );
    drop(ws);

    // Apagar y encender conserva la marca...
    let off = DesignConfig {
        enabled: false,
        ..https_config()
    };
    assert!(!configure(&state, &off, Some(&tmp.0)).tls_trusted_once);
    assert!(configure(&state, &https_config(), Some(&tmp.0)).tls_trusted_once);
    // ...y reiniciar el estado entero (otra ejecución de la app) también.
    let fresh = DesignRemoteState::default();
    assert!(configure(&fresh, &https_config(), Some(&tmp.0)).tls_trusted_once);

    // Regenerar la raíz la borra: las tablets deben instalar la nueva.
    let st = fresh
        .tls_regenerate(
            Arc::new(FakeAssets),
            Arc::new(FakeDoc::new()),
            loopback(),
            0,
            Some(&tmp.0),
        )
        .unwrap();
    assert!(st.running && st.root_regenerated, "{:?}", st.error);
    assert!(!st.tls_trusted_once);
    assert!(!tmp.0.join("tablet-trusted").exists());
    // También con el servidor apagado, y sigue en falso al volver a encender.
    let again = DesignRemoteState::default();
    assert!(configure(&again, &https_config(), Some(&tmp.0)).running);
    let _ws = tablet_opens_a_session(&again.status(loopback()));
    assert!(again.status(loopback()).tls_trusted_once);
    let off_state = DesignRemoteState::default();
    off_state
        .tls_regenerate(
            Arc::new(FakeAssets),
            Arc::new(FakeDoc::new()),
            loopback(),
            0,
            Some(&tmp.0),
        )
        .unwrap();
    assert!(!tmp.0.join("tablet-trusted").exists());
    assert!(!configure(&off_state, &https_config(), Some(&tmp.0)).tls_trusted_once);
}

#[test]
fn http_mode_reports_no_install_fields() {
    let tmp = TempDir::new();
    let state = DesignRemoteState::default();
    let st = configure(
        &state,
        &DesignConfig {
            tls: false,
            ..https_config()
        },
        Some(&tmp.0),
    );
    assert!(st.running && !st.tls);
    assert!(st.setup_url.is_none() && st.setup_qr_svg.is_none() && st.setup_expires_in_s.is_none());
    assert_eq!((st.tls_rejects, st.tls_trusted_once), (0, false));
    assert!(st.tls_last_reject_ip.is_none());
}
