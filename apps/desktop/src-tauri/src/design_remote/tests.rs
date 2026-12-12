//! Pruebas del servidor de diseño de punta a punta: HTTP y WebSocket reales sobre `127.0.0.1`.

use super::dispatch::{ALLOWED, tests::registered_commands};
use super::docsync::{BoxFut, Conn, DocError, DocLink};
use super::pairing::{GRACE, Pairing};
use super::server::{Asset, Assets, DocBus, MAX_INFLIGHT, Server};
use super::{DesignConfig, DesignRemoteState};
use crate::remote::auth::MAX_FAILS;
use crate::remote::net::LocalAddr;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::{HandshakeError, Message, WebSocket};

// ---------------------------------------------------------------------------
// Doble de la interfaz embebida: como Tauri, cae en `index.html` si el archivo no existe
// ---------------------------------------------------------------------------

struct FakeAssets;

impl Assets for FakeAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        let (bytes, mime) = match path {
            "assets/app-1.js" => (b"console.log(1)".to_vec(), "text/javascript"),
            "favicon.svg" => (b"<svg/>".to_vec(), "image/svg+xml"),
            "diag.html" => (b"<!doctype html><title>Diag</title>".to_vec(), "text/html"),
            // Tipos «equivocados» a propósito: el servidor debe fijar los suyos (T3-2). El de Tauri
            // real no conoce `.webmanifest` y lo da como `text/html` (visto en la app compilada).
            "manifest.webmanifest" => (br#"{"name":"Tlaku"}"#.to_vec(), "text/html"),
            "sw.js" => (
                b"self.addEventListener('fetch',()=>{})".to_vec(),
                "application/javascript",
            ),
            "icons/icon-192.png" => (b"\x89PNG".to_vec(), "image/png"),
            // Como Tauri: los bytes de `index.html`, con el tipo adivinado por la ruta pedida.
            _ if path.ends_with(".js") => (
                b"<!doctype html><title>Tlaku</title>".to_vec(),
                "text/javascript",
            ),
            _ => (b"<!doctype html><title>Tlaku</title>".to_vec(), "text/html"),
        };
        Some(Asset {
            bytes,
            mime: mime.to_string(),
        })
    }
}

// ---------------------------------------------------------------------------
// Clientes
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_string())
        })
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("no es JSON ({e}): {}", self.body))
    }
}

fn send(addr: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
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
        req += &format!("Content-Length: {}\r\n", body.len());
    }
    req += "\r\n";
    req += body;
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    // Cuerpo con `Transfer-Encoding: chunked`: las respuestas JSON de axum llevan Content-Length.
    Resp {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

fn get(addr: SocketAddr, path: &str) -> Resp {
    send(addr, "GET", path, &[], "")
}

/// Canjea un código y devuelve la cookie lista para mandar (`tlaku_design=...`).
fn pair(addr: SocketAddr, code: &str) -> Result<String, Resp> {
    let r = send(
        addr,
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
    );
    if r.status != 200 {
        return Err(r);
    }
    let set = r.header("set-cookie").expect("debía poner la cookie");
    Ok(set.split(';').next().unwrap().to_string())
}

type Ws = WebSocket<TcpStream>;

/// Abre el WebSocket. En el rechazo del "upgrade" devuelve el estado HTTP y el cuerpo.
fn ws_open(
    addr: SocketAddr,
    cookie: Option<&str>,
    origin: Option<&str>,
) -> Result<Ws, (u16, String)> {
    let stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut req = format!("ws://{addr}/design/ws")
        .into_client_request()
        .unwrap();
    if let Some(c) = cookie {
        req.headers_mut().insert("Cookie", c.parse().unwrap());
    }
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

/// Abre el canal y lee su primer mensaje: `Ok` si es `hello`; si no, el evento con el que el
/// servidor rechazó (`unauthorized` o `busy`), comprobando que además cierra con su código.
fn enter(addr: SocketAddr, cookie: Option<&str>) -> Result<Ws, Value> {
    let mut ws = ws_open(addr, cookie, None).expect("el upgrade debía aceptarse");
    let first = read_json(&mut ws);
    if first["event"] == "hello" {
        return Ok(ws);
    }
    match ws.read() {
        Ok(Message::Close(Some(frame))) => {
            let expected = if first["event"] == "busy" { 4409 } else { 4401 };
            assert_eq!(u16::from(frame.code), expected, "{first}");
        }
        other => panic!("debía cerrar el canal: {other:?}"),
    }
    Err(first)
}

fn read_json(ws: &mut Ws) -> Value {
    loop {
        match ws.read().expect("el WebSocket debía responder") {
            Message::Text(t) => return serde_json::from_str(t.as_str()).unwrap(),
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("mensaje inesperado: {other:?}"),
        }
    }
}

fn call(ws: &mut Ws, id: impl Into<Value>, cmd: &str, args: Value) -> Value {
    let id: Value = id.into();
    ws.send(Message::text(
        json!({ "id": id, "cmd": cmd, "args": args }).to_string(),
    ))
    .unwrap();
    let v = read_json(ws);
    assert_eq!(v["id"], id, "{v}");
    v
}

/// Un servidor con su estado de emparejamiento.
fn start() -> (Server, Arc<Pairing>, SocketAddr) {
    let (s, p, a, _) = start_doc(Arc::new(FakeDoc::new()));
    (s, p, a)
}

/// Un servidor cuya «ventana» es `doc`; devuelve también el bus de eventos.
fn start_doc(doc: Arc<FakeDoc>) -> (Server, Arc<Pairing>, SocketAddr, DocBus) {
    let pairing = Arc::new(Pairing::new());
    let bus = DocBus::new(doc);
    let server = Server::start(
        pairing.clone(),
        Arc::new(FakeAssets),
        bus.clone(),
        "127.0.0.1:0".parse().unwrap(),
        None,
    )
    .unwrap();
    let addr = server.addr();
    (server, pairing, addr, bus)
}

// ---------------------------------------------------------------------------
// Doble de la ventana de la computadora: lo que haría `features/mcpLive` + `features/tablet`
// ---------------------------------------------------------------------------

/// Una pestaña `t1` con un documento que trae rutas del disco, y las reglas que aplica la ventana:
/// conflicto por revisión y `job_running`. Anota cada petición que recibe.
struct FakeDoc {
    calls: Mutex<Vec<(String, Value)>>,
    revision: AtomicU64,
    job_running: AtomicBool,
    silent: AtomicBool,
}

impl FakeDoc {
    fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            revision: AtomicU64::new(7),
            job_running: AtomicBool::new(false),
            silent: AtomicBool::new(false),
        }
    }

    fn calls(&self) -> Vec<(String, Value)> {
        self.calls.lock().unwrap().clone()
    }
}

/// El documento de la pestaña, con las rutas de la computadora que la tablet no debe ver.
fn desk_document() -> Value {
    json!({
        "version": 2,
        "objects": [
            { "id": "rect", "layer": "#000000", "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
              "kind": { "type": "vector", "paths": [] }, "locked": false, "hidden": false, "group": null },
            { "id": "foto", "layer": "#000000", "transform": [1.0, 0.0, 0.0, 1.0, 5.0, 5.0],
              "kind": { "type": "image", "source_path": "/Users/yo/Secreto/foto.png",
                        "width_px": 4, "height_px": 4, "size_mm": [10.0, 10.0] },
              "locked": false, "hidden": false, "group": null },
        ],
        "layers": [],
        "device_id": null,
        "variable_text": { "csv_path": "/Users/yo/Secreto/datos.csv",
                           "sources": [ { "name": "main", "path": "/Users/yo/Secreto/datos.csv" } ] }
    })
}

impl DocLink for FakeDoc {
    fn request(&self, method: &'static str, params: Value) -> BoxFut<Result<Value, DocError>> {
        self.calls
            .lock()
            .unwrap()
            .push((method.to_string(), params.clone()));
        let revision = self.revision.load(Ordering::SeqCst);
        let silent = self.silent.load(Ordering::SeqCst);
        let job = self.job_running.load(Ordering::SeqCst);
        let bump = &self.revision;
        let out = match method {
            "get_document" => {
                let wanted = params.get("tab_id").and_then(Value::as_str).unwrap_or("t1");
                if wanted != "t1" {
                    Err(("not_found", None))
                } else {
                    Ok(json!({
                        "tab_id": "t1", "name": "plano.tlaku", "path": "/Users/yo/Secreto/plano.tlaku",
                        "revision": revision, "document": desk_document(),
                        "device": { "id": "d1", "name": "Mi láser", "bed": [400.0, 300.0], "origin": "bottom_left" },
                    }))
                }
            }
            "get_device" => Ok(json!({ "device": super::docsync::tests::dirty_device_json() })),
            "tablet_apply_document" => {
                if job {
                    Err(("job_running", None))
                } else if params["base_revision"] != json!(revision) {
                    Err(("conflict", Some(json!({ "current_revision": revision }))))
                } else {
                    Ok(json!({ "revision": bump.fetch_add(1, Ordering::SeqCst) + 1 }))
                }
            }
            _ => Err(("bad_request", None)),
        };
        Box::pin(async move {
            if silent {
                // La ventana no contesta nunca: la prueba no espera, solo no se resuelve.
                std::future::pending::<()>().await;
            }
            out.map_err(|(code, data)| DocError {
                code: code.into(),
                message: format!("fake {code}"),
                data,
            })
        })
    }
}

fn conn() -> Arc<Conn> {
    Arc::new(Conn::new(Arc::new(FakeDoc::new())))
}

/// Empareja una tablet nueva y devuelve su cookie.
fn paired_cookie(p: &Pairing, addr: SocketAddr) -> String {
    let (code, _) = p.new_code(Instant::now());
    pair(addr, &code).unwrap_or_else(|r| panic!("no emparejó: {} {}", r.status, r.body))
}

// ---------------------------------------------------------------------------
// Interfaz estática y filtros de red
// ---------------------------------------------------------------------------

#[test]
fn serves_the_interface_with_hardened_headers() {
    let (_s, _p, addr) = start();
    let r = get(addr, "/");
    assert_eq!(r.status, 200);
    assert!(r.body.contains("<title>Tlaku</title>"));
    assert_eq!(r.header("content-type").as_deref(), Some("text/html"));
    assert_eq!(r.header("cache-control").as_deref(), Some("no-store"));
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert_eq!(r.header("referrer-policy").as_deref(), Some("no-referrer"));
    assert!(
        r.header("access-control-allow-origin").is_none(),
        "sin CORS"
    );
    let csp = r.header("content-security-policy").unwrap();
    assert!(
        csp.contains(&format!("connect-src 'self' ws://{addr}")),
        "{csp}"
    );
    assert!(csp.contains("script-src 'self';"), "{csp}");
    assert!(!csp.contains("unsafe-eval"));

    let js = get(addr, "/assets/app-1.js");
    assert_eq!(js.status, 200);
    assert!(js.header("cache-control").unwrap().contains("max-age"));
    assert_eq!(get(addr, "/favicon.svg").status, 200);
}

#[test]
fn diag_html_is_served_and_no_other_html_page_is() {
    let (_s, _p, addr) = start();
    let r = get(addr, "/diag.html");
    assert_eq!(r.status, 200);
    assert_eq!(r.header("content-type").as_deref(), Some("text/html"));
    assert!(r.body.contains("<title>Diag</title>"), "{}", r.body);
    // Sin sesión y con las mismas cabeceras de seguridad que `index.html`.
    assert_eq!(r.header("cache-control").as_deref(), Some("no-store"));
    let csp = r.header("content-security-policy").unwrap();
    assert!(
        csp.contains("default-src 'none'") && csp.contains(&format!("ws://{addr}")),
        "{csp}"
    );
    assert_eq!(get(addr, "/diag.html").body, r.body);
    // Cualquier otro `.html` sigue dando 404 (el motor de Tauri caería en `index.html`).
    for other in [
        "/otra.html",
        "/diag2.html",
        "/assets/diag.html",
        "/x/index.html",
    ] {
        assert_eq!(get(addr, other).status, 404, "{other}");
    }
}

#[test]
fn a_missing_file_is_404_not_the_page() {
    let (_s, _p, addr) = start();
    // Tauri cae en `index.html` para cualquier ruta; un script que falta no debe devolver HTML.
    assert_eq!(get(addr, "/assets/missing.js").status, 404);
    assert_eq!(get(addr, "/design/otra-cosa").status, 404);
}

#[test]
fn paths_cannot_escape_the_interface() {
    let (_s, _p, addr) = start();
    for bad in [
        "/../etc/passwd",
        "/assets/../../secret",
        "/%2e%2e/secret",
        "/assets/%2e%2e/x",
        "/a%5cb",
        "/..%2fsecret",
    ] {
        let r = get(addr, bad);
        assert!(
            r.status == 404 || r.status == 400,
            "{bad} -> {} {}",
            r.status,
            r.body
        );
        assert!(!r.body.contains("Tlaku"), "{bad} devolvió la página");
    }
}

#[test]
fn the_host_must_be_an_ip_and_the_origin_must_be_ours() {
    let (_s, p, addr) = start();
    let r = send(addr, "GET", "/", &[("Host", "evil.example:80")], "");
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["code"], "bad_host");
    let r = send(addr, "GET", "/", &[("Origin", "http://evil.example")], "");
    assert_eq!(r.status, 403);
    assert_eq!(r.json()["code"], "bad_origin");
    // Sin la marca de la página, un POST (aunque traiga un código bueno) no entra.
    let (code, _) = p.new_code(Instant::now());
    let r = send(
        addr,
        "POST",
        "/design/pair",
        &[],
        &json!({ "code": code }).to_string(),
    );
    assert_eq!(r.status, 403);
    // Y un origen ajeno tampoco, con la marca puesta.
    let r = send(
        addr,
        "POST",
        "/design/pair",
        &[("X-Requested-With", "x"), ("Origin", "http://evil.example")],
        &json!({ "code": code }).to_string(),
    );
    assert_eq!(r.status, 403);
    // El código no se gastó con esos intentos.
    assert!(pair(addr, &code).is_ok());
}

#[test]
fn a_websocket_from_another_site_is_refused() {
    let (_s, p, addr) = start();
    let cookie = paired_cookie(&p, addr);
    let err = ws_open(addr, Some(&cookie), Some("http://evil.example")).unwrap_err();
    assert_eq!(err.0, 403);
    assert!(ws_open(addr, Some(&cookie), Some(&format!("http://{addr}"))).is_ok());
}

// ---------------------------------------------------------------------------
// Emparejamiento
// ---------------------------------------------------------------------------

#[test]
fn a_code_pairs_once() {
    let (_s, p, addr) = start();
    let (code, _) = p.new_code(Instant::now());
    let r = pair(addr, "no-es-el-codigo").unwrap_err();
    assert_eq!(r.status, 401);
    assert_eq!(r.json()["code"], "bad_code");
    let cookie = pair(addr, &code).unwrap();
    assert!(cookie.starts_with("tlaku_design="));
    // La cookie va con HttpOnly y SameSite=Strict.
    let again = pair(addr, &code).unwrap_err();
    assert_eq!(again.status, 401, "el código es de un solo uso");
}

#[test]
fn the_session_cookie_is_httponly_and_strict() {
    let (_s, p, addr) = start();
    let (code, _) = p.new_code(Instant::now());
    let r = send(
        addr,
        "POST",
        "/design/pair",
        &[("X-Requested-With", "x")],
        &json!({ "code": code }).to_string(),
    );
    assert_eq!(r.status, 200);
    let set = r.header("set-cookie").unwrap();
    assert!(
        set.contains("HttpOnly") && set.contains("SameSite=Strict"),
        "{set}"
    );
    assert_eq!(r.json()["protocol"], 1);
}

#[test]
fn an_expired_code_is_rejected_over_http() {
    let (_s, p, addr) = start();
    // Un código vencido no se puede fabricar sin esperar 2 minutos; se prueba con otro anulado.
    let (old, _) = p.new_code(Instant::now());
    let (_new, _) = p.new_code(Instant::now());
    assert_eq!(pair(addr, &old).unwrap_err().status, 401);
    // Sin ningún código vigente tampoco hay forma de entrar.
    p.revoke_all();
    assert_eq!(pair(addr, &old).unwrap_err().status, 401);
}

#[test]
fn repeated_wrong_codes_lock_the_address() {
    let (_s, p, addr) = start();
    let (code, _) = p.new_code(Instant::now());
    for _ in 0..MAX_FAILS {
        assert_eq!(pair(addr, "mal").unwrap_err().status, 401);
    }
    let r = pair(addr, &code).unwrap_err();
    assert_eq!(r.status, 429, "{}", r.body);
    assert!(r.header("retry-after").is_some());
}

#[test]
fn a_huge_pair_body_is_refused() {
    let (_s, _p, addr) = start();
    let big = format!("{{\"code\":\"{}\"}}", "a".repeat(10_000));
    let r = send(
        addr,
        "POST",
        "/design/pair",
        &[("X-Requested-With", "x")],
        &big,
    );
    assert!(r.status == 413 || r.status == 400, "{}", r.status);
}

// ---------------------------------------------------------------------------
// WebSocket: autenticación, lista blanca y candado
// ---------------------------------------------------------------------------

#[test]
fn the_websocket_needs_a_session() {
    let (_s, _p, addr) = start();
    for cookie in [
        None,
        Some("tlaku_design=inventada"),
        // La cookie del control remoto del celular no vale aquí.
        Some("tlaku_session=abc"),
    ] {
        let event = enter(addr, cookie).unwrap_err();
        assert_eq!(event["event"], "unauthorized", "{cookie:?}");
    }
}

#[test]
fn hello_and_an_allowed_command() {
    let (_s, p, addr) = start();
    let cookie = paired_cookie(&p, addr);
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    let hello = read_json(&mut ws);
    assert_eq!(hello["event"], "hello");
    assert_eq!(hello["protocol"], 1);
    let r = call(&mut ws, 1, "list_generators", Value::Null);
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["result"].as_array().is_some_and(|a| !a.is_empty()));
    let r = call(
        &mut ws,
        "dos",
        "freehand_fit",
        json!({
            "points": [[0.0, 0.0], [4.0, 0.0], [8.0, 0.0]],
            "options": { "tolerance": 0.1 }
        }),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["result"]["path"].is_object() || r["result"]["path"].is_array());
    let r = call(&mut ws, 3, "generate_code", json!({ "spec": 5 }));
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "bad_args");
}

#[test]
fn every_registered_command_outside_the_list_is_forbidden_over_the_wire() {
    let (_s, p, addr) = start();
    let cookie = paired_cookie(&p, addr);
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    read_json(&mut ws);
    let all = registered_commands();
    let mut id = 100;
    let mut forbidden = 0;
    for name in all.iter().filter(|n| !ALLOWED.contains(&n.as_str())) {
        id += 1;
        // Con argumentos «peligrosos» a propósito: nada debe ejecutarse.
        let r = call(
            &mut ws,
            id,
            name,
            json!({ "path": "/etc/passwd", "port": "virtual:falcon2", "command": "$H" }),
        );
        assert_eq!(r["ok"], false, "{name}: {r}");
        assert_eq!(r["error"]["code"], "forbidden", "{name}: {r}");
        forbidden += 1;
    }
    assert_eq!(forbidden, all.len() - ALLOWED.len());
    // Y el cierre sigue abierto: se puede seguir pidiendo lo permitido.
    assert_eq!(
        call(&mut ws, 9000, "list_generators", Value::Null)["ok"],
        true
    );
}

#[test]
fn malformed_messages_get_clear_errors() {
    let (_s, p, addr) = start();
    let cookie = paired_cookie(&p, addr);
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    read_json(&mut ws);
    for (raw, code) in [
        ("no es json", "bad_request"),
        (r#"{"cmd":"list_generators"}"#, "bad_request"),
        (r#"{"id":1.5,"cmd":"list_generators"}"#, "bad_request"),
        (r#"{"id":1}"#, "bad_request"),
        (r#"{"id":1,"cmd":7}"#, "bad_request"),
    ] {
        ws.send(Message::text(raw)).unwrap();
        let r = read_json(&mut ws);
        assert_eq!(r["ok"], false, "{raw}");
        assert_eq!(r["error"]["code"], code, "{raw}: {r}");
    }
    ws.send(Message::binary(vec![1, 2, 3])).unwrap();
    assert_eq!(read_json(&mut ws)["error"]["code"], "bad_request");
}

#[test]
fn only_one_editor_at_a_time() {
    let (_s, p, addr) = start();
    let a = paired_cookie(&p, addr);
    let b = paired_cookie(&p, addr);
    let mut wa = enter(addr, Some(&a)).unwrap();
    // La segunda tablet recibe `busy` con quién edita y el canal se cierra.
    let busy = enter(addr, Some(&b)).unwrap_err();
    assert_eq!(busy["event"], "busy");
    assert_eq!(busy["holder"], "iPad · Safari");
    assert!(busy["message"].as_str().unwrap().contains("iPad · Safari"));
    // La primera sigue trabajando.
    assert_eq!(call(&mut wa, 1, "list_generators", Value::Null)["ok"], true);
}

#[test]
fn the_lock_survives_a_dropped_connection_for_a_while() {
    let (_s, p, addr) = start();
    let a = paired_cookie(&p, addr);
    let b = paired_cookie(&p, addr);
    let wa = enter(addr, Some(&a)).unwrap();
    drop(wa);
    // Espera a que el servidor note el cierre.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let editor = p
            .views(Instant::now())
            .iter()
            .any(|v| v.editor && !v.connected);
        if editor {
            break;
        }
        assert!(Instant::now() < deadline, "el servidor no notó el cierre");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Dentro de la gracia la otra tablet sigue sin poder entrar, y la misma puede volver.
    assert_eq!(enter(addr, Some(&b)).unwrap_err()["event"], "busy");
    assert!(enter(addr, Some(&a)).is_ok());
    assert!(GRACE.as_secs() >= 10);
}

#[test]
fn kicking_the_editor_closes_its_channel_and_frees_the_lock() {
    let (_s, p, addr) = start();
    let a = paired_cookie(&p, addr);
    let b = paired_cookie(&p, addr);
    let mut wa = ws_open(addr, Some(&a), None).unwrap();
    read_json(&mut wa);
    let id = p
        .views(Instant::now())
        .into_iter()
        .find(|v| v.editor)
        .unwrap()
        .id;
    assert!(p.kick(&id));
    let bye = read_json(&mut wa);
    assert_eq!(bye["event"], "closed");
    assert_eq!(bye["reason"], "revoked");
    // La sesión expulsada ya no entra y la otra tablet sí.
    assert_eq!(enter(addr, Some(&a)).unwrap_err()["event"], "unauthorized");
    assert!(enter(addr, Some(&b)).is_ok());
}

#[test]
fn a_new_connection_of_the_same_session_replaces_the_old_one() {
    let (_s, p, addr) = start();
    let a = paired_cookie(&p, addr);
    let mut w1 = ws_open(addr, Some(&a), None).unwrap();
    read_json(&mut w1);
    let mut w2 = ws_open(addr, Some(&a), None).unwrap();
    assert_eq!(read_json(&mut w2)["event"], "hello");
    let bye = read_json(&mut w1);
    assert_eq!(bye["event"], "closed");
    assert_eq!(call(&mut w2, 1, "list_generators", Value::Null)["ok"], true);
}

#[test]
fn revoking_everything_disconnects_the_editor() {
    let (_s, p, addr) = start();
    let a = paired_cookie(&p, addr);
    let mut wa = ws_open(addr, Some(&a), None).unwrap();
    read_json(&mut wa);
    p.revoke_all();
    assert_eq!(read_json(&mut wa)["event"], "closed");
}

#[test]
fn too_many_commands_in_flight_are_refused() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let inflight = Arc::new(AtomicUsize::new(MAX_INFLIGHT));
    super::server::handle_text(
        &json!({ "id": 7, "cmd": "list_generators" }).to_string(),
        &tx,
        &inflight,
        &conn(),
    );
    let r = rx.try_recv().unwrap();
    assert_eq!(r["id"], 7);
    assert_eq!(r["error"]["code"], "too_many_requests");
    assert_eq!(inflight.load(Ordering::SeqCst), MAX_INFLIGHT);
    // Lo prohibido responde aunque no quede cupo.
    super::server::handle_text(
        &json!({ "id": 8, "cmd": "start_job" }).to_string(),
        &tx,
        &inflight,
        &conn(),
    );
    assert_eq!(rx.try_recv().unwrap()["error"]["code"], "forbidden");
}

// ---------------------------------------------------------------------------
// Estado que maneja la ventana de la PC
// ---------------------------------------------------------------------------

fn loopback() -> Vec<LocalAddr> {
    vec![LocalAddr {
        ip: "127.0.0.1".into(),
        name: "lo".into(),
        recommended: true,
    }]
}

fn enabled() -> DesignConfig {
    DesignConfig {
        enabled: true,
        ip: None,
        // Las pruebas de T2 siguen en HTTP; las de HTTPS están en `tests/tls_mode.rs`.
        tls: false,
    }
}

#[test]
fn the_state_starts_pairs_and_stops() {
    let state = DesignRemoteState::default();
    let off = state.status(loopback());
    assert!(!off.running && off.pair_url.is_none() && off.error.is_none());

    let on = state.configure(
        &enabled(),
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        loopback(),
        0,
        None,
    );
    assert!(on.running, "{:?}", on.error);
    let url = on.pair_url.clone().expect("debe haber QR");
    assert!(
        url.starts_with(&format!("http://127.0.0.1:{}/#pair=", on.port)),
        "{url}"
    );
    assert!(on.qr_svg.as_deref().is_some_and(|s| s.starts_with("<svg")));
    assert!(on.code_expires_in_s.is_some_and(|s| s > 100));
    assert!(on.editor.is_none() && on.sessions.is_empty());

    // Se empareja con el código del QR, abre el canal y la PC ve quién edita.
    let addr: SocketAddr = format!("127.0.0.1:{}", on.port).parse().unwrap();
    let code = url.split("#pair=").nth(1).unwrap();
    let cookie = pair(addr, code).unwrap();
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    read_json(&mut ws);
    let st = state.status(loopback());
    assert!(st.pair_url.is_none(), "el código se gastó");
    assert_eq!(st.sessions.len(), 1);
    assert_eq!(st.editor.as_ref().unwrap().label, "iPad · Safari");

    // Código nuevo para otra tablet.
    let st = state.new_code(loopback());
    assert!(st.pair_url.is_some());
    assert_ne!(st.pair_url.as_deref(), Some(url.as_str()));

    // Expulsarla desde la PC cierra su canal.
    assert!(state.kick(&st.sessions[0].id));
    assert_eq!(read_json(&mut ws)["event"], "closed");

    // Apagar libera el puerto y deja fuera a todos.
    let off = state.configure(
        &DesignConfig {
            enabled: false,
            ip: None,
            tls: false,
        },
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        loopback(),
        0,
        None,
    );
    assert!(!off.running && off.sessions.is_empty());
    // No se comprueba que el puerto quede cerrado conectándose a él: las demás pruebas corren en
    // paralelo y el sistema puede darle ese mismo puerto a otro servidor de prueba al instante.
    let _ = addr;
}

#[test]
fn without_a_local_network_it_reports_why() {
    let state = DesignRemoteState::default();
    let st = state.configure(
        &enabled(),
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        Vec::new(),
        0,
        None,
    );
    assert!(!st.running);
    assert!(st.error.is_some_and(|e| !e.is_empty()));
}

#[test]
fn a_busy_preferred_port_falls_back_to_a_free_one() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let state = DesignRemoteState::default();
    let st = state.configure(
        &enabled(),
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        loopback(),
        port,
        None,
    );
    assert!(st.running, "{:?}", st.error);
    assert_ne!(st.port, port);
}

// ---------------------------------------------------------------------------
// Sincronizar el documento (T2b-1)
// ---------------------------------------------------------------------------

/// Una tablet emparejada con el canal abierto (`hello` ya leído).
fn tablet(addr: SocketAddr, p: &Pairing) -> Ws {
    let cookie = paired_cookie(p, addr);
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    assert_eq!(read_json(&mut ws)["event"], "hello");
    ws
}

fn all_text(v: &Value) -> String {
    v.to_string()
}

#[test]
fn get_document_returns_the_active_tab_without_any_disk_path() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let r = call(&mut ws, 1, "get_document", json!({}));
    assert_eq!(r["ok"], true, "{r}");
    let res = &r["result"];
    assert_eq!(res["tab_id"], "t1");
    assert_eq!(res["revision"], 7);
    assert_eq!(res["name"], "plano.tlaku");
    assert_eq!(res["device"]["bed"][0], 400.0);
    assert!(
        res.get("path").is_none(),
        "la ruta de la pestaña no sale: {res}"
    );
    // Ninguna ruta del disco viaja a la tablet, en ningún campo.
    assert!(!all_text(&r).contains("/Users/yo"), "{r}");
    assert!(!all_text(&r).contains("Secreto"), "{r}");
    // Pero el resto del diseño sí.
    assert_eq!(res["document"]["objects"].as_array().unwrap().len(), 2);
    assert_eq!(res["document"]["objects"][1]["kind"]["width_px"], 4);
    // Sin `tab_id` se pidió la activa; la ventana recibió exactamente eso.
    assert_eq!(doc.calls(), vec![("get_document".to_string(), json!({}))]);
}

#[test]
fn get_document_for_an_unknown_tab_is_not_found() {
    let (_s, p, addr, _) = start_doc(Arc::new(FakeDoc::new()));
    let mut ws = tablet(addr, &p);
    let r = call(&mut ws, 1, "get_document", json!({ "tab_id": "zzz" }));
    assert_eq!(r["error"]["code"], "not_found", "{r}");
    // Un tab_id mal tipado se rechaza antes de molestar a la ventana.
    let r = call(&mut ws, 2, "get_document", json!({ "tab_id": 5 }));
    assert_eq!(r["error"]["code"], "bad_args", "{r}");
}

/// El documento tal como lo manda la tablet: el que recibió, con un cambio.
fn edited(from: &Value) -> Value {
    let mut d = from["result"]["document"].clone();
    d["notes"] = json!("hecho en la tablet");
    d
}

#[test]
fn apply_document_bumps_the_revision_and_reaches_the_window_clean() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let got = call(&mut ws, 1, "get_document", json!({}));
    let r = call(
        &mut ws,
        2,
        "apply_document",
        json!({ "tab_id": "t1", "base_revision": 7, "label": "  trazo   libre ", "document": edited(&got) }),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["revision"], 8);
    let calls = doc.calls();
    let (method, params) = calls.last().unwrap();
    assert_eq!(method, "tablet_apply_document");
    assert_eq!(params["label"], "trazo libre");
    assert_eq!(params["base_revision"], 7);
    assert_eq!(params["document"]["notes"], "hecho en la tablet");
    // Lo que llega a la ventana pasó por la lectura del motor y no trae rutas.
    assert!(!all_text(params).contains("/Users/yo"), "{params}");
}

#[test]
fn a_stale_revision_is_a_conflict_that_says_the_current_one() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let got = call(&mut ws, 1, "get_document", json!({}));
    // La computadora cambió mientras tanto.
    doc.revision.store(9, Ordering::SeqCst);
    let r = call(
        &mut ws,
        2,
        "apply_document",
        json!({ "tab_id": "t1", "base_revision": 7, "label": "x", "document": edited(&got) }),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "conflict", "{r}");
    assert_eq!(r["error"]["data"]["current_revision"], 9);
}

#[test]
fn a_tab_with_a_running_job_cannot_be_changed_from_the_tablet() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let got = call(&mut ws, 1, "get_document", json!({}));
    doc.job_running.store(true, Ordering::SeqCst);
    let r = call(
        &mut ws,
        2,
        "apply_document",
        json!({ "tab_id": "t1", "base_revision": 7, "label": "x", "document": edited(&got) }),
    );
    assert_eq!(r["error"]["code"], "job_running", "{r}");
    assert_eq!(doc.revision.load(Ordering::SeqCst), 7);
}

#[test]
fn a_document_that_brings_a_disk_path_never_reaches_the_window() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let got = call(&mut ws, 1, "get_document", json!({}));
    let calls_before = doc.calls().len();
    type Patch = Box<dyn Fn(&mut Value)>;
    let patches: Vec<(&str, Patch)> = vec![
        (
            "imagen",
            Box::new(|d| d["objects"][1]["kind"]["source_path"] = json!("/etc/passwd")),
        ),
        (
            "csv",
            Box::new(|d| d["variable_text"]["csv_path"] = json!("/etc/hosts")),
        ),
        (
            "fuente",
            Box::new(|d| d["variable_text"]["sources"][0]["path"] = json!("../../secreto.csv")),
        ),
        (
            "plantilla",
            Box::new(|d| {
                d["objects"][1]["kind"]["variable"] =
                    json!({ "source": "/etc/{csv:x}", "fit": "contain" })
            }),
        ),
    ];
    for (what, patch) in patches {
        let mut d = edited(&got);
        patch(&mut d);
        let r = call(
            &mut ws,
            10,
            "apply_document",
            json!({ "tab_id": "t1", "base_revision": 7, "label": "x", "document": d }),
        );
        assert_eq!(r["ok"], false, "{what}: {r}");
        assert_eq!(r["error"]["code"], "invalid", "{what}: {r}");
    }
    assert_eq!(
        doc.calls().len(),
        calls_before,
        "la ventana no debió enterarse"
    );
    assert_eq!(doc.revision.load(Ordering::SeqCst), 7);
}

#[test]
fn apply_only_works_on_the_tab_this_connection_loaded() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let body = json!({ "version": 2, "objects": [], "layers": [] });
    // Sin haber cargado nada.
    let r = call(
        &mut ws,
        1,
        "apply_document",
        json!({ "tab_id": "t1", "base_revision": 7, "label": "x", "document": body }),
    );
    assert_eq!(r["error"]["code"], "bad_request", "{r}");
    call(&mut ws, 2, "get_document", json!({}));
    // Otra pestaña distinta de la cargada.
    let r = call(
        &mut ws,
        3,
        "apply_document",
        json!({ "tab_id": "t2", "base_revision": 0, "label": "x", "document": body }),
    );
    assert_eq!(r["error"]["code"], "bad_request", "{r}");
    assert!(
        doc.calls()
            .iter()
            .all(|(m, _)| m != "tablet_apply_document")
    );
}

#[test]
fn malformed_sync_messages_are_refused_before_the_window() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    call(&mut ws, 1, "get_document", json!({}));
    for (i, args) in [
        json!({}),
        json!({ "tab_id": "t1" }),
        json!({ "tab_id": "t1", "base_revision": "7", "label": "x", "document": {} }),
        json!({ "tab_id": "t1", "base_revision": 7, "label": "x", "document": "texto" }),
        json!({ "tab_id": "t1", "base_revision": 7, "label": "x", "document": { "version": 99 } }),
    ]
    .into_iter()
    .enumerate()
    {
        let r = call(&mut ws, 20 + i as u64, "apply_document", args);
        assert_eq!(r["ok"], false, "{r}");
        assert!(
            ["bad_args", "invalid"].contains(&r["error"]["code"].as_str().unwrap()),
            "{r}"
        );
    }
    assert!(
        doc.calls()
            .iter()
            .all(|(m, _)| m != "tablet_apply_document")
    );
}

#[test]
fn a_window_that_never_answers_does_not_freeze_the_channel() {
    let doc = Arc::new(FakeDoc::new());
    doc.silent.store(true, Ordering::SeqCst);
    let (_s, p, addr, _) = start_doc(doc);
    let mut ws = tablet(addr, &p);
    ws.send(Message::text(
        json!({ "id": 1, "cmd": "get_document", "args": {} }).to_string(),
    ))
    .unwrap();
    // Mientras esa petición espera, el canal sigue atendiendo lo demás.
    assert_eq!(call(&mut ws, 2, "list_generators", Value::Null)["ok"], true);
}

#[test]
fn document_events_reach_only_the_tablet_that_loaded_that_tab() {
    let (_s, p, addr, bus) = start_doc(Arc::new(FakeDoc::new()));
    let mut ws = tablet(addr, &p);
    // Antes de cargar nada, no recibe avisos de ninguna pestaña.
    bus.events
        .send(super::docsync::document_event("t1", 8))
        .unwrap();
    let got = call(&mut ws, 1, "get_document", json!({}));
    assert_eq!(
        got["ok"], true,
        "el primer mensaje debe ser la respuesta, no un aviso: {got}"
    );
    // Ya cargada `t1`: los de otra pestaña no llegan, los de `t1` sí.
    bus.events
        .send(super::docsync::document_event("t9", 1))
        .unwrap();
    bus.events
        .send(super::docsync::document_event("t1", 12))
        .unwrap();
    let ev = read_json(&mut ws);
    assert_eq!(ev["event"], "document", "{ev}");
    assert_eq!(ev["tab_id"], "t1");
    assert_eq!(ev["revision"], 12);
}

#[test]
fn the_state_tells_whether_a_tablet_is_listening_and_closes_with_it() {
    let state = DesignRemoteState::default();
    assert!(!state.notify_document("t1", 1), "apagado: nadie escucha");
    let on = state.configure(
        &enabled(),
        Arc::new(FakeAssets),
        Arc::new(FakeDoc::new()),
        loopback(),
        0,
        None,
    );
    assert!(on.running);
    assert!(!state.notify_document("t1", 1), "sin tablets conectadas");
    let addr: SocketAddr = format!("127.0.0.1:{}", on.port).parse().unwrap();
    let code = on.pair_url.unwrap();
    let cookie = pair(addr, code.split("#pair=").nth(1).unwrap()).unwrap();
    let mut ws = ws_open(addr, Some(&cookie), None).unwrap();
    read_json(&mut ws);
    call(&mut ws, 1, "get_document", json!({}));
    assert!(state.notify_document("t1", 30));
    let ev = read_json(&mut ws);
    assert_eq!(
        (ev["event"].as_str(), ev["revision"].as_u64()),
        (Some("document"), Some(30))
    );
}

#[test]
fn replies_from_the_window_find_their_waiting_request() {
    use crate::mcp_bridge::protocol::UiReply;
    let state = DesignRemoteState::default();
    let reply: UiReply = serde_json::from_value(json!({ "result": { "revision": 1 } })).unwrap();
    assert!(!state.reply(99, reply), "nadie esperaba la 99");
}

// --- idioma de los errores ---

#[test]
fn errors_come_back_in_the_language_the_tablet_greeted_with() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    let say = |ws: &mut Ws, lang: Option<&str>, id: u64| {
        if let Some(l) = lang {
            ws.send(Message::text(
                json!({ "event": "hello", "lang": l }).to_string(),
            ))
            .unwrap();
        }
        call(ws, id, "start_job", json!({}))["error"]["message"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let en = say(&mut ws, Some("en"), 1);
    assert!(en.contains("is not available from the tablet"), "{en}");
    let es = say(&mut ws, Some("es"), 2);
    assert!(es.contains("no está disponible desde la tablet"), "{es}");
    // Un idioma que no existe se ignora: queda el anterior.
    let still = say(&mut ws, Some("fr"), 3);
    assert_eq!(still, es);
    // Y los errores de argumentos del comando también.
    ws.send(Message::text(
        json!({ "event": "hello", "lang": "en" }).to_string(),
    ))
    .unwrap();
    let r = call(&mut ws, 4, "generate_code", json!({ "spec": 7 }));
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Invalid arguments"),
        "{r}"
    );
}

// --- calco por bytes ---

fn png_square() -> String {
    use base64::Engine as _;
    let mut img = image::GrayImage::from_pixel(64, 64, image::Luma([255]));
    for y in 16..48 {
        for x in 16..48 {
            img.put_pixel(x, y, image::Luma([0]));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    base64::engine::general_purpose::STANDARD.encode(out.into_inner())
}

fn trace_args(data: &str) -> Value {
    json!({ "data": data, "settings": {
        "threshold": 0.5, "invert": false, "blur_px": 0.0, "speckle_px": 1,
        "corner_threshold_deg": 60.0, "smoothing": 0.2, "mode": "spline" },
        "size_mm": [40.0, 40.0] })
}

#[test]
fn the_tablet_can_trace_an_image_sent_as_bytes() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    let r = call(&mut ws, 1, "trace_image_bytes", trace_args(&png_square()));
    assert_eq!(r["ok"], true, "{r}");
    assert!(!r["result"]["paths"].as_array().unwrap().is_empty(), "{r}");
}

#[test]
fn tracing_by_bytes_never_takes_a_path_and_refuses_bad_data() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    // Una ruta no es un argumento de este comando.
    let mut with_path = trace_args("");
    with_path.as_object_mut().unwrap().remove("data");
    with_path["path"] = json!("/etc/passwd");
    let r = call(&mut ws, 1, "trace_image_bytes", with_path);
    assert_eq!(r["error"]["code"], "bad_args", "{r}");
    // Texto que no es base64; base64 de algo que no es PNG ni JPEG; un BMP; datos vacíos.
    use base64::Engine as _;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    for (i, data) in [
        "esto no es base64 !!!".to_string(),
        b64(b"/etc/passwd"),
        b64(b"BM\x00\x00\x00\x00"),
        b64(b"GIF89a"),
        String::new(),
    ]
    .into_iter()
    .enumerate()
    {
        let r = call(
            &mut ws,
            10 + i as u64,
            "trace_image_bytes",
            trace_args(&data),
        );
        assert_eq!(r["ok"], false, "{data:?}: {r}");
        assert_eq!(r["error"]["code"], "failed", "{data:?}: {r}");
    }
}

#[test]
fn tracing_by_bytes_has_a_size_limit() {
    use crate::edit::trace::{MAX_TRACE_BYTES, run_trace_bytes};
    use base64::Engine as _;
    let settings = tlaku_trace::TraceSettings::default();
    // Más bytes que el tope: se rechaza sin decodificar siquiera.
    let big =
        base64::engine::general_purpose::STANDARD.encode(vec![0x89u8; MAX_TRACE_BYTES + 1024]);
    let e = run_trace_bytes(&big, &settings, [10.0, 10.0]).unwrap_err();
    assert!(e.contains("MiB"), "{e}");
    // Una cabecera PNG que dice 20000x20000 px: se rechaza por sus dimensiones, sin decodificar.
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
        out
    }
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&20000u32.to_be_bytes());
    ihdr.extend_from_slice(&20000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
    let mut hdr = b"\x89PNG\r\n\x1a\n".to_vec();
    hdr.extend_from_slice(&chunk(b"IHDR", &ihdr));
    hdr.extend_from_slice(&chunk(b"IDAT", &[0x78, 0x9c]));
    let huge = base64::engine::general_purpose::STANDARD.encode(hdr);
    let e = run_trace_bytes(&huge, &settings, [10.0, 10.0]).unwrap_err();
    assert!(e.contains("20000"), "{e}");
}

#[test]
fn tracing_by_bytes_does_not_touch_the_disk() {
    // Mismo resultado que calcar el mismo PNG desde un archivo, sin que el comando reciba ni lea rutas.
    use base64::Engine as _;
    let data = png_square();
    let settings = tlaku_trace::TraceSettings {
        speckle_px: 1,
        ..Default::default()
    };
    let by_bytes = crate::edit::trace::run_trace_bytes(&data, &settings, [40.0, 40.0]).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&data)
        .unwrap();
    let direct = tlaku_trace::trace_bytes(&bytes, &settings, [40.0, 40.0]).unwrap();
    assert_eq!(by_bytes, direct);
}

// ---------------------------------------------------------------------------
// Vista previa del corte (T2c-B)
// ---------------------------------------------------------------------------

fn square_object(id: &str) -> Value {
    json!({ "id": id, "layer": "#ff0000", "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            "kind": { "type": "vector", "paths": [[
                { "type": "move_to", "to": { "x": 0.0, "y": 0.0 } },
                { "type": "line_to", "to": { "x": 20.0, "y": 0.0 } },
                { "type": "line_to", "to": { "x": 20.0, "y": 20.0 } },
                { "type": "close" } ]] },
            "locked": false, "hidden": false, "group": null })
}

#[test]
fn get_device_gives_the_profile_without_any_connection_data() {
    let doc = Arc::new(FakeDoc::new());
    let (_s, p, addr, _) = start_doc(doc.clone());
    let mut ws = tablet(addr, &p);
    let r = call(&mut ws, 1, "get_device", json!({}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["device"]["bed"][0], 400.0);
    let text = all_text(&r);
    for leaked in [
        "192.168.1.77",
        "secreto",
        "M3 S1000",
        "mi-inicio",
        "/Users/yo",
        "lente.cor",
    ] {
        assert!(!text.contains(leaked), "{leaked} salió: {r}");
    }
    assert_eq!(doc.calls(), vec![("get_device".to_string(), json!({}))]);
}

#[test]
fn the_tablet_can_preview_a_cut_and_never_reaches_the_machine() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    let device = call(&mut ws, 1, "get_device", json!({}));
    let mut doc = json!({ "version": 2, "objects": [square_object("a")],
        "layers": [ tlaku_doc::LayerSettings::for_color(tlaku_core::Rgb(255, 0, 0)) ], "device_id": null });
    // Una imagen con una ruta del disco que no debe leerse ni hacer fallar el cálculo.
    doc["objects"].as_array_mut().unwrap().push(json!({
        "id": "foto", "layer": "#808080", "transform": [1.0, 0.0, 0.0, 1.0, 5.0, 5.0],
        "kind": { "type": "image", "source_path": "/etc/passwd", "width_px": 4, "height_px": 4,
                  "size_mm": [10.0, 10.0] },
        "locked": false, "hidden": false, "group": null }));
    let r = call(
        &mut ws,
        2,
        "design_cut_preview",
        json!({ "doc": doc, "device": device["result"]["device"],
                "options": { "start_from": "current_position", "job_origin": 6, "user_origin": null,
                             "selection": null, "layer_order": "auto", "use_selection_origin": false } }),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["omitted_images"], 1, "{r}");
    assert!(
        !r["result"]["preview"]["moves"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(r["result"]["preview"]["total_s"].as_f64().unwrap() > 0.0);
    // Lo de máquina sigue prohibido por el mismo canal, con cualquier argumento.
    for (i, cmd) in [
        "compute_job",
        "connect",
        "connect_machine",
        "start_job",
        "frame_job",
        "jog",
        "export_gcode",
        "job_link_warning",
        "tonal_preview",
        "list_devices",
        "save_device",
        "list_ports",
    ]
    .into_iter()
    .enumerate()
    {
        let r = call(
            &mut ws,
            50 + i as u64,
            cmd,
            json!({ "doc": doc, "device": device["result"]["device"], "options": {}, "path": "/tmp/x" }),
        );
        assert_eq!(r["error"]["code"], "forbidden", "{cmd}: {r}");
    }
}

#[test]
fn a_preview_with_bad_arguments_fails_cleanly() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    let r = call(&mut ws, 1, "design_cut_preview", json!({ "doc": 5 }));
    assert_eq!(r["error"]["code"], "bad_args", "{r}");
    // Un diseño que solo tiene una imagen enlazada: no hay nada que mostrar, y no lee el disco.
    let doc = json!({ "version": 2, "objects": [{
        "id": "foto", "layer": "#808080", "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        "kind": { "type": "image", "source_path": "/etc/passwd", "width_px": 4, "height_px": 4,
                  "size_mm": [10.0, 10.0] },
        "locked": false, "hidden": false, "group": null }], "layers": [], "device_id": null });
    let device = serde_json::to_value(tlaku_doc::DeviceProfile::default()).unwrap();
    let r = call(
        &mut ws,
        2,
        "design_cut_preview",
        json!({ "doc": doc, "device": device, "options": serde_json::to_value(tlaku_doc::JobOptions::default()).unwrap() }),
    );
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["error"]["code"], "failed", "{r}");
    assert!(!all_text(&r).contains("passwd"), "{r}");
}

// --- scripts (S3-B) ---

const TABLET_SCRIPT: &str = "tlaku.script({ name: 'Uno', run() {} });";

fn script_args(source: &str) -> Value {
    json!({ "source": source, "document": tlaku_doc::Document::default(), "selection": [],
            "values": { "w": 3 } })
}

#[test]
fn the_tablet_runs_scripts_one_at_a_time_in_its_own_language() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    let say = |ws: &mut Ws, lang: &str, id: u64, cmd: &str, args: Value| {
        ws.send(Message::text(
            json!({ "event": "hello", "lang": lang }).to_string(),
        ))
        .unwrap();
        call(ws, id, cmd, args)
    };
    // Mientras otro script corre (la ventana de la PC, por ejemplo), la tablet recibe «en curso».
    let held = crate::script::run::hold_for_tests().expect("nadie más usa el turno en esta prueba");
    let r = say(&mut ws, "es", 1, "script_run", script_args(TABLET_SCRIPT));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["status"], "error", "{r}");
    assert_eq!(
        r["result"]["error"]["message"],
        "Ya hay otro script en curso. Espera a que termine."
    );
    let r = say(&mut ws, "en", 2, "script_run", script_args(TABLET_SCRIPT));
    assert_eq!(
        r["result"]["error"]["message"],
        "Another script is already running. Wait for it to finish."
    );
    let r = say(
        &mut ws,
        "en",
        3,
        "script_inspect",
        json!({ "source": TABLET_SCRIPT }),
    );
    assert_eq!(r["result"]["status"], "error", "{r}");
    assert!(
        r["result"]["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Another script"),
        "{r}"
    );
    drop(held);
}

#[test]
fn a_script_request_that_is_too_large_is_refused_before_any_work() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    ws.send(Message::text(
        json!({ "event": "hello", "lang": "en" }).to_string(),
    ))
    .unwrap();
    let big = format!("{TABLET_SCRIPT}\n//{}", "x".repeat(70 * 1024));
    let r = call(&mut ws, 1, "script_run", script_args(&big));
    assert_eq!(r["result"]["status"], "error", "{r}");
    let m = r["result"]["error"]["message"].as_str().unwrap();
    assert!(
        m.starts_with("The script or the design is too large"),
        "{m}"
    );
    let r = call(&mut ws, 2, "script_inspect", json!({ "source": big }));
    assert_eq!(r["result"]["status"], "error", "{r}");
    // Un diseño con demasiados objetos.
    let objects: Vec<Value> = (0..=crate::edit::cut_preview::MAX_OBJECTS)
        .map(|i| square_object(&format!("o{i}")))
        .collect();
    let doc = json!({ "version": 2, "objects": objects, "layers": [], "device_id": null });
    let r = call(
        &mut ws,
        3,
        "script_run",
        json!({ "source": TABLET_SCRIPT, "document": doc, "selection": [] }),
    );
    assert_eq!(r["result"]["status"], "error", "{r}");
    assert!(
        r["result"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("too large"),
        "{r}"
    );
    // Y los argumentos que no encajan fallan con claridad, sin correr nada ni tocar el disco.
    let r = call(&mut ws, 4, "script_run", json!({ "source": 5 }));
    assert_eq!(r["error"]["code"], "bad_args", "{r}");
    let r = call(
        &mut ws,
        5,
        "script_inspect",
        json!({ "path": "/etc/passwd" }),
    );
    assert_eq!(r["error"]["code"], "bad_args", "{r}");
}

#[test]
fn script_commands_beyond_the_two_stay_forbidden() {
    let (_s, p, addr) = start();
    let mut ws = tablet(addr, &p);
    for (i, cmd) in [
        "script_save",
        "script_open",
        "script_load",
        "script_files",
        "scripts_list",
        "run_script",
    ]
    .into_iter()
    .enumerate()
    {
        let r = call(&mut ws, 10 + i as u64, cmd, json!({ "path": "/tmp/x" }));
        assert_eq!(r["error"]["code"], "forbidden", "{cmd}: {r}");
    }
}

mod tls_mode;
