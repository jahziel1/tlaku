//! `<app> mcp` de punta a punta: se lanza el ejecutable de la app (el mismo que instala el
//! instalador) con el subcomando `mcp`, se le habla JSON-RPC por stdio y se comprueba que atiende
//! sin abrir Tauri ni ventana: termina solo al cerrar stdin y no escribe en stdout nada que no
//! sea el protocolo.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = env!("CARGO_BIN_EXE_tlaku-desktop");

/// Espera a que el proceso termine; si no lo hace a tiempo (p. ej. si hubiera abierto la
/// aplicación y se quedara esperando eventos), lo mata y falla.
fn wait_or_kill(child: &mut Child) -> std::process::ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            panic!("la app no terminó al cerrar stdin: ¿abrió la interfaz en vez de atender MCP?");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// `id == 0` manda una notificación (sin respuesta); si no, espera la respuesta con ese id.
fn request(
    stdin: &mut ChildStdin,
    stdout: &mut BufReader<ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let msg = if id == 0 {
        json!({"jsonrpc": "2.0", "method": method, "params": params})
    } else {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    };
    writeln!(stdin, "{msg}").unwrap();
    stdin.flush().unwrap();
    if id == 0 {
        return Value::Null;
    }
    loop {
        let mut line = String::new();
        assert!(stdout.read_line(&mut line).unwrap() > 0, "stdout cerrado");
        // Todo stdout debe ser JSON-RPC: una línea suelta rompería a los clientes MCP.
        let v: Value = serde_json::from_str(line.trim())
            .unwrap_or_else(|e| panic!("stdout no es JSON-RPC ({e}): {line}"));
        assert_eq!(v["jsonrpc"], "2.0", "{line}");
        if v["id"] == json!(id) {
            return v;
        }
    }
}

#[test]
fn app_binary_serves_mcp_over_stdio_without_opening_a_window() {
    let dir = std::env::temp_dir().join(format!("tlaku-app-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut child = Command::new(APP)
        .args(["mcp", "--allow-dir"])
        .arg(&dir)
        // Sin app abierta: nunca se habla con una app real de quien corre las pruebas.
        .env("TLAKU_BRIDGE_FILE", dir.join("no-bridge.json"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lanzar el ejecutable de la app");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let init = request(
        &mut stdin,
        &mut stdout,
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "prueba", "version": "0"}}),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "tlaku-mcp", "{init}");
    request(
        &mut stdin,
        &mut stdout,
        0,
        "notifications/initialized",
        json!({}),
    );
    let tools =
        request(&mut stdin, &mut stdout, 2, "tools/list", json!({}))["result"]["tools"].clone();
    let names: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"tlaku_open_document"), "{names:?}");
    assert!(names.contains(&"tlaku_app_status"), "{names:?}");
    assert!(
        names.iter().all(|n| n.starts_with("tlaku_")),
        "herramienta fuera de lugar: {names:?}"
    );

    // Cerrar stdin termina el servidor: Tauri no está en marcha.
    drop(stdin);
    let status = wait_or_kill(&mut child);
    assert!(status.success(), "salió con {status}");
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    assert!(rest.trim().is_empty(), "stdout sobrante: {rest}");
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(!err.contains("panicked"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_binary_mcp_help_and_bad_args_use_stderr_only() {
    let help = Command::new(APP)
        .args(["mcp", "--help"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(help.stdout.is_empty(), "stdout debe quedar vacío");
    assert!(String::from_utf8_lossy(&help.stderr).contains("--allow-dir"));

    let bad = Command::new(APP)
        .args(["mcp", "--max-image-px", "10"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(bad.stdout.is_empty());
}
