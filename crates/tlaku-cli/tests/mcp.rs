//! `tlaku mcp` de punta a punta: se lanza el binario y se le habla JSON-RPC por stdio.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Session {
    fn start(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tlaku"))
            .arg("mcp")
            .args(args)
            // Sin app abierta: un archivo de descubrimiento que no existe (nunca la app real).
            .env(
                "TLAKU_BRIDGE_FILE",
                std::env::temp_dir().join("tlaku-cli-mcp-no-bridge.json"),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("lanzar tlaku mcp");
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        }
    }

    fn send(&mut self, msg: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).unwrap();
            assert!(n > 0, "el servidor cerró stdout");
            // Todo lo que sale por stdout debe ser JSON-RPC: una línea suelta rompería a los clientes.
            let v: Value = serde_json::from_str(line.trim())
                .unwrap_or_else(|e| panic!("stdout no es JSON-RPC ({e}): {line}"));
            assert_eq!(v["jsonrpc"], "2.0", "{line}");
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    }

    fn finish(mut self) -> String {
        drop(self.stdin.take());
        let status = self.child.wait().unwrap();
        assert!(status.success(), "tlaku mcp terminó con {status}");
        let mut err = String::new();
        std::io::Read::read_to_string(self.child.stderr.as_mut().unwrap(), &mut err).unwrap();
        err
    }
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tlaku-cli-mcp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[test]
fn mcp_over_stdio_designs_and_exports_inside_the_allowed_folder() {
    let dir = temp_dir("e2e");
    let mut s = Session::start(&["--allow-dir", dir.to_str().unwrap()]);

    let init = s.request(
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "prueba", "version": "0"}}),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "tlaku-mcp", "{init}");
    s.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}));

    let tools = s.request("tools/list", json!({}))["result"]["tools"].clone();
    let names: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(
        [
            "tlaku_apply_ops",
            "tlaku_render_view",
            "tlaku_trace_image",
            "tlaku_check_design",
            "tlaku_measure",
            "tlaku_import_image",
            "tlaku_app_status",
            "tlaku_open_in_app"
        ]
        .iter()
        .all(|n| names.contains(n)),
        "{names:?}"
    );

    // Modo en vivo sin la app: no es un error, dice cómo abrirla; y abrir una pestaña sí falla.
    let status = s.call("tlaku_app_status", json!({}));
    assert_eq!(status["isError"], false, "{status}");
    assert_eq!(status["structuredContent"]["live"], false, "{status}");
    assert!(
        status["structuredContent"]["note"]
            .as_str()
            .unwrap()
            .contains("Tlaku is not open"),
        "{status}"
    );
    let live = s.call("tlaku_open_document", json!({"app": true}));
    assert_eq!(live["isError"], true, "{live}");

    let opened = s.call("tlaku_open_document", json!({}));
    let doc = opened["structuredContent"]["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let edit = s.call(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "add_shape", "id": "placa", "shape": "rounded_rect", "w_mm": 60, "h_mm": 40, "r_mm": 5},
            {"op": "add_text", "id": "nombre", "text": "Tlaku", "size_mm": 8, "at": [10, 15], "layer": "Grabado"}
        ]}),
    );
    assert_eq!(edit["isError"], false, "{edit}");
    assert_eq!(edit["structuredContent"]["revision"], 1);

    let check = s.call("tlaku_check_design", json!({"doc_id": doc}));
    assert_eq!(check["isError"], false, "{check}");
    assert_eq!(check["structuredContent"]["ok"], true, "{check}");

    let exp = s.call("tlaku_export", json!({"doc_id": doc, "path": "placa.svg"}));
    assert_eq!(exp["isError"], false, "{exp}");
    let svg = std::fs::read_to_string(dir.join("placa.svg")).unwrap();
    assert!(svg.contains("<svg"));

    let outside = s.call(
        "tlaku_export",
        json!({"doc_id": doc, "path": "/tmp/tlaku-fuera.svg"}),
    );
    assert_eq!(outside["isError"], true);
    assert!(!std::path::Path::new("/tmp/tlaku-fuera.svg").exists());

    let view = s.call("tlaku_render_view", json!({"doc_id": doc, "max_px": 256}));
    assert_eq!(view["isError"], false, "{view}");
    assert_eq!(view["content"][1]["type"], "image");

    let log = s.finish();
    // Los registros (si hay) van a stderr; nada de ellos pudo colarse en stdout (ya comprobado).
    assert!(!log.contains("panicked"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_rejects_bad_image_size() {
    let out = Command::new(env!("CARGO_BIN_EXE_tlaku"))
        .args(["mcp", "--max-image-px", "10"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}
