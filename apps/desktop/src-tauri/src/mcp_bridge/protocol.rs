//! Protocolo del puente (versión 1): líneas JSON, métodos, validación de parámetros y errores.
//!
//! Todo aquí es lógica pura (sin sockets ni Tauri), así que se prueba sin ventana. El lado Rust no
//! conoce el estado del documento: valida la forma de lo que llega y lo reenvía a la interfaz.
//!
//! **Lista cerrada de métodos.** Solo existen `hello`, `status`, `get_document`, `apply_document`,
//! `propose_document`, `decide_proposal`, `open_path` y `focus`. Ninguno toca la máquina (conectar, mover, enviar,
//! arrancar): cualquier otro nombre se rechaza aquí con `bad_request` y nunca llega a la interfaz.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Versión del protocolo que anuncia `hello`.
pub const PROTOCOL: u32 = 1;
/// Tamaño máximo de un mensaje (una línea), en bytes.
pub const MAX_LINE: usize = 32 * 1024 * 1024;
/// Largo máximo de la etiqueta del historial («Agente: …»), en caracteres.
pub const MAX_LABEL_CHARS: usize = 120;
/// Largo máximo de una ruta.
pub const MAX_PATH_CHARS: usize = 4096;
/// Largo máximo de un identificador de pestaña.
pub const MAX_TAB_ID: usize = 128;
/// Espera por omisión de una propuesta (`propose_document`), en segundos.
pub const PROPOSE_DEFAULT_S: u64 = 120;
/// Espera mínima y máxima que se acepta en una propuesta, en segundos.
pub const PROPOSE_MIN_S: u64 = 5;
pub const PROPOSE_MAX_S: u64 = 600;

/// Códigos de error del protocolo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// Reservado en el protocolo: la app no lo manda (un token malo cierra la conexión sin responder).
    #[allow(dead_code)]
    Unauthorized,
    Busy,
    LiveDisabled,
    BadRequest,
    Internal,
    Conflict,
    JobRunning,
    NotFound,
    Invalid,
    /// `decide_proposal` sobre una pestaña sin propuesta abierta.
    NoProposal,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Unauthorized => "unauthorized",
            Code::Busy => "busy",
            Code::LiveDisabled => "live_disabled",
            Code::BadRequest => "bad_request",
            Code::Internal => "internal",
            Code::Conflict => "conflict",
            Code::JobRunning => "job_running",
            Code::NotFound => "not_found",
            Code::Invalid => "invalid",
            Code::NoProposal => "no_proposal",
        }
    }

    /// Código que manda la interfaz; uno desconocido cuenta como `internal`.
    pub fn from_ui(s: &str) -> Code {
        match s {
            "live_disabled" => Code::LiveDisabled,
            "bad_request" => Code::BadRequest,
            "conflict" => Code::Conflict,
            "job_running" => Code::JobRunning,
            "not_found" => Code::NotFound,
            "invalid" => Code::Invalid,
            "no_proposal" => Code::NoProposal,
            // `decide_proposal` con aplicar desactivado (trabajo en curso desde la pestaña).
            "busy" => Code::Busy,
            _ => Code::Internal,
        }
    }
}

/// Error de un método.
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeError {
    pub code: Code,
    pub message: String,
    /// Datos extra (p. ej. `{"current_revision": 7}` en un `conflict`).
    pub data: Option<Value>,
}

impl BridgeError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        BridgeError {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn body(&self) -> Value {
        let mut e = json!({"code": self.code.as_str(), "message": self.message});
        if let Some(d) = &self.data {
            e["data"] = d.clone();
        }
        e
    }
}

/// Métodos del protocolo. Lista cerrada: nada de máquina.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Hello,
    Status,
    GetDocument,
    ApplyDocument,
    ProposeDocument,
    DecideProposal,
    OpenPath,
    Focus,
}

impl Method {
    pub fn parse(name: &str) -> Option<Method> {
        Some(match name {
            "hello" => Method::Hello,
            "status" => Method::Status,
            "get_document" => Method::GetDocument,
            "apply_document" => Method::ApplyDocument,
            "propose_document" => Method::ProposeDocument,
            "decide_proposal" => Method::DecideProposal,
            "open_path" => Method::OpenPath,
            "focus" => Method::Focus,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Method::Hello => "hello",
            Method::Status => "status",
            Method::GetDocument => "get_document",
            Method::ApplyDocument => "apply_document",
            Method::ProposeDocument => "propose_document",
            Method::DecideProposal => "decide_proposal",
            Method::OpenPath => "open_path",
            Method::Focus => "focus",
        }
    }
}

/// Petición ya leída.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: u64,
    pub method: String,
    pub params: Value,
}

/// Una línea que no se pudo leer como petición. `id` va si alcanzó a leerse.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseFailure {
    pub id: Option<u64>,
    pub message: String,
}

/// Lee una línea JSON como petición `{"id", "method", "params"}`.
pub fn parse_request(line: &[u8]) -> Result<Request, ParseFailure> {
    let fail = |id: Option<u64>, message: &str| ParseFailure {
        id,
        message: message.to_string(),
    };
    let value: Value =
        serde_json::from_slice(line).map_err(|_| fail(None, "the message is not valid JSON"))?;
    let Value::Object(mut obj) = value else {
        return Err(fail(None, "the message must be a JSON object"));
    };
    let Some(id) = obj.get("id").and_then(Value::as_u64) else {
        return Err(fail(None, "missing `id` (unsigned integer)"));
    };
    let Some(method) = obj.get("method").and_then(Value::as_str).map(str::to_owned) else {
        return Err(fail(Some(id), "missing `method` (string)"));
    };
    let params = obj.remove("params").unwrap_or(Value::Null);
    Ok(Request { id, method, params })
}

/// Respuesta de éxito, como línea (sin salto final).
pub fn ok_line(id: u64, result: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"id": id, "result": result})).unwrap_or_default()
}

/// Respuesta de error, como línea (sin salto final). Sin `id` conocido va `null`.
pub fn err_line(id: Option<u64>, error: &BridgeError) -> Vec<u8> {
    serde_json::to_vec(&json!({"id": id, "error": error.body()})).unwrap_or_default()
}

/// Comparación de secretos en tiempo constante.
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = u8::from(a.len() != b.len());
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

/// El `token` de un `hello`, o `None` si el mensaje no trae uno válido.
pub fn hello_token(params: &Value) -> Option<&str> {
    params.get("token").and_then(Value::as_str)
}

/// Valor de `purpose` en un `hello` de una conexión que solo decide una propuesta (ver `session`).
pub const PURPOSE_DECISION: &str = "decision";

/// ¿El `hello` pide una conexión de solo decidir propuestas (`"purpose": "decision"`)?
pub fn hello_is_decision(params: &Value) -> bool {
    params.get("purpose").and_then(Value::as_str) == Some(PURPOSE_DECISION)
}

/// Resultado de un `hello` aceptado.
pub fn hello_result(app_version: &str) -> Value {
    json!({"app_version": app_version, "protocol": PROTOCOL})
}

fn bad(message: impl Into<String>) -> BridgeError {
    BridgeError::new(Code::BadRequest, message)
}

fn as_object(params: Value) -> Result<Map<String, Value>, BridgeError> {
    match params {
        Value::Null => Ok(Map::new()),
        Value::Object(m) => Ok(m),
        _ => Err(bad("`params` must be an object")),
    }
}

fn text_field(
    m: &Map<String, Value>,
    key: &str,
    max_chars: usize,
) -> Result<Option<String>, BridgeError> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            if s.chars().count() > max_chars {
                return Err(bad(format!("`{key}` is too long")));
            }
            if s.contains('\0') {
                return Err(bad(format!("`{key}` cannot contain null characters")));
            }
            Ok(Some(s.clone()))
        }
        Some(_) => Err(bad(format!("`{key}` must be a string"))),
    }
}

/// Valida los parámetros de un método (menos `hello`) y los deja en su forma canónica: solo las
/// claves conocidas y la etiqueta con los espacios normalizados y recortada a
/// [`MAX_LABEL_CHARS`]. Lo que falta o viene mal tipado da `bad_request`.
pub fn validate_params(method: Method, params: Value) -> Result<Value, BridgeError> {
    let m = as_object(params)?;
    match method {
        Method::Hello => Err(bad("`hello` was already done on this connection")),
        Method::Status | Method::Focus => Ok(json!({})),
        Method::GetDocument => {
            let tab = text_field(&m, "tab_id", MAX_TAB_ID)?;
            Ok(match tab {
                Some(t) if !t.is_empty() => json!({"tab_id": t}),
                _ => json!({}),
            })
        }
        Method::ApplyDocument | Method::ProposeDocument => {
            let tab = text_field(&m, "tab_id", MAX_TAB_ID)?
                .filter(|t| !t.is_empty())
                .ok_or_else(|| bad("missing `tab_id`"))?;
            let base = m
                .get("base_revision")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad("missing `base_revision` (unsigned integer)"))?;
            let label = text_field(&m, "label", usize::MAX)?
                .ok_or_else(|| bad("missing `label` (string)"))?;
            let label: String = label
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(MAX_LABEL_CHARS)
                .collect();
            let document = m
                .get("document")
                .filter(|d| d.is_object())
                .ok_or_else(|| bad("missing `document` (object)"))?;
            let mut out = json!({
                "tab_id": tab,
                "base_revision": base,
                "label": label,
                "document": document,
            });
            if method == Method::ProposeDocument {
                // Espera del usuario: se acota (un valor fuera de rango se ajusta, no se rechaza).
                let wait = match m.get("timeout_s") {
                    None | Some(Value::Null) => PROPOSE_DEFAULT_S,
                    Some(v) => v
                        .as_u64()
                        .ok_or_else(|| bad("`timeout_s` must be an unsigned integer"))?
                        .clamp(PROPOSE_MIN_S, PROPOSE_MAX_S),
                };
                out["timeout_s"] = json!(wait);
            }
            Ok(out)
        }
        Method::DecideProposal => {
            let tab = text_field(&m, "tab_id", MAX_TAB_ID)?
                .filter(|t| !t.is_empty())
                .ok_or_else(|| bad("missing `tab_id`"))?;
            let decision = match m.get("decision").and_then(Value::as_str) {
                Some(d @ ("apply" | "discard")) => d,
                Some(_) => return Err(bad("`decision` must be \"apply\" or \"discard\"")),
                None => return Err(bad("missing `decision` (\"apply\" or \"discard\")")),
            };
            Ok(json!({"tab_id": tab, "decision": decision}))
        }
        Method::OpenPath => {
            let path = text_field(&m, "path", MAX_PATH_CHARS)?
                .filter(|p| !p.trim().is_empty())
                .ok_or_else(|| bad("missing `path`"))?;
            Ok(json!({"path": path}))
        }
    }
}

/// Lleva un documento que llega por el puente a la forma normal del motor: la misma lectura que al
/// abrir un `.tlaku` (`Document::from_json`: versión, migración y validación). `Err` = `invalid`.
pub fn normalize_document(document: &Value) -> Result<Value, BridgeError> {
    let text = serde_json::to_string(document)
        .map_err(|e| BridgeError::new(Code::Invalid, e.to_string()))?;
    let doc = tlaku_doc::Document::from_json(&text)
        .map_err(|e| BridgeError::new(Code::Invalid, format!("invalid document: {e}")))?;
    serde_json::to_value(&doc).map_err(|e| BridgeError::new(Code::Invalid, e.to_string()))
}

/// Respuesta que da la interfaz a una petición reenviada.
#[derive(Debug, Clone, Deserialize)]
pub struct UiReply {
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: Option<UiError>,
}

/// Error de la interfaz.
#[derive(Debug, Clone, Deserialize)]
pub struct UiError {
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

impl UiReply {
    pub fn into_result(self) -> Result<Value, BridgeError> {
        match self.error {
            Some(e) => Err(BridgeError {
                code: Code::from_ui(&e.code),
                message: e.message,
                data: e.data,
            }),
            None => Ok(self.result.unwrap_or_else(|| json!({}))),
        }
    }
}

/// Lo que se manda a la interfaz en el evento `mcp://request`.
#[derive(Debug, Clone, Serialize)]
pub struct UiRequest<'a> {
    pub req: u64,
    pub method: &'a str,
    pub params: &'a Value,
}
