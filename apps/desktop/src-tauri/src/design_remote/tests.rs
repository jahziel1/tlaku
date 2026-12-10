//! Pruebas del servidor de diseño de punta a punta: HTTP y WebSocket reales sobre `127.0.0.1`.

use super::dispatch::{ALLOWED, tests::registered_commands};
use super::pairing::{GRACE, Pairing};
use super::server::{Asset, Assets, MAX_INFLIGHT, Server};
use super::{DesignConfig, DesignRemoteState};
use crate::remote::auth::MAX_FAILS;
use crate::remote::net::LocalAddr;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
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
    let pairing = Arc::new(Pairing::new());
    let server = Server::start(
        pairing.clone(),
        Arc::new(FakeAssets),
        "127.0.0.1:0".parse().unwrap(),
    )
    .unwrap();
    let addr = server.addr();
    (server, pairing, addr)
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
    }
}

#[test]
fn the_state_starts_pairs_and_stops() {
    let state = DesignRemoteState::default();
    let off = state.status(loopback());
    assert!(!off.running && off.pair_url.is_none() && off.error.is_none());

    let on = state.configure(&enabled(), Arc::new(FakeAssets), loopback(), 0);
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
        },
        Arc::new(FakeAssets),
        loopback(),
        0,
    );
    assert!(!off.running && off.sessions.is_empty());
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
}

#[test]
fn without_a_local_network_it_reports_why() {
    let state = DesignRemoteState::default();
    let st = state.configure(&enabled(), Arc::new(FakeAssets), Vec::new(), 0);
    assert!(!st.running);
    assert!(st.error.is_some_and(|e| !e.is_empty()));
}

#[test]
fn a_busy_preferred_port_falls_back_to_a_free_one() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let state = DesignRemoteState::default();
    let st = state.configure(&enabled(), Arc::new(FakeAssets), loopback(), port);
    assert!(st.running, "{:?}", st.error);
    assert_ne!(st.port, port);
}
