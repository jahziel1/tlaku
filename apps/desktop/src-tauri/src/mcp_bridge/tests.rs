//! Pruebas del puente: lógica pura (protocolo, sesión, reenvío con tiempo de espera) y el socket de
//! verdad con un cliente de prueba (token malo, `busy`, `hello` faltante, mensaje enorme).

// Las pruebas del socket de verdad son solo de Unix: en Windows sus ayudantes e imports quedan sin uso.
#![cfg_attr(not(unix), allow(unused_imports, dead_code))]

use super::discovery::{self, Discovery, SocketAddr};
use super::protocol::{
    BridgeError, Code, MAX_LABEL_CHARS, Method, UiReply, normalize_document, parse_request,
    validate_params,
};
#[cfg(unix)]
use super::server::socket_path;
use super::server::{BridgeServer, LineRead, LineReader, ServerConfig, new_token};
use super::session::{Backend, Outcome, Session, Slot};
use super::{AppBackend, Pending, UiLink};
use interprocess::local_socket::traits::Stream as _;
use interprocess::local_socket::{GenericFilePath, Stream, ToFsName};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "t0k3n";

fn temp_dir(tag: &str) -> PathBuf {
    // Carpeta corta: los sockets Unix tienen un tope de ~100 caracteres.
    let dir = std::env::temp_dir().join(format!("tlk-{tag}-{}", &new_token()[..8]));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Backend de prueba: cuenta las llamadas y responde con lo que recibe.
#[derive(Default)]
struct Echo {
    calls: Mutex<Vec<(Method, Value)>>,
}

impl Backend for Echo {
    fn call(&self, method: Method, params: Value) -> Result<Value, BridgeError> {
        self.calls.lock().unwrap().push((method, params.clone()));
        if params["tab_id"] == json!("conflict") {
            let mut e = BridgeError::new(Code::Conflict, "cambió");
            e.data = Some(json!({"current_revision": 9}));
            return Err(e);
        }
        Ok(json!({"echo": params, "method": method.name()}))
    }
}

fn session() -> Session {
    Session::new(
        Arc::from(TOKEN),
        Arc::from("9.9.9"),
        Arc::new(Slot::default()),
    )
}

fn req(id: u64, method: &str, params: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"id": id, "method": method, "params": params})).unwrap()
}

fn hello(id: u64, token: &str) -> Vec<u8> {
    req(
        id,
        "hello",
        json!({"token": token, "client": "test", "version": "1"}),
    )
}

fn reply(o: Outcome) -> Value {
    match o {
        Outcome::Reply(l) | Outcome::ReplyAndClose(l) => serde_json::from_slice(&l).unwrap(),
        Outcome::Close => panic!("se esperaba una respuesta, no cerrar"),
    }
}

fn authed() -> (Session, Echo) {
    let mut s = session();
    let echo = Echo::default();
    assert!(matches!(
        s.handle_line(&hello(1, TOKEN), &echo),
        Outcome::Reply(_)
    ));
    (s, echo)
}

// ---------------------------------------------------------------------------
// Protocolo
// ---------------------------------------------------------------------------

#[test]
fn parsea_peticiones_y_rechaza_basura() {
    let r = parse_request(br#"{"id": 3, "method": "status", "params": {}}"#).unwrap();
    assert_eq!((r.id, r.method.as_str()), (3, "status"));
    assert!(parse_request(b"no es json").is_err());
    assert!(parse_request(b"[1,2]").is_err());
    assert!(parse_request(br#"{"method": "status"}"#).is_err());
    assert_eq!(
        parse_request(br#"{"id": 4}"#).unwrap_err().id,
        Some(4),
        "si el id se leyó, el error lo lleva"
    );
    assert!(parse_request(br#"{"id": -1, "method": "x"}"#).is_err());
}

#[test]
fn valida_parametros_de_cada_metodo() {
    // status y focus ignoran lo que sobre.
    assert_eq!(
        validate_params(Method::Status, json!({"x": 1})).unwrap(),
        json!({})
    );
    assert_eq!(
        validate_params(Method::Focus, Value::Null).unwrap(),
        json!({})
    );
    assert!(validate_params(Method::Status, json!([1])).is_err());
    // get_document: tab_id opcional.
    assert_eq!(
        validate_params(Method::GetDocument, json!({})).unwrap(),
        json!({})
    );
    assert_eq!(
        validate_params(Method::GetDocument, json!({"tab_id": "a"})).unwrap(),
        json!({"tab_id": "a"})
    );
    assert!(validate_params(Method::GetDocument, json!({"tab_id": 5})).is_err());
    // apply_document: todo obligatorio.
    let ok = json!({"tab_id": "a", "base_revision": 2, "label": "  pon   un  círculo ", "document": {"version": 2}});
    let v = validate_params(Method::ApplyDocument, ok.clone()).unwrap();
    assert_eq!(v["label"], "pon un círculo", "los espacios se normalizan");
    for missing in ["tab_id", "base_revision", "label", "document"] {
        let mut p = ok.clone();
        p.as_object_mut().unwrap().remove(missing);
        let e = validate_params(Method::ApplyDocument, p).unwrap_err();
        assert_eq!(e.code, Code::BadRequest, "{missing}");
    }
    let mut p = ok.clone();
    p["base_revision"] = json!(-1);
    assert!(validate_params(Method::ApplyDocument, p).is_err());
    let mut p = ok.clone();
    p["document"] = json!("texto");
    assert!(validate_params(Method::ApplyDocument, p).is_err());
    // La etiqueta larga se recorta.
    let mut p = ok;
    p["label"] = json!("x".repeat(500));
    let v = validate_params(Method::ApplyDocument, p).unwrap();
    assert_eq!(
        v["label"].as_str().unwrap().chars().count(),
        MAX_LABEL_CHARS
    );
    // open_path.
    assert!(validate_params(Method::OpenPath, json!({})).is_err());
    assert!(validate_params(Method::OpenPath, json!({"path": "  "})).is_err());
    assert!(validate_params(Method::OpenPath, json!({"path": "a\u{0}b"})).is_err());
    assert_eq!(
        validate_params(Method::OpenPath, json!({"path": "/a/b.svg"})).unwrap(),
        json!({"path": "/a/b.svg"})
    );
}

#[test]
fn normaliza_documentos_como_al_abrir_un_tlaku() {
    let doc = json!({"version": 2, "objects": [], "layers": [], "device_id": null});
    let out = normalize_document(&doc).unwrap();
    assert_eq!(out["version"], 2);
    // Sin versión, o con una desconocida, no carga.
    assert_eq!(
        normalize_document(&json!({"objects": []}))
            .unwrap_err()
            .code,
        Code::Invalid
    );
    assert_eq!(
        normalize_document(&json!({"version": 999, "objects": []}))
            .unwrap_err()
            .code,
        Code::Invalid
    );
    assert_eq!(
        normalize_document(&json!({"version": 2, "objects": "no"}))
            .unwrap_err()
            .code,
        Code::Invalid
    );
}

#[test]
fn respuesta_de_la_interfaz_con_error_conserva_codigo_y_datos() {
    let r: UiReply = serde_json::from_value(
        json!({"error": {"code": "conflict", "message": "m", "data": {"current_revision": 4}}}),
    )
    .unwrap();
    let e = r.into_result().unwrap_err();
    assert_eq!(e.code, Code::Conflict);
    assert_eq!(e.data.unwrap()["current_revision"], 4);
    let r: UiReply = serde_json::from_value(json!({"error": {"code": "rarisimo"}})).unwrap();
    assert_eq!(r.into_result().unwrap_err().code, Code::Internal);
    let r: UiReply = serde_json::from_value(json!({"result": {"a": 1}})).unwrap();
    assert_eq!(r.into_result().unwrap(), json!({"a": 1}));
}

// ---------------------------------------------------------------------------
// Sesión: autenticación, busy, enrutado
// ---------------------------------------------------------------------------

#[test]
fn primer_mensaje_distinto_de_hello_cierra_sin_responder() {
    let mut s = session();
    let echo = Echo::default();
    assert_eq!(
        s.handle_line(&req(1, "status", json!({})), &echo),
        Outcome::Close
    );
    assert!(echo.calls.lock().unwrap().is_empty());
}

#[test]
fn token_malo_o_ausente_cierra_sin_responder() {
    for line in [
        hello(1, "otro"),
        hello(1, ""),
        req(1, "hello", json!({})),
        req(1, "hello", json!({"token": 5})),
        b"basura".to_vec(),
    ] {
        let mut s = session();
        assert_eq!(s.handle_line(&line, &Echo::default()), Outcome::Close);
        assert!(!s.authenticated());
    }
}

#[test]
fn hello_bueno_responde_version_y_protocolo() {
    let mut s = session();
    let v = reply(s.handle_line(&hello(7, TOKEN), &Echo::default()));
    assert_eq!(v["id"], 7);
    assert_eq!(v["result"]["app_version"], "9.9.9");
    assert_eq!(v["result"]["protocol"], 1);
    assert!(s.authenticated());
}

#[test]
fn segundo_cliente_recibe_busy_y_al_irse_el_primero_se_libera() {
    let slot = Arc::new(Slot::default());
    let mk = || Session::new(Arc::from(TOKEN), Arc::from("1"), Arc::clone(&slot));
    let (mut a, mut b) = (mk(), mk());
    let echo = Echo::default();
    assert!(matches!(
        a.handle_line(&hello(1, TOKEN), &echo),
        Outcome::Reply(_)
    ));
    match b.handle_line(&hello(2, TOKEN), &echo) {
        Outcome::ReplyAndClose(l) => {
            let v: Value = serde_json::from_slice(&l).unwrap();
            assert_eq!(v["id"], 2);
            assert_eq!(v["error"]["code"], "busy");
        }
        other => panic!("se esperaba busy, llegó {other:?}"),
    }
    // Quien no conoce el token no se entera de si hay alguien: se cierra sin responder.
    assert_eq!(mk().handle_line(&hello(3, "malo"), &echo), Outcome::Close);
    drop(a);
    assert!(matches!(
        mk().handle_line(&hello(4, TOKEN), &echo),
        Outcome::Reply(_)
    ));
}

#[test]
fn metodos_de_maquina_o_desconocidos_nunca_llegan_al_backend() {
    let (mut s, echo) = authed();
    for name in [
        "connect",
        "disconnect",
        "start_job",
        "jog",
        "jog_to",
        "home",
        "machine_command",
        "fire_test",
        "frame_job",
        "send_gcode",
        "pause_job",
        "cancel_job",
        "set_override",
        "tlaku_start",
        "",
        "HELLO ",
        "status\n",
        "Status",
    ] {
        let v = reply(s.handle_line(&req(5, name, json!({})), &echo));
        assert_eq!(v["error"]["code"], "bad_request", "{name:?}");
    }
    assert!(
        echo.calls.lock().unwrap().is_empty(),
        "nada de eso llegó al backend"
    );
}

#[test]
fn hello_repetido_y_parametros_malos_dan_bad_request() {
    let (mut s, echo) = authed();
    let v = reply(s.handle_line(&hello(2, TOKEN), &echo));
    assert_eq!(v["error"]["code"], "bad_request");
    let v = reply(s.handle_line(&req(3, "get_document", json!({"tab_id": 7})), &echo));
    assert_eq!(v["error"]["code"], "bad_request");
    // Línea que no es JSON, ya autenticado: responde (con id null), no cierra.
    let v = reply(s.handle_line(b"???", &echo));
    assert_eq!(v["error"]["code"], "bad_request");
    assert!(v["id"].is_null());
    assert!(echo.calls.lock().unwrap().is_empty());
}

#[test]
fn enruta_los_metodos_validos_con_parametros_canonicos() {
    let (mut s, echo) = authed();
    let v = reply(s.handle_line(&req(2, "status", json!({"basura": true})), &echo));
    assert_eq!(v["result"]["method"], "status");
    assert_eq!(v["result"]["echo"], json!({}));
    let v = reply(s.handle_line(
        &req(3, "get_document", json!({"tab_id": "t1", "x": 1})),
        &echo,
    ));
    assert_eq!(v["result"]["echo"], json!({"tab_id": "t1"}));
    let v = reply(s.handle_line(
        &req(4, "get_document", json!({"tab_id": "conflict"})),
        &echo,
    ));
    assert_eq!(v["error"]["code"], "conflict");
    assert_eq!(v["error"]["data"]["current_revision"], 9);
    assert_eq!(echo.calls.lock().unwrap().len(), 3);
}

#[test]
fn linea_demasiado_grande_cierra_con_error_solo_si_ya_hay_hello() {
    assert_eq!(session().too_large(), Outcome::Close);
    let (s, _echo) = authed();
    match s.too_large() {
        Outcome::ReplyAndClose(l) => {
            let v: Value = serde_json::from_slice(&l).unwrap();
            assert_eq!(v["error"]["code"], "bad_request");
        }
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Lector de líneas
// ---------------------------------------------------------------------------

#[test]
fn lector_de_lineas_con_tope() {
    let mut r = BufReader::new(Cursor::new(b"uno\r\ndos\n\ntres".to_vec()));
    let mut lines = LineReader::new(10);
    assert_eq!(lines.read(&mut r).unwrap(), LineRead::Line(b"uno".to_vec()));
    assert_eq!(lines.read(&mut r).unwrap(), LineRead::Line(b"dos".to_vec()));
    assert_eq!(lines.read(&mut r).unwrap(), LineRead::Line(Vec::new()));
    // «tres» no termina en salto de línea: fin de la conexión.
    assert_eq!(lines.read(&mut r).unwrap(), LineRead::Eof);

    let mut r = BufReader::with_capacity(4, Cursor::new(b"0123456789ABCDEF\nok\n".to_vec()));
    let mut lines = LineReader::new(10);
    assert_eq!(lines.read(&mut r).unwrap(), LineRead::TooLong);

    // Justo en el tope pasa.
    let mut r = BufReader::with_capacity(4, Cursor::new(b"0123456789\n".to_vec()));
    assert_eq!(
        LineReader::new(10).read(&mut r).unwrap(),
        LineRead::Line(b"0123456789".to_vec())
    );
}

/// Lector que entrega a pedacitos y falla con `WouldBlock` entre ellos (un tiempo de espera).
struct Choppy {
    parts: Vec<Option<&'static [u8]>>,
}

impl Read for Choppy {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.parts.first().copied() {
            None => Ok(0),
            Some(None) => {
                self.parts.remove(0);
                Err(std::io::ErrorKind::WouldBlock.into())
            }
            Some(Some(p)) => {
                self.parts.remove(0);
                buf[..p.len()].copy_from_slice(p);
                Ok(p.len())
            }
        }
    }
}

#[test]
fn lector_conserva_lo_leido_si_la_lectura_se_agota() {
    let mut r = BufReader::new(Choppy {
        parts: vec![Some(b"he"), None, Some(b"llo\nx"), None],
    });
    let mut lines = LineReader::new(100);
    assert_eq!(
        lines.read(&mut r).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        lines.read(&mut r).unwrap(),
        LineRead::Line(b"hello".to_vec())
    );
    assert_eq!(
        lines.read(&mut r).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

// ---------------------------------------------------------------------------
// Reenvío a la interfaz
// ---------------------------------------------------------------------------

/// Enlace de prueba: guarda lo enviado y, si `auto`, contesta en otro hilo.
struct FakeUi {
    pending: Arc<Pending>,
    sent: Mutex<Vec<(u64, String, Value)>>,
    auto: Option<Value>,
    focused: AtomicUsize,
}

impl UiLink for Arc<FakeUi> {
    fn send(&self, req: u64, method: &str, params: &Value) -> Result<(), String> {
        self.sent
            .lock()
            .unwrap()
            .push((req, method.to_string(), params.clone()));
        if let Some(r) = self.auto.clone() {
            let ui = Arc::clone(self);
            std::thread::spawn(move || {
                let reply: UiReply = serde_json::from_value(r).unwrap();
                ui.pending.fulfil(req, reply);
            });
        }
        Ok(())
    }
    fn focus(&self) {
        self.focused.fetch_add(1, Ordering::SeqCst);
    }
}

fn backend(auto: Option<Value>, timeout_ms: u64) -> (AppBackend<Arc<FakeUi>>, Arc<FakeUi>) {
    let pending = Arc::new(Pending::default());
    let ui = Arc::new(FakeUi {
        pending: Arc::clone(&pending),
        sent: Mutex::default(),
        auto,
        focused: AtomicUsize::new(0),
    });
    let b = AppBackend {
        link: Arc::clone(&ui),
        pending,
        timeout: Duration::from_millis(timeout_ms),
        open_timeout: Duration::from_millis(timeout_ms),
        // En las pruebas un «segundo» de propuesta dura 10 ms.
        propose_second: Duration::from_millis(10),
        propose_grace: Duration::from_millis(timeout_ms),
    };
    (b, ui)
}

#[test]
fn reenvia_a_la_interfaz_y_devuelve_su_respuesta() {
    let (b, ui) = backend(Some(json!({"result": {"revision": 3}})), 2000);
    let out = b.call(Method::GetDocument, json!({"tab_id": "t"})).unwrap();
    assert_eq!(out, json!({"revision": 3}));
    let sent = ui.sent.lock().unwrap();
    assert_eq!(sent[0].1, "get_document");
    assert_eq!(sent[0].2, json!({"tab_id": "t"}));
}

#[test]
fn sin_respuesta_de_la_interfaz_es_internal_y_se_olvida_la_peticion() {
    let (b, ui) = backend(None, 60);
    let e = b.call(Method::Status, json!({})).unwrap_err();
    assert_eq!(e.code, Code::Internal);
    // Una respuesta tardía ya no tiene a quién llegar.
    let req = ui.sent.lock().unwrap()[0].0;
    let late: UiReply = serde_json::from_value(json!({"result": {}})).unwrap();
    assert!(!ui.pending.fulfil(req, late));
}

#[test]
fn errores_de_la_interfaz_llegan_con_su_codigo() {
    let (b, _ui) = backend(
        Some(json!({"error": {"code": "job_running", "message": "hay un trabajo"}})),
        2000,
    );
    let doc = json!({"version": 2, "objects": [], "layers": [], "device_id": null});
    let e = b
        .call(
            Method::ApplyDocument,
            json!({"tab_id": "t", "base_revision": 1, "label": "x", "document": doc}),
        )
        .unwrap_err();
    assert_eq!(e.code, Code::JobRunning);
}

#[test]
fn apply_document_invalido_se_rechaza_sin_molestar_a_la_interfaz() {
    let (b, ui) = backend(Some(json!({"result": {}})), 2000);
    let e = b
        .call(
            Method::ApplyDocument,
            json!({"tab_id": "t", "base_revision": 1, "label": "x", "document": {"version": 99}}),
        )
        .unwrap_err();
    assert_eq!(e.code, Code::Invalid);
    assert!(ui.sent.lock().unwrap().is_empty());
}

#[test]
fn focus_se_resuelve_en_rust() {
    let (b, ui) = backend(None, 60);
    assert_eq!(b.call(Method::Focus, json!({})).unwrap(), json!({}));
    assert_eq!(ui.focused.load(Ordering::SeqCst), 1);
    assert!(
        ui.sent.lock().unwrap().is_empty(),
        "focus no pasa por la interfaz"
    );
}

// ---------------------------------------------------------------------------
// Modo propuesta (`propose_document`)
// ---------------------------------------------------------------------------

fn doc_ok() -> Value {
    json!({"version": 2, "objects": [], "layers": [], "device_id": null})
}

fn propose_params(extra: Value) -> Value {
    let mut p = json!({"tab_id": "t", "base_revision": 1, "label": "  un   corazón ", "document": doc_ok()});
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

#[test]
fn propose_document_valida_sus_parametros_y_acota_la_espera() {
    let v = validate_params(Method::ProposeDocument, propose_params(json!({}))).unwrap();
    assert_eq!(v["label"], "un corazón");
    assert_eq!(v["timeout_s"], 120, "120 s por omisión");
    let tope = |n: Value| {
        validate_params(
            Method::ProposeDocument,
            propose_params(json!({"timeout_s": n})),
        )
        .unwrap()["timeout_s"]
            .clone()
    };
    assert_eq!(tope(json!(30)), 30);
    assert_eq!(tope(json!(100_000)), 600, "tope de 600 s");
    assert_eq!(tope(json!(0)), 5, "mínimo de 5 s");
    assert!(
        validate_params(
            Method::ProposeDocument,
            propose_params(json!({"timeout_s": "x"}))
        )
        .is_err()
    );
    assert!(
        validate_params(
            Method::ProposeDocument,
            propose_params(json!({"timeout_s": -3}))
        )
        .is_err()
    );
    for missing in ["tab_id", "base_revision", "label", "document"] {
        let mut p = propose_params(json!({}));
        p.as_object_mut().unwrap().remove(missing);
        let e = validate_params(Method::ProposeDocument, p).unwrap_err();
        assert_eq!(e.code, Code::BadRequest, "{missing}");
    }
    // apply_document no lleva `timeout_s`.
    let v = validate_params(
        Method::ApplyDocument,
        propose_params(json!({"timeout_s": 9})),
    )
    .unwrap();
    assert!(v.get("timeout_s").is_none());
}

#[test]
fn propuesta_aplicada_o_descartada_llega_tal_cual_de_la_interfaz() {
    for decision in [
        json!({"decision": "applied", "revision": 4}),
        json!({"decision": "discarded"}),
        json!({"decision": "expired"}),
    ] {
        let (b, ui) = backend(Some(json!({"result": decision.clone()})), 2000);
        let params = validate_params(Method::ProposeDocument, propose_params(json!({}))).unwrap();
        assert_eq!(b.call(Method::ProposeDocument, params).unwrap(), decision);
        let sent = ui.sent.lock().unwrap();
        assert_eq!(sent[0].1, "propose_document");
        assert_eq!(sent[0].2["timeout_s"], 120);
        assert_eq!(
            sent[0].2["document"]["version"], 2,
            "el documento llega normalizado"
        );
    }
}

#[test]
fn propuesta_con_conflicto_trabajo_en_curso_o_documento_malo() {
    let (b, _ui) = backend(
        Some(
            json!({"error": {"code": "conflict", "message": "x", "data": {"current_revision": 8}}}),
        ),
        2000,
    );
    let params = validate_params(Method::ProposeDocument, propose_params(json!({}))).unwrap();
    let e = b.call(Method::ProposeDocument, params).unwrap_err();
    assert_eq!(e.code, Code::Conflict);
    assert_eq!(e.data.unwrap()["current_revision"], 8);

    let (b, _ui) = backend(
        Some(json!({"error": {"code": "job_running", "message": "j"}})),
        2000,
    );
    let params = validate_params(Method::ProposeDocument, propose_params(json!({}))).unwrap();
    assert_eq!(
        b.call(Method::ProposeDocument, params).unwrap_err().code,
        Code::JobRunning
    );

    // Un documento que no carga se rechaza sin mostrar nada al usuario.
    let (b, ui) = backend(Some(json!({"result": {"decision": "applied"}})), 2000);
    let params = validate_params(
        Method::ProposeDocument,
        propose_params(json!({"document": {"version": 99}})),
    )
    .unwrap();
    assert_eq!(
        b.call(Method::ProposeDocument, params).unwrap_err().code,
        Code::Invalid
    );
    assert!(ui.sent.lock().unwrap().is_empty());
}

#[test]
fn propuesta_sin_respuesta_de_la_interfaz_vence_con_su_plazo_largo() {
    // 5 s mínimos de propuesta = 50 ms de prueba + margen: mucho más que los 60 ms de una petición normal.
    let (b, ui) = backend(None, 60);
    let params = validate_params(
        Method::ProposeDocument,
        propose_params(json!({"timeout_s": 5})),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let e = b.call(Method::ProposeDocument, params).unwrap_err();
    assert_eq!(e.code, Code::Internal);
    assert!(
        started.elapsed() >= Duration::from_millis(100),
        "esperó el plazo de la propuesta"
    );
    // Una decisión que llega tarde ya no tiene a quién entregarse.
    let req = ui.sent.lock().unwrap()[0].0;
    let late: UiReply = serde_json::from_value(json!({"result": {"decision": "applied"}})).unwrap();
    assert!(!ui.pending.fulfil(req, late));
}

#[test]
fn una_propuesta_abierta_no_bloquea_otras_peticiones_ni_al_resto_del_puente() {
    let (b, ui) = backend(None, 2000);
    let b = Arc::new(b);
    let params = validate_params(
        Method::ProposeDocument,
        propose_params(json!({"timeout_s": 600})),
    )
    .unwrap();
    let b2 = Arc::clone(&b);
    let waiting = std::thread::spawn(move || b2.call(Method::ProposeDocument, params));
    // Se espera a que la propuesta esté en la interfaz.
    while ui.sent.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    // Mientras el usuario decide, otra llamada (otra conexión, otro hilo) se atiende normal.
    let b3 = Arc::clone(&b);
    let status = std::thread::spawn(move || b3.call(Method::Status, json!({})));
    let status_req = loop {
        let sent = ui.sent.lock().unwrap();
        if let Some(r) = sent.iter().find(|r| r.1 == "status") {
            break r.0;
        }
        drop(sent);
        std::thread::sleep(Duration::from_millis(5));
    };
    let ok: UiReply = serde_json::from_value(json!({"result": {"tabs": []}})).unwrap();
    assert!(ui.pending.fulfil(status_req, ok));
    assert_eq!(status.join().unwrap().unwrap(), json!({"tabs": []}));
    assert!(
        !waiting.is_finished(),
        "la propuesta sigue esperando al usuario"
    );
    // El usuario decide.
    let prop_req = ui.sent.lock().unwrap()[0].0;
    let decided: UiReply =
        serde_json::from_value(json!({"result": {"decision": "discarded"}})).unwrap();
    assert!(ui.pending.fulfil(prop_req, decided));
    assert_eq!(
        waiting.join().unwrap().unwrap(),
        json!({"decision": "discarded"})
    );
}

#[test]
fn propose_document_es_un_metodo_conocido_y_pasa_por_la_sesion() {
    let (mut s, echo) = authed();
    let v = reply(s.handle_line(
        &req(
            2,
            "propose_document",
            propose_params(json!({"timeout_s": 9999})),
        ),
        &echo,
    ));
    assert_eq!(v["result"]["method"], "propose_document");
    assert_eq!(v["result"]["echo"]["timeout_s"], 600);
    let v = reply(s.handle_line(&req(3, "propose_document", json!({"tab_id": "t"})), &echo));
    assert_eq!(v["error"]["code"], "bad_request");
    assert_eq!(echo.calls.lock().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// Decidir una propuesta desde otra conexión (`decide_proposal`)
// ---------------------------------------------------------------------------

fn decide_params(decision: &str) -> Value {
    json!({"tab_id": "t1", "decision": decision, "extra": 1})
}

#[test]
fn decide_proposal_valida_sus_campos() {
    for d in ["apply", "discard"] {
        let v = validate_params(Method::DecideProposal, decide_params(d)).unwrap();
        assert_eq!(
            v,
            json!({"tab_id": "t1", "decision": d}),
            "solo claves conocidas"
        );
    }
    for bad in [
        json!({"decision": "apply"}),
        json!({"tab_id": "", "decision": "apply"}),
        json!({"tab_id": 3, "decision": "apply"}),
        json!({"tab_id": "t"}),
        json!({"tab_id": "t", "decision": "applied"}),
        json!({"tab_id": "t", "decision": "Apply"}),
        json!({"tab_id": "t", "decision": 1}),
    ] {
        let e = validate_params(Method::DecideProposal, bad.clone()).unwrap_err();
        assert_eq!(e.code, Code::BadRequest, "{bad}");
    }
    assert_eq!(
        Method::parse("decide_proposal"),
        Some(Method::DecideProposal)
    );
    assert_eq!(Method::DecideProposal.name(), "decide_proposal");
}

#[test]
fn decide_proposal_se_reenvia_a_la_interfaz_y_devuelve_su_decision() {
    for decision in [
        json!({"decision": "applied", "revision": 5}),
        json!({"decision": "discarded"}),
    ] {
        let (b, ui) = backend(Some(json!({"result": decision.clone()})), 2000);
        let params = validate_params(Method::DecideProposal, decide_params("apply")).unwrap();
        assert_eq!(b.call(Method::DecideProposal, params).unwrap(), decision);
        let sent = ui.sent.lock().unwrap();
        assert_eq!(sent[0].1, "decide_proposal");
        assert_eq!(sent[0].2, json!({"tab_id": "t1", "decision": "apply"}));
    }
}

#[test]
fn decide_proposal_errores_de_la_interfaz_llegan_con_su_codigo() {
    for (ui_code, code, as_str) in [
        ("no_proposal", Code::NoProposal, "no_proposal"),
        ("busy", Code::Busy, "busy"),
        ("conflict", Code::Conflict, "conflict"),
    ] {
        let (b, _ui) = backend(
            Some(json!({"error": {"code": ui_code, "message": "x"}})),
            2000,
        );
        let params = validate_params(Method::DecideProposal, decide_params("apply")).unwrap();
        let e = b.call(Method::DecideProposal, params).unwrap_err();
        assert_eq!(e.code, code);
        assert_eq!(e.code.as_str(), as_str);
    }
}

#[test]
fn decide_proposal_pasa_por_la_sesion_y_una_conexion_de_decision_no_ocupa_el_cupo() {
    // Conexión principal (ocupa el cupo) y una de solo decidir, a la vez.
    let slot = Arc::new(Slot::default());
    let mk = || Session::new(Arc::from(TOKEN), Arc::from("1"), Arc::clone(&slot));
    let (mut main, mut dec) = (mk(), mk());
    let echo = Echo::default();
    assert!(reply(main.handle_line(&hello(1, TOKEN), &echo))["result"].is_object());
    let hello_dec = req(
        2,
        "hello",
        json!({"token": TOKEN, "client": "test", "version": "1", "purpose": "decision"}),
    );
    assert!(reply(dec.handle_line(&hello_dec, &echo))["result"].is_object());
    assert!(dec.authenticated());

    let v = reply(dec.handle_line(&req(3, "decide_proposal", decide_params("discard")), &echo));
    assert_eq!(v["result"]["method"], "decide_proposal");
    assert_eq!(v["result"]["echo"]["decision"], "discard");

    // Solo sirve para decidir: nada más.
    for m in [
        "status",
        "get_document",
        "apply_document",
        "propose_document",
        "open_path",
        "focus",
        "hello",
    ] {
        let v = reply(dec.handle_line(&req(4, m, json!({"token": TOKEN})), &echo));
        assert_eq!(v["error"]["code"], "bad_request", "{m}");
    }
    assert_eq!(echo.calls.lock().unwrap().len(), 1);

    // La principal también puede decidir; y un `hello` sin `purpose` con el cupo ocupado sigue siendo `busy`.
    let v = reply(main.handle_line(&req(5, "decide_proposal", decide_params("apply")), &echo));
    assert_eq!(v["result"]["method"], "decide_proposal");
    match mk().handle_line(&hello(6, TOKEN), &echo) {
        Outcome::ReplyAndClose(l) => {
            let v: Value = serde_json::from_slice(&l).unwrap();
            assert_eq!(v["error"]["code"], "busy");
        }
        other => panic!("se esperaba busy, llegó {other:?}"),
    }
    // Con token malo, `purpose` no abre nada.
    let bad = req(7, "hello", json!({"token": "malo", "purpose": "decision"}));
    assert_eq!(mk().handle_line(&bad, &echo), Outcome::Close);
}

// ---------------------------------------------------------------------------
// Archivo de descubrimiento
// ---------------------------------------------------------------------------

#[test]
fn descubrimiento_se_escribe_con_permisos_y_se_borra_solo_si_es_nuestro() {
    let dir = temp_dir("disc");
    let path = dir.join("sub").join("mcp-bridge.json");
    let ours = Discovery {
        version: 1,
        pid: 42,
        token: "a".repeat(64),
        socket: SocketAddr::Unix {
            path: "/x/mcp.sock".into(),
        },
    };
    discovery::write(&path, &ours).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["version"], 1);
    assert_eq!(v["pid"], 42);
    assert_eq!(v["token"].as_str().unwrap().len(), 64);
    assert_eq!(v["socket"], json!({"kind": "unix", "path": "/x/mcp.sock"}));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert!(
        !path.with_file_name("mcp-bridge.json.tmp").exists(),
        "sin temporales"
    );
    // Otra instancia lo reescribió: no se borra.
    let theirs = Discovery {
        token: "b".repeat(64),
        pid: 43,
        ..ours.clone()
    };
    discovery::write(&path, &theirs).unwrap();
    discovery::remove_if_ours(&path, &ours);
    assert!(path.exists());
    discovery::remove_if_ours(&path, &theirs);
    assert!(!path.exists());
    // Pipe en Windows.
    let pipe = serde_json::to_value(SocketAddr::Pipe {
        name: r"\\.\pipe\tlaku-mcp-1".into(),
    })
    .unwrap();
    assert_eq!(
        pipe,
        json!({"kind": "pipe", "name": r"\\.\pipe\tlaku-mcp-1"})
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ruta_del_descubrimiento_y_del_socket() {
    let p = discovery::file_path(Path::new("/datos"), None);
    assert_eq!(p, Path::new("/datos/mcp-bridge.json"));
    assert_eq!(
        discovery::file_path(Path::new("/datos"), Some("/tmp/x.json")),
        Path::new("/tmp/x.json")
    );
    assert_eq!(
        discovery::file_path(Path::new("/datos"), Some("  ")),
        Path::new("/datos/mcp-bridge.json")
    );
    #[cfg(unix)]
    {
        let short = socket_path(Path::new("/datos"), "abcdef0123456789");
        assert_eq!(short, Path::new("/datos/mcp-bridge/mcp.sock"));
        let long = socket_path(
            &PathBuf::from(format!("/{}", "u".repeat(120))),
            "abcdef0123456789",
        );
        assert!(long.as_os_str().len() < 104, "{long:?}");
        assert!(long.ends_with("mcp.sock"));
        // El nombre de la carpeta de respaldo es estable (no cambia con `rand`) y distinto por usuario.
        assert_eq!(
            long,
            socket_path(&PathBuf::from(format!("/{}", "u".repeat(120))), "otro")
        );
        assert_ne!(
            long,
            socket_path(
                &PathBuf::from(format!("/{}", "v".repeat(120))),
                "abcdef0123456789"
            )
        );
    }
    assert_eq!(new_token().len(), 64);
    assert_ne!(new_token(), new_token());
}

// ---------------------------------------------------------------------------
// El socket de verdad
// ---------------------------------------------------------------------------

#[cfg(unix)]
struct Rig {
    server: BridgeServer,
    dir: PathBuf,
    discovery_path: PathBuf,
    token: String,
    echo: Arc<Echo>,
}

#[cfg(unix)]
struct EchoRef(Arc<Echo>);

#[cfg(unix)]
impl Backend for EchoRef {
    fn call(&self, method: Method, params: Value) -> Result<Value, BridgeError> {
        self.0.call(method, params)
    }
}

#[cfg(unix)]
fn rig(tag: &str) -> Rig {
    let dir = temp_dir(tag);
    let discovery_path = dir.join("mcp-bridge.json");
    let token = new_token();
    let echo = Arc::new(Echo::default());
    let server = BridgeServer::start(
        ServerConfig {
            app_data_dir: dir.clone(),
            discovery_path: discovery_path.clone(),
            token: token.clone(),
            app_version: "1.2.3".into(),
        },
        Arc::new(EchoRef(Arc::clone(&echo))),
    )
    .expect("arrancar el puente");
    Rig {
        server,
        dir,
        discovery_path,
        token,
        echo,
    }
}

#[cfg(unix)]
impl Rig {
    fn connect(&self) -> Client {
        let d = discovery::read(&self.discovery_path).unwrap();
        let SocketAddr::Unix { path } = d.socket else {
            panic!("se esperaba un socket Unix")
        };
        let name = PathBuf::from(path).to_fs_name::<GenericFilePath>().unwrap();
        let stream = Stream::connect(name).expect("conectar al puente");
        let _ = stream.set_recv_timeout(Some(Duration::from_secs(5)));
        Client {
            reader: BufReader::new(stream),
            id: 0,
        }
    }

    fn cleanup(self) {
        let dir = self.dir.clone();
        self.server.stop();
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(unix)]
struct Client {
    reader: BufReader<Stream>,
    id: u64,
}

#[cfg(unix)]
impl Client {
    fn send_raw(&mut self, bytes: &[u8]) {
        let s = self.reader.get_ref();
        let mut w: &Stream = s;
        w.write_all(bytes).unwrap();
        w.flush().unwrap();
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.id += 1;
        let line = serde_json::to_vec(&json!({"id": self.id, "method": method, "params": params}))
            .unwrap();
        self.send_raw(&[line.as_slice(), b"\n"].concat());
        self.id
    }

    /// Lee una respuesta; `None` si la conexión se cerró sin decir nada.
    fn recv(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(serde_json::from_str(line.trim()).unwrap()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                ) =>
            {
                None
            }
            Err(e) => panic!("lectura: {e}"),
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let v = self.recv().expect("respuesta");
        assert_eq!(v["id"], id);
        v
    }

    fn hello(&mut self, token: &str) -> Option<Value> {
        self.send(
            "hello",
            json!({"token": token, "client": "prueba", "version": "0"}),
        );
        self.recv()
    }
}

#[cfg(unix)]
#[test]
fn socket_hello_bueno_y_metodos_de_punta_a_punta() {
    let rig = rig("ok");
    let d = discovery::read(&rig.discovery_path).unwrap();
    assert_eq!(d.token, rig.token);
    assert_eq!(d.pid, std::process::id());
    assert!(matches!(d.socket, SocketAddr::Unix { .. }));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(rig.server.socket_path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "el socket no es de nadie más: {mode:o}");
        let dir_mode = std::fs::metadata(rig.server.socket_path().parent().unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(dir_mode & 0o077, 0);
    }
    let mut c = rig.connect();
    let hi = c.hello(&rig.token).expect("hello");
    assert_eq!(hi["result"]["protocol"], 1);
    assert_eq!(hi["result"]["app_version"], "1.2.3");
    let v = c.call("get_document", json!({"tab_id": "t9"}));
    assert_eq!(v["result"]["echo"], json!({"tab_id": "t9"}));
    let v = c.call("connect", json!({"port": "/dev/ttyUSB0"}));
    assert_eq!(
        v["error"]["code"], "bad_request",
        "la máquina no existe para el puente"
    );
    let v = c.call("start_job", json!({}));
    assert_eq!(v["error"]["code"], "bad_request");
    // Una petición suelta, ya autenticado, no cierra la conexión.
    c.send_raw(b"basura\n");
    assert_eq!(c.recv().unwrap()["error"]["code"], "bad_request");
    assert_eq!(c.call("status", json!({}))["result"]["method"], "status");
    assert_eq!(
        rig.echo.calls.lock().unwrap().len(),
        2,
        "solo get_document y status llegaron al backend"
    );
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn socket_token_malo_cierra_sin_responder() {
    let rig = rig("bad");
    let mut c = rig.connect();
    assert!(
        c.hello(&"0".repeat(64)).is_none(),
        "ni una palabra al token malo"
    );
    // Y el puente sigue sirviendo al bueno.
    let mut ok = rig.connect();
    assert!(ok.hello(&rig.token).is_some());
    assert!(rig.echo.calls.lock().unwrap().is_empty());
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn socket_sin_hello_cierra_sin_responder() {
    let rig = rig("nohello");
    let mut c = rig.connect();
    c.send("get_document", json!({}));
    assert!(c.recv().is_none());
    assert!(rig.echo.calls.lock().unwrap().is_empty());
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn socket_segundo_cliente_recibe_busy_y_luego_puede_entrar() {
    let rig = rig("busy");
    let mut a = rig.connect();
    assert!(a.hello(&rig.token).unwrap()["result"].is_object());
    let mut b = rig.connect();
    let v = b.hello(&rig.token).expect("busy");
    assert_eq!(v["error"]["code"], "busy");
    assert!(b.recv().is_none(), "y se cierra");
    // El primero sigue vivo.
    assert_eq!(a.call("status", json!({}))["result"]["method"], "status");
    drop(a);
    // Al irse el primero, el siguiente entra (puede tardar un instante en liberarse el cupo).
    let mut got = None;
    for _ in 0..50 {
        let mut c = rig.connect();
        let v = c.hello(&rig.token).unwrap();
        if v["result"].is_object() {
            got = Some(v);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(got.is_some(), "el cupo no se liberó");
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn socket_mensaje_enorme_se_rechaza_y_se_cierra() {
    let rig = rig("big");
    let mut c = rig.connect();
    assert!(c.hello(&rig.token).is_some());
    // 33 MiB sin salto de línea: pasa el tope de 32 MiB. El cliente escribe en otro hilo porque el
    // servidor cierra antes de leerlo todo.
    let stream = c.reader.get_ref();
    let mut w: &Stream = stream;
    let chunk = vec![b'a'; 1024 * 1024];
    let mut writing = true;
    for _ in 0..33 {
        if w.write_all(&chunk).is_err() {
            writing = false;
            break;
        }
    }
    let _ = writing;
    let v = c.recv().expect("error de tamaño");
    assert_eq!(v["error"]["code"], "bad_request");
    assert!(v["error"]["message"].as_str().unwrap().contains("large"));
    assert!(c.recv().is_none());
    assert!(rig.echo.calls.lock().unwrap().is_empty());
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn socket_mensaje_grande_pero_dentro_del_tope_se_atiende() {
    let rig = rig("mid");
    let mut c = rig.connect();
    assert!(c.hello(&rig.token).is_some());
    let big = "x".repeat(3 * 1024 * 1024);
    let v = c.call("get_document", json!({"tab_id": "t", "relleno": big}));
    assert_eq!(v["result"]["echo"], json!({"tab_id": "t"}));
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn apagar_borra_el_archivo_y_el_socket_y_cierra_al_cliente() {
    let rig = rig("stop");
    let mut c = rig.connect();
    assert!(c.hello(&rig.token).is_some());
    let socket = rig.server.socket_path().to_path_buf();
    assert!(socket.exists() && rig.discovery_path.exists());
    let (disc, dir) = (rig.discovery_path.clone(), rig.dir.clone());
    rig.server.stop();
    assert!(!socket.exists(), "el socket se borra");
    assert!(!disc.exists(), "el archivo de descubrimiento se borra");
    // La conexión abierta termina sola (el hilo de la conexión mira la señal cada 100 ms).
    assert!(c.recv().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn segundo_puente_sobre_el_mismo_socket_no_roba_el_de_la_instancia_viva() {
    let rig = rig("twice");
    let again = BridgeServer::start(
        ServerConfig {
            app_data_dir: rig.dir.clone(),
            discovery_path: rig.dir.join("otro.json"),
            token: new_token(),
            app_version: "x".into(),
        },
        Arc::new(EchoRef(Arc::clone(&rig.echo))),
    );
    assert_eq!(
        again.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::AddrInUse)
    );
    // El primero sigue sirviendo.
    let mut c = rig.connect();
    assert!(c.hello(&rig.token).unwrap()["result"].is_object());
    rig.cleanup();
}

#[cfg(unix)]
#[test]
fn un_socket_viejo_sin_dueno_se_reemplaza() {
    let dir = temp_dir("stale");
    let sock = socket_path(&dir, "x");
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    std::fs::write(&sock, b"resto").unwrap();
    let echo = Arc::new(Echo::default());
    let server = BridgeServer::start(
        ServerConfig {
            app_data_dir: dir.clone(),
            discovery_path: dir.join("mcp-bridge.json"),
            token: new_token(),
            app_version: "x".into(),
        },
        Arc::new(EchoRef(echo)),
    )
    .expect("reemplaza el resto");
    server.stop();
    let _ = std::fs::remove_dir_all(dir);
}
