//! Cliente del puente con la app de Tlaku (modo en vivo, protocolo v1).
//!
//! La app, cuando el usuario enciende «Conectar un agente de IA (MCP)», escribe un archivo de
//! descubrimiento (`mcp-bridge.json`) con un token y la dirección de un socket local. Este módulo
//! lo lee, conecta con `interprocess` (socket Unix o named pipe de Windows), saluda con `hello` y
//! manda peticiones de una línea JSON cada una (`{"id","method","params"}`).
//!
//! No hay estado global: [`Bridge`] vive dentro del servidor, conecta al usarse por primera vez y
//! reconecta si la conexión se cayó (la app se cerró y se volvió a abrir, por ejemplo). Todos los
//! fallos se convierten en mensajes claros en inglés para el agente ([`BridgeError::tool_error`]).
//!
//! Seguridad: el puente solo sabe leer y reemplazar documentos, abrir un archivo y traer la
//! ventana al frente. Nada de lo que expone toca la máquina.

use crate::error::ToolError;
use interprocess::local_socket::{
    GenericFilePath,
    tokio::{Stream, prelude::*},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// Identificador de la app: nombra su carpeta de datos (donde vive el archivo de descubrimiento).
const APP_ID: &str = "io.github.jahziel1.tlaku";
/// Nombre del archivo de descubrimiento.
const DISCOVERY_FILE: &str = "mcp-bridge.json";
/// Variable de entorno que cambia la ruta del archivo de descubrimiento (pruebas).
pub const BRIDGE_FILE_ENV: &str = "TLAKU_BRIDGE_FILE";
/// Versión del protocolo que habla este cliente.
const PROTOCOL: u64 = 1;
/// Tamaño máximo de un mensaje (una línea), en bytes.
pub const MAX_LINE_BYTES: usize = 32 * 1024 * 1024;
/// Espera por omisión de una petición.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
/// Espera para abrir el socket.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Espera por omisión del usuario ante una propuesta, en segundos (la app lo acota a 5-600).
pub const PROPOSE_DEFAULT_S: u64 = 120;
pub const PROPOSE_MIN_S: u64 = 5;
pub const PROPOSE_MAX_S: u64 = 600;
/// Margen que se suma a la espera de una propuesta: la app caduca la suya a los `timeout_s`
/// exactos y contesta `expired`; esto solo cubre una app que no responde.
const PROPOSE_GRACE: Duration = Duration::from_secs(20);

/// Cómo se conecta el servidor con la app.
#[derive(Debug, Clone)]
pub struct BridgeOptions {
    /// Archivo de descubrimiento. `None`: la variable `TLAKU_BRIDGE_FILE` o la ruta del sistema.
    pub file: Option<PathBuf>,
    /// Espera máxima de cada petición.
    pub timeout: Duration,
}

impl Default for BridgeOptions {
    fn default() -> Self {
        Self {
            file: None,
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

/// Ruta del archivo de descubrimiento que escribe la app en este sistema.
pub fn default_discovery_path() -> Option<PathBuf> {
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library")
            .join("Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            Some(x) => PathBuf::from(x),
            None => PathBuf::from(std::env::var_os("HOME")?)
                .join(".local")
                .join("share"),
        }
    };
    Some(base.join(APP_ID).join(DISCOVERY_FILE))
}

// ---------------------------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum BridgeError {
    /// La app no está abierta (o no tiene el puente encendido): no hay archivo o nadie escucha.
    NotRunning,
    /// La app respondió con un error del protocolo.
    Remote {
        code: String,
        message: String,
        data: Option<Value>,
    },
    /// La conexión falló (se cerró, no se pudo leer o escribir).
    Io(String),
    /// La app no respondió a tiempo.
    Timeout(String),
    /// Respuesta que no cumple el protocolo.
    Protocol(String),
}

const OPEN_HINT: &str = "Open the Tlaku app and turn on Help > Connect an AI agent (MCP).";

impl BridgeError {
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Remote { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn is_conflict(&self) -> bool {
        self.code() == Some("conflict")
    }

    /// Revisión de la app que acompaña a un conflicto, si la app la mandó.
    pub fn current_revision(&self) -> Option<u64> {
        let Self::Remote {
            message,
            data,
            code,
        } = self
        else {
            return None;
        };
        if code != "conflict" {
            return None;
        }
        if let Some(r) = data
            .as_ref()
            .and_then(|d| d.get("current_revision"))
            .and_then(Value::as_u64)
        {
            return Some(r);
        }
        // «... current_revision: 42 ...» o «... current_revision=42 ...» en el mensaje.
        let at = message.find("current_revision")?;
        let digits: String = message[at + "current_revision".len()..]
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    }

    /// El mensaje que lee el agente.
    pub fn message(&self) -> String {
        match self {
            Self::NotRunning => {
                format!("Tlaku is not open, or its live connection is off. {OPEN_HINT}")
            }
            Self::Remote { code, message, .. } => {
                // La app termina sus frases con punto: sin quitarlo saldría «..» en el mensaje.
                let message = message.trim().trim_end_matches('.');
                match code.as_str() {
                "live_disabled" => "Live connection is off: turn it on in Help > Connect an AI agent (MCP) inside Tlaku, then try again. \
                     (Without it you can still design in file mode and save a .tlaku in an allowed folder.)"
                    .to_string(),
                "busy" => "Tlaku is already connected to another agent (only one at a time). \
                           Close the other connection and try again."
                    .to_string(),
                "unauthorized" => "Tlaku rejected the connection token (the app may have been restarted). Try again; if it keeps failing, turn \
                     the live connection off and on in Help > Connect an AI agent (MCP)."
                    .to_string(),
                "not_found" => format!(
                    "Tlaku could not find it: {message}. Use tlaku_app_status to see the open tabs."
                ),
                "job_running" => "That tab is the source of a running job in Tlaku, so it cannot be changed now. \
                                  Nothing was changed. Wait for the user to finish or stop the job in the app."
                    .to_string(),
                "invalid" => format!(
                    "Tlaku could not load it: {message}. Nothing was changed. If you sent a batch, check the design with tlaku_check_design."
                ),
                "conflict" => format!("Tlaku reported a revision conflict: {message}"),
                "unsupported" => "This version of the Tlaku app does not support proposals yet. Update the app, or open the document \
                     without propose: true so your edits are applied directly."
                    .to_string(),
                "unsupported_decide" => "This version of the Tlaku app cannot take a decision from the chat yet. Nothing was changed: the user can decide in the Tlaku window."
                    .to_string(),
                _ => format!("Tlaku reported an error ({code}): {message}"),
                }
            }
            Self::Io(e) => format!(
                "The connection with Tlaku failed ({e}). The app may have been closed: check with tlaku_app_status and try again. \
                 If the change was a batch, nothing was confirmed here."
            ),
            Self::Timeout(what) => format!(
                "Tlaku did not answer {what} in time. The app may be busy or stuck; check with tlaku_app_status and try again."
            ),
            Self::Protocol(e) => format!(
                "Tlaku sent a reply this server cannot understand ({e}). Update both to the same version."
            ),
        }
    }

    pub fn tool_error(&self) -> ToolError {
        ToolError::new(self.message())
    }
}

impl From<BridgeError> for ToolError {
    fn from(e: BridgeError) -> Self {
        e.tool_error()
    }
}

// ---------------------------------------------------------------------------------------------
// Tipos de las respuestas
// ---------------------------------------------------------------------------------------------

/// Una pestaña de la app.
#[derive(Debug, Clone, Deserialize)]
pub struct TabStatus {
    /// Identificador de la pestaña, tal como lo manda la app (texto o número).
    pub tab_id: Value,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub job_running: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppStatus {
    #[serde(default)]
    pub live_enabled: bool,
    #[serde(default)]
    pub tabs: Vec<TabStatus>,
}

/// Lo que decidió el usuario ante una propuesta (`propose_document`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// El usuario pulsó «Aplicar»: la pestaña ya tiene el diseño propuesto (esta es su revisión).
    Applied { revision: u64 },
    /// El usuario pulsó «Descartar» (o cerró la ventana de la propuesta).
    Discarded,
    /// Caducó: el usuario no decidió a tiempo, cambió el diseño mientras tanto o cerró la pestaña.
    Expired,
}

/// Documento de una pestaña.
#[derive(Debug, Clone, Deserialize)]
pub struct AppDocument {
    pub tab_id: Value,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    pub revision: u64,
    /// El JSON del proyecto, tal como se guarda en un `.tlaku`.
    pub document: Value,
}

/// El identificador de pestaña como texto (para mostrarlo y compararlo).
pub fn tab_text(tab_id: &Value) -> String {
    match tab_id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// Conexión
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct Discovery {
    #[serde(default)]
    version: u64,
    token: String,
    socket: DiscoverySocket,
}

#[derive(Deserialize)]
struct DiscoverySocket {
    kind: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

impl Discovery {
    /// Dirección del socket como ruta de archivo (Unix) o de pipe (`\\.\pipe\...`).
    fn address(&self) -> Result<String, BridgeError> {
        let addr = match self.socket.kind.as_str() {
            "unix" => self.socket.path.clone(),
            "pipe" => self.socket.name.clone(),
            other => {
                return Err(BridgeError::Protocol(format!(
                    "unknown socket kind '{other}' in the discovery file"
                )));
            }
        };
        addr.filter(|a| !a.is_empty()).ok_or_else(|| {
            BridgeError::Protocol("the discovery file has no socket address".to_string())
        })
    }
}

struct Conn {
    /// Un solo flujo con búfer: se lee por línea y se escribe a través de él.
    io: BufReader<Stream>,
    next_id: u64,
}

/// Cómo falló una vuelta de petición y respuesta.
enum Round {
    /// La app respondió con un error (la conexión sigue sirviendo).
    Remote(BridgeError),
    /// Falló la conexión; `sent` dice si la petición llegó a escribirse completa.
    Broken { sent: bool, error: BridgeError },
}

impl Conn {
    async fn roundtrip(
        &mut self,
        method: &str,
        params: &Value,
        timeout: Duration,
    ) -> Result<Value, Round> {
        self.next_id += 1;
        let id = self.next_id;
        let mut line = serde_json::to_vec(&json!({"id": id, "method": method, "params": params}))
            .map_err(|e| Round::Broken {
            sent: false,
            error: BridgeError::Protocol(e.to_string()),
        })?;
        if line.len() >= MAX_LINE_BYTES {
            return Err(Round::Broken {
                sent: false,
                error: BridgeError::Protocol(format!(
                    "the request is larger than {} MiB",
                    MAX_LINE_BYTES / 1024 / 1024
                )),
            });
        }
        line.push(b'\n');
        let what = format!("to '{method}'");
        let write = async {
            self.io.write_all(&line).await?;
            self.io.flush().await
        };
        match tokio::time::timeout(timeout, write).await {
            Err(_) => {
                return Err(Round::Broken {
                    sent: false,
                    error: BridgeError::Timeout(what),
                });
            }
            Ok(Err(e)) => {
                return Err(Round::Broken {
                    sent: false,
                    error: BridgeError::Io(e.to_string()),
                });
            }
            Ok(Ok(())) => {}
        }
        let broken = |error| Round::Broken { sent: true, error };
        // Se descartan respuestas con otro id (de una petición que se abandonó por el tiempo).
        loop {
            let mut buf = Vec::new();
            let read = async {
                (&mut self.io)
                    .take(MAX_LINE_BYTES as u64 + 1)
                    .read_until(b'\n', &mut buf)
                    .await
            };
            let n = match tokio::time::timeout(timeout, read).await {
                Err(_) => return Err(broken(BridgeError::Timeout(what))),
                Ok(Err(e)) => return Err(broken(BridgeError::Io(e.to_string()))),
                Ok(Ok(n)) => n,
            };
            if n == 0 {
                return Err(broken(BridgeError::Io(
                    "the app closed the connection".into(),
                )));
            }
            if buf.len() > MAX_LINE_BYTES {
                return Err(broken(BridgeError::Protocol(
                    "reply larger than 32 MiB".into(),
                )));
            }
            let v: Value = serde_json::from_slice(&buf)
                .map_err(|e| broken(BridgeError::Protocol(format!("invalid JSON: {e}"))))?;
            if v.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
                return Err(Round::Remote(BridgeError::Remote {
                    code: err["code"].as_str().unwrap_or("internal").to_string(),
                    message: err["message"].as_str().unwrap_or("").to_string(),
                    data: err.get("data").cloned().filter(|d| !d.is_null()),
                }));
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

/// Métodos que se pueden repetir sin efectos dobles.
fn is_idempotent(method: &str) -> bool {
    matches!(method, "status" | "get_document" | "focus")
}

/// Cliente del puente: una conexión perezosa que se rehace sola.
pub struct Bridge {
    file: Option<PathBuf>,
    timeout: Duration,
    conn: tokio::sync::Mutex<Option<Conn>>,
}

impl Bridge {
    pub fn new(options: BridgeOptions) -> Self {
        Self {
            file: options.file,
            timeout: options.timeout,
            conn: tokio::sync::Mutex::new(None),
        }
    }

    /// Archivo de descubrimiento que se usa: el de las opciones, `TLAKU_BRIDGE_FILE` o el del
    /// sistema.
    fn discovery_file(&self) -> Option<PathBuf> {
        self.file
            .clone()
            .or_else(|| {
                std::env::var_os(BRIDGE_FILE_ENV)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
            })
            .or_else(default_discovery_path)
    }

    fn read_discovery(&self) -> Result<Discovery, BridgeError> {
        let Some(path) = self.discovery_file() else {
            return Err(BridgeError::NotRunning);
        };
        read_discovery_file(&path)
    }

    async fn connect(&self) -> Result<Conn, BridgeError> {
        self.connect_for(None).await
    }

    /// Conecta y saluda. Con `purpose` (`"decision"`), el `hello` lo dice: la app no cuenta esa
    /// conexión como el agente (solo admite uno a la vez) y en ella solo acepta `decide_proposal`.
    async fn connect_for(&self, purpose: Option<&str>) -> Result<Conn, BridgeError> {
        let disc = self.read_discovery()?;
        if disc.version != PROTOCOL {
            return Err(BridgeError::Protocol(format!(
                "the app speaks bridge protocol {} and this server speaks {PROTOCOL}",
                disc.version
            )));
        }
        let addr = disc.address()?;
        let name = addr
            .as_str()
            .to_fs_name::<GenericFilePath>()
            .map_err(|e| BridgeError::Protocol(format!("bad socket address: {e}")))?;
        let stream = match tokio::time::timeout(CONNECT_TIMEOUT, Stream::connect(name)).await {
            Err(_) => return Err(BridgeError::Timeout("when connecting".to_string())),
            // Archivo viejo de una app que se cerró sin borrarlo: nadie escucha.
            Ok(Err(_)) => return Err(BridgeError::NotRunning),
            Ok(Ok(s)) => s,
        };
        let mut conn = Conn {
            io: BufReader::new(stream),
            next_id: 0,
        };
        let mut hello = json!({
            "token": disc.token,
            "client": "tlaku-mcp",
            "version": env!("CARGO_PKG_VERSION"),
        });
        if let Some(p) = purpose {
            hello["purpose"] = json!(p);
        }
        match conn.roundtrip("hello", &hello, self.timeout).await {
            Ok(_) => Ok(conn),
            Err(Round::Remote(e)) => Err(e),
            // Sin token válido la app cierra sin responder nada.
            Err(Round::Broken {
                error: BridgeError::Io(_),
                ..
            }) => Err(BridgeError::Remote {
                code: "unauthorized".to_string(),
                message: "the app closed the connection during hello".to_string(),
                data: None,
            }),
            Err(Round::Broken { error, .. }) => Err(error),
        }
    }

    /// Manda una petición; conecta si hace falta y reconecta una vez si la conexión guardada se
    /// había caído.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, BridgeError> {
        self.request_within(method, params, self.timeout).await
    }

    /// Como [`Bridge::request`], con otra espera máxima (una propuesta espera al usuario).
    pub async fn request_within(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, BridgeError> {
        let mut guard = self.conn.lock().await;
        for attempt in 0..2 {
            let fresh = guard.is_none();
            if fresh {
                *guard = Some(self.connect().await?);
            }
            let conn = guard.as_mut().expect("conexión lista");
            match conn.roundtrip(method, &params, timeout).await {
                Ok(v) => return Ok(v),
                Err(Round::Remote(e)) => return Err(e),
                Err(Round::Broken { sent, error }) => {
                    *guard = None;
                    let retry = attempt == 0
                        && !fresh
                        && matches!(error, BridgeError::Io(_))
                        && (!sent || is_idempotent(method));
                    if !retry {
                        return Err(error);
                    }
                }
            }
        }
        Err(BridgeError::NotRunning)
    }

    // --- métodos del protocolo ---------------------------------------------------------------

    pub async fn status(&self) -> Result<AppStatus, BridgeError> {
        let v = self.request("status", json!({})).await?;
        serde_json::from_value(v).map_err(|e| BridgeError::Protocol(format!("status: {e}")))
    }

    /// Documento de la pestaña `tab` (la activa si es `None`).
    pub async fn get_document(&self, tab: Option<&Value>) -> Result<AppDocument, BridgeError> {
        let params = match tab {
            Some(t) => json!({"tab_id": t}),
            None => json!({}),
        };
        let v = self.request("get_document", params).await?;
        serde_json::from_value(v).map_err(|e| BridgeError::Protocol(format!("get_document: {e}")))
    }

    /// Reemplaza el documento de la pestaña como un solo paso de historial. Devuelve la
    /// revisión nueva.
    pub async fn apply_document(
        &self,
        tab: &Value,
        base_revision: u64,
        document: Value,
        label: &str,
    ) -> Result<u64, BridgeError> {
        let v = self
            .request(
                "apply_document",
                json!({
                    "tab_id": tab,
                    "base_revision": base_revision,
                    "document": document,
                    "label": label,
                }),
            )
            .await?;
        v.get("revision")
            .and_then(Value::as_u64)
            .ok_or_else(|| BridgeError::Protocol("apply_document without a revision".into()))
    }

    /// Propone el documento como reemplazo de la pestaña: la app lo muestra con Aplicar / Descartar
    /// y esta llamada espera la decisión del usuario (hasta `wait_s` segundos, acotados a 5-600).
    /// Mientras espera, la conexión con la app queda ocupada (el puente atiende una petición a la
    /// vez por conexión).
    pub async fn propose_document(
        &self,
        tab: &Value,
        base_revision: u64,
        document: Value,
        label: &str,
        wait_s: u64,
    ) -> Result<Decision, BridgeError> {
        let wait_s = wait_s.clamp(PROPOSE_MIN_S, PROPOSE_MAX_S);
        let v = self
            .request_within(
                "propose_document",
                json!({
                    "tab_id": tab,
                    "base_revision": base_revision,
                    "document": document,
                    "label": label,
                    "timeout_s": wait_s,
                }),
                Duration::from_secs(wait_s) + PROPOSE_GRACE,
            )
            .await
            .map_err(|e| unsupported_if_unknown(e, "unsupported"))?;
        match v.get("decision").and_then(Value::as_str) {
            Some("applied") => Ok(Decision::Applied {
                revision: v.get("revision").and_then(Value::as_u64).ok_or_else(|| {
                    BridgeError::Protocol("propose_document applied without a revision".into())
                })?,
            }),
            Some("discarded") => Ok(Decision::Discarded),
            Some("expired") => Ok(Decision::Expired),
            _ => Err(BridgeError::Protocol(
                "propose_document without a known decision".into(),
            )),
        }
    }

    /// El usuario decide en el chat (MCP Apps) sobre la propuesta abierta de `tab`: `apply` o
    /// `discard`. Va por una **conexión nueva de un solo uso** (mismo descubrimiento y token),
    /// porque la conexión principal está ocupada esperando esa misma propuesta en
    /// [`Bridge::propose_document`]. Devuelve `Applied` o `Discarded`.
    pub async fn decide_proposal(
        &self,
        tab: &Value,
        decision: &str,
    ) -> Result<Decision, BridgeError> {
        let mut conn = self.connect_for(Some("decision")).await?;
        let params = json!({"tab_id": tab, "decision": decision});
        let v = match conn
            .roundtrip("decide_proposal", &params, self.timeout)
            .await
        {
            Ok(v) => v,
            Err(Round::Remote(e)) => return Err(unsupported_if_unknown(e, "unsupported_decide")),
            Err(Round::Broken { error, .. }) => return Err(error),
        };
        match v.get("decision").and_then(Value::as_str) {
            Some("applied") => Ok(Decision::Applied {
                revision: v.get("revision").and_then(Value::as_u64).ok_or_else(|| {
                    BridgeError::Protocol("decide_proposal applied without a revision".into())
                })?,
            }),
            Some("discarded") => Ok(Decision::Discarded),
            _ => Err(BridgeError::Protocol(
                "decide_proposal without a known decision".into(),
            )),
        }
    }

    /// Abre un archivo en una pestaña nueva; devuelve el id de la pestaña.
    pub async fn open_path(&self, path: &Path) -> Result<Value, BridgeError> {
        let v = self
            .request("open_path", json!({"path": path.to_string_lossy()}))
            .await?;
        v.get("tab_id")
            .cloned()
            .ok_or_else(|| BridgeError::Protocol("open_path without a tab_id".into()))
    }

    pub async fn focus(&self) -> Result<(), BridgeError> {
        self.request("focus", json!({})).await.map(|_| ())
    }

    /// Busca la pestaña que el agente nombró (texto) entre las de la app.
    pub async fn resolve_tab(&self, wanted: &str) -> Result<TabStatus, ToolError> {
        let status = self.status().await?;
        status
            .tabs
            .iter()
            .find(|t| tab_text(&t.tab_id) == wanted)
            .cloned()
            .ok_or_else(|| {
                let open: Vec<String> = status.tabs.iter().map(|t| tab_text(&t.tab_id)).collect();
                ToolError::new(format!(
                    "Tlaku has no tab '{wanted}'. Open tabs: {}. Use one of them, or omit tab_id for the active tab.",
                    if open.is_empty() {
                        "none".to_string()
                    } else {
                        open.join(", ")
                    }
                ))
            })
    }
}

/// Una app anterior no conoce el método: la app responde `bad_request "unknown method"` y aquí
/// se vuelve el código `code` (`unsupported` para las propuestas, `unsupported_decide` para
/// decidir desde el chat).
fn unsupported_if_unknown(e: BridgeError, code: &str) -> BridgeError {
    match e {
        BridgeError::Remote {
            code: c, message, ..
        } if c == "bad_request" && message.contains("unknown method") => BridgeError::Remote {
            code: code.to_string(),
            message,
            data: None,
        },
        other => other,
    }
}

fn read_discovery_file(path: &Path) -> Result<Discovery, BridgeError> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(BridgeError::NotRunning),
        Err(e) => {
            return Err(BridgeError::Io(format!(
                "cannot read the discovery file {}: {e}",
                path.display()
            )));
        }
    };
    serde_json::from_str(&text)
        .map_err(|e| BridgeError::Protocol(format!("discovery file {}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(code: &str, message: &str) -> BridgeError {
        BridgeError::Remote {
            code: code.into(),
            message: message.into(),
            data: None,
        }
    }

    /// La app termina sus frases con punto; el mensaje para el agente no debe quedar con «..».
    #[test]
    fn messages_from_the_app_do_not_double_the_period() {
        for (code, msg) in [
            ("not_found", "There is no tab \"t1\"."),
            (
                "invalid",
                "\"a.tlaku\" could not be opened (unsupported format or damaged file).",
            ),
            ("conflict", "base_revision is stale."),
            ("internal", "The window did not answer in time."),
        ] {
            let text = remote(code, msg).message();
            assert!(!text.contains(".."), "{code}: {text}");
            assert!(text.contains(msg.trim_end_matches('.')), "{code}: {text}");
        }
    }

    /// Un `invalid` de `open_path` no habla de «el documento» ni manda a revisar un diseño que
    /// no se tocó.
    #[test]
    fn invalid_is_not_only_about_batches() {
        let text = remote("invalid", "x could not be opened.").message();
        assert!(text.contains("Nothing was changed"), "{text}");
        assert!(text.contains("If you sent a batch"), "{text}");
    }
}
