//! Ayudas de las pruebas: un cliente JSON-RPC en memoria (sin SDK de cliente) y carpetas temporales.
//!
//! El cliente habla con el servidor por un `duplex` de Tokio con el mismo formato de líneas que
//! stdio, así que prueba el protocolo real (initialize, tools/list, tools/call).

#![allow(dead_code)]

pub mod fake_bridge;

use rmcp::ServiceExt;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tlaku_mcp::{BridgeOptions, Config, TlakuServer};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};

/// Carpeta temporal que se borra al terminar la prueba.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        // El contador evita que dos pruebas en paralelo con la misma etiqueta compartan carpeta.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("tlaku-mcp-test-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let canon = dir.canonicalize().unwrap();
        // La misma forma que devuelve el servidor: en Windows, sin el prefijo `\\?\`.
        #[cfg(windows)]
        if let Some(rest) = canon.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
            && let [drive, b':', b'\\', ..] = rest.as_bytes()
            && drive.is_ascii_alphabetic()
        {
            return Self(PathBuf::from(rest));
        }
        Self(canon)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Client {
    reader: BufReader<ReadHalf<tokio::io::DuplexStream>>,
    writer: WriteHalf<tokio::io::DuplexStream>,
    next_id: u64,
    /// Cómo contesta este cliente a las preguntas del servidor (`elicitation/create`).
    elicit: Elicit,
    /// Los `params` de cada pregunta que llegó, en orden.
    pub elicit_seen: Vec<Value>,
    /// Respuestas que llegaron mientras se esperaba otra (peticiones en paralelo).
    stash: Vec<Value>,
}

/// `capabilities` de un cliente con MCP Apps (extensión `io.modelcontextprotocol/ui`).
pub fn ui_capabilities() -> Value {
    json!({"extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html;profile=mcp-app"]}}})
}

/// Cómo contesta el cliente de prueba a una pregunta al usuario.
#[derive(Clone)]
pub enum Elicit {
    /// Acepta con este contenido (por ejemplo `{"width_mm": 120}`).
    Accept(Value),
    /// El usuario cancela.
    Cancel,
    /// No contesta nunca (el servidor debe seguir por su cuenta al vencer su espera).
    Silent,
}

/// Resultado de `tools/call`: lo que importa de él.
pub struct ToolReply {
    pub raw: Value,
}

impl ToolReply {
    pub fn is_error(&self) -> bool {
        self.raw["isError"].as_bool().unwrap_or(false)
    }

    pub fn text(&self) -> String {
        self.raw["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    pub fn structured(&self) -> &Value {
        &self.raw["structuredContent"]
    }

    pub fn content_types(&self) -> Vec<String> {
        self.raw["content"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| c["type"].as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Client {
    /// Arranca un servidor con las carpetas permitidas y hace el `initialize` clásico.
    pub async fn start(allow: &[&Path]) -> Self {
        let mut c = Self::connect(allow).await;
        let init = c
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": {"name": "pruebas", "version": "0"}
                }),
            )
            .await;
        assert!(
            init["result"]["serverInfo"]["name"] == "tlaku-mcp",
            "{init}"
        );
        c.notify("notifications/initialized", json!({})).await;
        c
    }

    /// Como `start`, con el puente de la app en `bridge_file` (archivo de descubrimiento) y una
    /// espera por petición de `timeout_ms`.
    pub async fn start_live(allow: &[&Path], bridge_file: &Path, timeout_ms: u64) -> Self {
        Self::start_live_with(allow, bridge_file, timeout_ms, json!({})).await
    }

    /// Como `start_live`, declarando estas `capabilities` (por ejemplo [`ui_capabilities`]).
    pub async fn start_live_with(
        allow: &[&Path],
        bridge_file: &Path,
        timeout_ms: u64,
        capabilities: Value,
    ) -> Self {
        let mut c = Self::connect_with(
            allow,
            BridgeOptions {
                file: Some(bridge_file.to_path_buf()),
                timeout: std::time::Duration::from_millis(timeout_ms),
            },
        )
        .await;
        let init = c
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": capabilities,
                    "clientInfo": {"name": "pruebas", "version": "0"}
                }),
            )
            .await;
        assert!(
            init["result"]["serverInfo"]["name"] == "tlaku-mcp",
            "{init}"
        );
        c.notify("notifications/initialized", json!({})).await;
        c
    }

    /// Conecta sin hacer `initialize` (para probar el ciclo de vida sin estado de 2026-07-28).
    pub async fn connect(allow: &[&Path]) -> Self {
        // Sin puente: un archivo que no existe, para que ninguna prueba hable con una app real.
        let nowhere = std::env::temp_dir().join("tlaku-mcp-test-no-bridge.json");
        Self::connect_with(
            allow,
            BridgeOptions {
                file: Some(nowhere),
                ..BridgeOptions::default()
            },
        )
        .await
    }

    /// Cliente que **declara** la capacidad de elicitation (`capabilities`, por ejemplo
    /// `{"elicitation": {}}`) y contesta las preguntas como diga `elicit`. El servidor espera
    /// `timeout_ms` una respuesta antes de seguir sin ella.
    pub async fn start_elicit(
        allow: &[&Path],
        capabilities: Value,
        elicit: Elicit,
        timeout_ms: u64,
    ) -> Self {
        let nowhere = std::env::temp_dir().join("tlaku-mcp-test-no-bridge.json");
        let server = TlakuServer::with_bridge(
            Config {
                allow_dirs: allow.iter().map(|p| p.to_path_buf()).collect(),
                ..Config::default()
            },
            BridgeOptions {
                file: Some(nowhere),
                ..BridgeOptions::default()
            },
        )
        .expect("el servidor arranca")
        .with_elicit_timeout(std::time::Duration::from_millis(timeout_ms));
        let mut c = Self::attach(server);
        c.elicit = elicit;
        let init = c
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": capabilities,
                    "clientInfo": {"name": "pruebas", "version": "0"}
                }),
            )
            .await;
        assert!(
            init["result"]["serverInfo"]["name"] == "tlaku-mcp",
            "{init}"
        );
        c.notify("notifications/initialized", json!({})).await;
        c
    }

    async fn connect_with(allow: &[&Path], bridge: BridgeOptions) -> Self {
        let server = TlakuServer::with_bridge(
            Config {
                allow_dirs: allow.iter().map(|p| p.to_path_buf()).collect(),
                ..Config::default()
            },
            bridge,
        )
        .expect("el servidor arranca");
        Self::attach(server)
    }

    fn attach(server: TlakuServer) -> Self {
        let (server_io, client_io) = tokio::io::duplex(8 * 1024 * 1024);
        tokio::spawn(async move {
            if let Ok(running) = server.serve(server_io).await {
                let _ = running.waiting().await;
            }
        });
        let (r, w) = tokio::io::split(client_io);
        Self {
            reader: BufReader::new(r),
            writer: w,
            next_id: 0,
            elicit: Elicit::Silent,
            elicit_seen: Vec::new(),
            stash: Vec::new(),
        }
    }

    async fn send(&mut self, msg: &Value) {
        let mut line = serde_json::to_string(msg).unwrap();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).await.unwrap();
        self.writer.flush().await.unwrap();
    }

    pub async fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await;
    }

    /// Envía una petición y devuelve la respuesta completa (con `result` o `error`).
    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        loop {
            let mut line = String::new();
            let n = tokio::time::timeout(
                std::time::Duration::from_secs(60),
                self.reader.read_line(&mut line),
            )
            .await
            .expect("el servidor responde a tiempo")
            .unwrap();
            assert!(n > 0, "el servidor cerró la conexión");
            let v: Value = serde_json::from_str(line.trim()).expect("cada línea es JSON");
            // Una petición del servidor al cliente (tiene `method`): su `id` es del servidor y puede
            // coincidir con el nuestro, así que se atiende antes de buscar la respuesta propia.
            if v.get("method").is_some() {
                self.answer_server_request(&v).await;
                continue;
            }
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    /// Envía una petición sin esperar la respuesta (para dos en paralelo); devuelve su id.
    pub async fn send_request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        id
    }

    /// La respuesta a una petición de [`Client::send_request`]; las de otras peticiones que
    /// lleguen antes se guardan para después.
    pub async fn response(&mut self, id: u64) -> Value {
        if let Some(i) = self.stash.iter().position(|v| v["id"] == json!(id)) {
            return self.stash.remove(i);
        }
        loop {
            let mut line = String::new();
            let n = tokio::time::timeout(
                std::time::Duration::from_secs(60),
                self.reader.read_line(&mut line),
            )
            .await
            .expect("el servidor responde a tiempo")
            .unwrap();
            assert!(n > 0, "el servidor cerró la conexión");
            let v: Value = serde_json::from_str(line.trim()).expect("cada línea es JSON");
            if v.get("method").is_some() {
                self.answer_server_request(&v).await;
                continue;
            }
            if v["id"] == json!(id) {
                return v;
            }
            self.stash.push(v);
        }
    }

    async fn answer_server_request(&mut self, req: &Value) {
        let Some(server_id) = req.get("id").cloned() else {
            return; // una notificación
        };
        if req["method"] == "elicitation/create" {
            self.elicit_seen.push(req["params"].clone());
            let result = match self.elicit.clone() {
                Elicit::Accept(content) => json!({"action": "accept", "content": content}),
                Elicit::Cancel => json!({"action": "cancel"}),
                Elicit::Silent => return,
            };
            self.send(&json!({"jsonrpc": "2.0", "id": server_id, "result": result}))
                .await;
        } else {
            self.send(&json!({
                "jsonrpc": "2.0", "id": server_id,
                "error": {"code": -32601, "message": "method not found"}
            }))
            .await;
        }
    }

    pub async fn list_tools(&mut self) -> Vec<Value> {
        let r = self.request("tools/list", json!({})).await;
        r["result"]["tools"].as_array().expect("tools").clone()
    }

    /// `tools/call`; falla la prueba si la respuesta es un error de protocolo.
    pub async fn call(&mut self, name: &str, args: Value) -> ToolReply {
        let r = self
            .request("tools/call", json!({"name": name, "arguments": args}))
            .await;
        assert!(
            r.get("error").is_none(),
            "error de protocolo en {name}: {r}"
        );
        ToolReply {
            raw: r["result"].clone(),
        }
    }

    /// `tools/call` que debe salir bien; devuelve `structuredContent`.
    pub async fn ok(&mut self, name: &str, args: Value) -> Value {
        let r = self.call(name, args).await;
        assert!(!r.is_error(), "{name} falló: {}", r.text());
        r.structured().clone()
    }

    /// `tools/call` que debe fallar con `isError`; devuelve el texto del error.
    pub async fn err(&mut self, name: &str, args: Value) -> String {
        let r = self.call(name, args).await;
        assert!(r.is_error(), "{name} debía fallar: {}", r.text());
        r.text()
    }

    pub async fn open_empty(&mut self) -> String {
        self.ok("tlaku_open_document", json!({})).await["doc_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

/// PNG de `size` x `size` px, blanco con un círculo negro de radio `r` px en el centro.
pub fn circle_png(size: u32, r: f32) -> Vec<u8> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
    let mut pixmap = Pixmap::new(size, size).unwrap();
    pixmap.fill(Color::WHITE);
    let c = size as f32 / 2.0;
    let path = PathBuilder::from_circle(c, c, r).unwrap();
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    pixmap.encode_png().unwrap()
}
