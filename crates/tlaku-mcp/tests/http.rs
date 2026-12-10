//! Transporte HTTP local (`--http`): un cliente HTTP/1.1 mínimo contra el servidor real en un
//! puerto libre. Cubre el token, `Host` y `Origin`, el tope del cuerpo, la ausencia de CORS, que
//! el estado de los documentos se conserva entre llamadas y que las carpetas permitidas valen
//! igual que por stdio.

mod common;

use common::TempDir;
use common::fake_bridge::{FakeBridge, tab};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tlaku_mcp::{
    BridgeOptions, Config, HttpOptions, MAX_BODY_BYTES, TlakuServer, bind_http, bind_http_server,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// El mensaje JSON-RPC de la respuesta, venga como JSON o como evento SSE (`data: ...`).
    fn rpc(&self) -> Value {
        if let Ok(v) = serde_json::from_str::<Value>(self.body.trim()) {
            return v;
        }
        self.body
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .find_map(|d| serde_json::from_str::<Value>(d).ok())
            .unwrap_or_else(|| panic!("la respuesta no lleva JSON-RPC: {}", self.body))
    }
}

fn dechunk(mut raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = raw.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(
            std::str::from_utf8(&raw[..pos])
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .trim(),
            16,
        )
        .unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = pos + 2;
        if raw.len() < start + size {
            out.extend_from_slice(&raw[start..]);
            break;
        }
        out.extend_from_slice(&raw[start..start + size]);
        raw = &raw[(start + size + 2).min(raw.len())..];
    }
    out
}

/// Una petición con `Connection: close`. `host` es la cabecera `Host` tal cual.
async fn request(
    addr: SocketAddr,
    method: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Resp {
    let mut head = format!("{method} /mcp HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    // Un servidor que rechaza por el tamaño puede cortar antes de leer todo el cuerpo.
    let _ = stream.write_all(body).await;
    let mut raw = Vec::new();
    let read = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let _ = stream.read_to_end(&mut raw).await;
    })
    .await;
    assert!(read.is_ok(), "el servidor no cerró la respuesta a tiempo");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| {
            panic!(
                "respuesta sin cabeceras: {:?}",
                String::from_utf8_lossy(&raw)
            )
        });
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let payload = &raw[split + 4..];
    let chunked = headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.contains("chunked"));
    let body = if chunked {
        String::from_utf8_lossy(&dechunk(payload)).to_string()
    } else {
        String::from_utf8_lossy(payload).to_string()
    };
    Resp {
        status,
        headers,
        body,
    }
}

struct Http {
    addr: SocketAddr,
    token: String,
    session: Option<String>,
    next_id: u64,
}

impl Http {
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.addr.port())
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// POST con los encabezados normales de un cliente MCP y el token.
    async fn post(&self, body: &Value) -> Resp {
        let auth = self.auth();
        let mut headers = vec![
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Authorization", auth.as_str()),
        ];
        let session = self.session.clone();
        if let Some(s) = session.as_deref() {
            headers.push(("Mcp-Session-Id", s));
            headers.push(("MCP-Protocol-Version", "2025-11-25"));
        }
        request(
            self.addr,
            "POST",
            &self.host(),
            &headers,
            body.to_string().as_bytes(),
        )
        .await
    }

    async fn initialize(&mut self) -> Resp {
        self.next_id += 1;
        let r = self
            .post(
                &json!({"jsonrpc": "2.0", "id": self.next_id, "method": "initialize", "params": {
                "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "prueba-http", "version": "1"}}}),
            )
            .await;
        self.session = r.header("mcp-session-id").map(str::to_string);
        let ack = self
            .post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        assert!(ack.status == 202 || ack.status == 200, "{}", ack.status);
        r
    }

    async fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let r = self
            .post(
                &json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}),
            )
            .await;
        assert_eq!(r.status, 200, "{method}: {}", r.body);
        r.rpc()
    }

    async fn call(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name": name, "arguments": args}))
            .await["result"]
            .clone()
    }
}

async fn start(allow: &[&std::path::Path]) -> Http {
    start_with(allow, None).await
}

async fn start_with(allow: &[&std::path::Path], token: Option<&str>) -> Http {
    let server = bind_http(
        Config {
            allow_dirs: allow.iter().map(|p| p.to_path_buf()).collect(),
            ..Config::default()
        },
        HttpOptions {
            addr: "127.0.0.1:0".parse().unwrap(),
            token: token.map(str::to_string),
        },
    )
    .await
    .expect("el servidor HTTP arranca");
    let http = Http {
        addr: server.addr(),
        token: server.token().to_string(),
        session: None,
        next_id: 0,
    };
    tokio::spawn(server.serve());
    http
}

#[tokio::test]
async fn initialize_and_tools_list_with_the_token() {
    let mut h = start(&[]).await;
    assert_eq!(h.token.len(), 64, "token de 32 bytes en hex");
    let r = h.initialize().await;
    assert_eq!(r.status, 200, "{}", r.body);
    let init = r.rpc();
    assert_eq!(init["result"]["serverInfo"]["name"], "tlaku-mcp", "{init}");
    assert!(h.session.is_some(), "sesión HTTP");

    let list = h.rpc("tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"tlaku_open_document"), "{names:?}");
    assert!(names.len() > 15, "{names:?}");
    // Las mismas herramientas que por stdio, sin nada de máquina.
    for n in &names {
        assert!(n.starts_with("tlaku_"), "{n}");
        for banned in ["jog", "frame", "start_job", "gcode", "send", "home"] {
            assert!(!n.contains(banned), "{n}");
        }
    }
}

#[tokio::test]
async fn documents_persist_between_calls() {
    let mut h = start(&[]).await;
    h.initialize().await;
    let open = h.call("tlaku_open_document", json!({})).await;
    let doc_id = open["structuredContent"]["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let info = h.call("tlaku_doc_info", json!({"doc_id": doc_id})).await;
    assert_ne!(info["isError"], json!(true), "{info}");
    assert_eq!(info["structuredContent"]["doc_id"], json!(doc_id), "{info}");
}

#[tokio::test]
async fn missing_or_wrong_token_is_401() {
    let h = start(&[]).await;
    let host = h.host();
    let body = br#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let base = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
    ];
    // Sin cabecera.
    let r = request(h.addr, "POST", &host, &base, body).await;
    assert_eq!(r.status, 401, "{}", r.body);
    assert_eq!(r.header("www-authenticate"), Some("Bearer"));
    // Otro token, del mismo largo y de otro largo.
    for bad in [
        format!("Bearer {}", "0".repeat(64)),
        "Bearer corto".to_string(),
        "Bearer ".to_string(),
        h.token.clone(), // sin el esquema
        format!("Basic {}", h.token),
    ] {
        let mut headers = base.to_vec();
        headers.push(("Authorization", bad.as_str()));
        let r = request(h.addr, "POST", &host, &headers, body).await;
        assert_eq!(r.status, 401, "{bad}: {}", r.body);
    }
    // También sin cuerpo (GET) y por otra ruta: nada responde sin el token.
    let r = request(h.addr, "GET", &host, &[], b"").await;
    assert_eq!(r.status, 401);
    // Con el token, el esquema no distingue mayúsculas.
    let auth = format!("bearer {}", h.token);
    let mut headers = base.to_vec();
    headers.push(("Authorization", auth.as_str()));
    let r = request(h.addr, "POST", &host, &headers, body).await;
    assert_ne!(r.status, 401);
    assert_ne!(r.status, 403);
}

#[tokio::test]
async fn foreign_host_or_origin_is_403() {
    let mut h = start(&[]).await;
    let port = h.addr.port();
    let auth = h.auth();
    let body = br#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let ok_headers = |extra: &[(&'static str, String)]| -> Vec<(&'static str, String)> {
        let mut v = vec![
            ("Content-Type", "application/json".to_string()),
            ("Accept", "application/json, text/event-stream".to_string()),
            ("Authorization", auth.clone()),
        ];
        v.extend_from_slice(extra);
        v
    };
    let send = |host: String, extra: Vec<(&'static str, String)>| {
        let hs = ok_headers(&extra);
        let addr = h.addr;
        async move {
            let refs: Vec<(&str, &str)> = hs.iter().map(|(k, v)| (*k, v.as_str())).collect();
            request(addr, "POST", &host, &refs, body).await
        }
    };
    // `Host` ajeno (DNS rebinding), sin puerto o con otro puerto.
    for host in [
        "evil.example.com".to_string(),
        format!("evil.example.com:{port}"),
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{}", port.wrapping_add(1)),
        format!("192.168.1.5:{port}"),
    ] {
        let r = send(host.clone(), vec![]).await;
        assert_eq!(r.status, 403, "Host {host}: {}", r.body);
    }
    // `Origin` ajeno.
    let local = format!("127.0.0.1:{port}");
    for origin in [
        "http://evil.example.com",
        "https://evil.example.com",
        "http://evil.example.com:80",
        "null",
        "https://127.0.0.1",
        "http://127.0.0.1.evil.com",
        "http://localhost.evil.com",
    ] {
        let r = send(local.clone(), vec![("Origin", origin.to_string())]).await;
        assert_eq!(r.status, 403, "Origin {origin}: {}", r.body);
    }
    // Hosts y orígenes de loopback sí pasan.
    for host in [format!("localhost:{port}"), format!("[::1]:{port}")] {
        let r = send(host.clone(), vec![]).await;
        assert_ne!(r.status, 403, "Host {host}: {}", r.body);
    }
    for origin in [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
        "http://localhost:6274".to_string(),
        "http://[::1]:3000".to_string(),
    ] {
        let r = send(local.clone(), vec![("Origin", origin.clone())]).await;
        assert_ne!(r.status, 403, "Origin {origin}: {}", r.body);
        assert_ne!(r.status, 401, "Origin {origin}: {}", r.body);
    }
    // Un `Host` ajeno es 403 aunque falte el token; sin el token y con `Host` bueno, 401.
    let r = request(h.addr, "POST", "evil.example.com", &[], body).await;
    assert_eq!(r.status, 403);
    // Nada de CORS: ni cabeceras ni preflight.
    h.initialize().await;
    let r = h
        .post(&json!({"jsonrpc":"2.0","id":9,"method":"tools/list","params":{}}))
        .await;
    assert!(
        r.headers
            .iter()
            .all(|(k, _)| !k.to_ascii_lowercase().starts_with("access-control-")),
        "{:?}",
        r.headers
    );
    let pre = request(
        h.addr,
        "OPTIONS",
        &local,
        &[
            ("Origin", "http://localhost:6274"),
            ("Access-Control-Request-Method", "POST"),
        ],
        b"",
    )
    .await;
    assert!(pre.status >= 400, "{}", pre.status);
    assert!(pre.header("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn body_over_32_mib_is_rejected() {
    let h = start(&[]).await;
    assert_eq!(MAX_BODY_BYTES, 32 * 1024 * 1024);
    let auth = h.auth();
    let big = vec![b' '; MAX_BODY_BYTES + 1024];
    let r = request(
        h.addr,
        "POST",
        &h.host(),
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Authorization", &auth),
        ],
        &big,
    )
    .await;
    assert!(
        r.status == 413 || r.status == 400,
        "estado {}: {}",
        r.status,
        r.body
    );
}

#[tokio::test]
async fn file_tools_respect_allowed_dirs_like_stdio() {
    let dir = TempDir::new("http");
    let mut h = start(&[dir.path()]).await;
    h.initialize().await;
    let r = h
        .call("tlaku_open_document", json!({"path": "/etc/hosts"}))
        .await;
    assert_eq!(r["isError"], json!(true), "{r}");
    let text = r["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("outside the allowed folders"), "{text}");
    // Y sin ninguna carpeta permitida, ni siquiera la propia carpeta temporal.
    let mut h2 = start(&[]).await;
    h2.initialize().await;
    let r = h2
        .call(
            "tlaku_open_document",
            json!({"path": dir.join("x.tlaku").to_string_lossy()}),
        )
        .await;
    assert_eq!(r["isError"], json!(true), "{r}");
}

#[tokio::test]
async fn fixed_token_is_used_and_short_ones_fail() {
    let fixed = "k".repeat(40);
    let mut h = start_with(&[], Some(&fixed)).await;
    assert_eq!(h.token, fixed);
    assert_eq!(h.initialize().await.status, 200);

    let corto = bind_http(
        Config::default(),
        HttpOptions {
            addr: "127.0.0.1:0".parse().unwrap(),
            token: Some("corto".into()),
        },
    )
    .await;
    assert!(corto.err().unwrap().contains("demasiado corto"));
}

#[tokio::test]
async fn non_loopback_addresses_are_refused_when_binding() {
    for addr in ["0.0.0.0:0", "192.168.1.5:1234"] {
        let r = bind_http(
            Config::default(),
            HttpOptions {
                addr: addr.parse().unwrap(),
                token: None,
            },
        )
        .await;
        assert!(r.err().unwrap().contains("no se permite"), "{addr}");
    }
}

#[tokio::test]
async fn live_mode_works_over_http() {
    let dir = TempDir::new("httplive");
    let bridge = FakeBridge::start("httplive", vec![tab("t1", "Diseño")]).await;
    let server = TlakuServer::with_bridge(
        Config {
            allow_dirs: vec![dir.path().to_path_buf()],
            ..Config::default()
        },
        BridgeOptions {
            file: Some(bridge.discovery.clone()),
            timeout: std::time::Duration::from_millis(5_000),
        },
    )
    .unwrap();
    let srv = bind_http_server(
        server,
        HttpOptions {
            addr: "127.0.0.1:0".parse().unwrap(),
            token: None,
        },
    )
    .await
    .unwrap();
    let mut h = Http {
        addr: srv.addr(),
        token: srv.token().to_string(),
        session: None,
        next_id: 0,
    };
    tokio::spawn(srv.serve());
    h.initialize().await;
    let s = h.call("tlaku_app_status", json!({})).await;
    assert_eq!(s["structuredContent"]["live"], json!(true), "{s}");
    let open = h.call("tlaku_open_document", json!({"app": true})).await;
    assert_eq!(open["structuredContent"]["source"], "app", "{open}");
}
