//! Servidor falso del puente de la app (protocolo v1) para probar el modo en vivo sin la app.
//!
//! Escucha en un socket local real de `interprocess` (socket Unix o named pipe de Windows), escribe
//! el archivo de descubrimiento y responde como lo haría la app: `hello`, `status`, `get_document`,
//! `apply_document` (con revisiones y conflictos), `propose_document` (modo propuesta: aplica, descarta,
//! caduca o espera la decisión que dé la prueba), `open_path` y `focus`. Las pruebas cambian su
//! estado para simular al usuario (`user_edit`), un trabajo en curso, el interruptor apagado...

#![allow(dead_code)]

use super::TempDir;
use interprocess::local_socket::{
    GenericFilePath, ListenerOptions,
    tokio::{Stream, prelude::*},
};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Debug, Clone)]
pub struct FakeTab {
    pub id: Value,
    pub name: String,
    pub path: Option<String>,
    pub revision: u64,
    pub doc: Value,
    pub job_running: bool,
}

#[derive(Debug, Clone)]
pub struct Applied {
    pub tab_id: Value,
    pub base_revision: u64,
    pub label: String,
}

/// Qué hace la app falsa con una propuesta (`propose_document`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProposeMode {
    /// El usuario pulsa «Aplicar» al instante.
    #[default]
    Apply,
    /// El usuario pulsa «Descartar» al instante.
    Discard,
    /// La propuesta caduca al instante.
    Expire,
    /// La propuesta queda abierta hasta que la prueba llame a `decide`; si el usuario edita la
    /// pestaña mientras tanto, caduca.
    Wait,
}

/// Una propuesta recibida.
#[derive(Debug, Clone)]
pub struct Proposal {
    pub tab_id: Value,
    pub base_revision: u64,
    pub label: String,
    pub timeout_s: u64,
    pub document: Value,
}

#[derive(Debug, Default)]
pub struct State {
    pub tabs: Vec<FakeTab>,
    pub active: usize,
    /// El `hello` responde con este error (`live_disabled`, `busy`...).
    pub hello_error: Option<String>,
    /// Si es `true`, la app lee las peticiones y no contesta (para probar el tiempo de espera).
    pub stall: bool,
    /// Una app anterior a las propuestas: `propose_document` es un método desconocido.
    pub no_propose: bool,
    pub applied: Vec<Applied>,
    pub propose_mode: ProposeMode,
    /// Propuestas recibidas, en orden.
    pub proposals: Vec<Proposal>,
    /// Hay una propuesta esperando (`ProposeMode::Wait`).
    pub proposal_open: bool,
    /// Decisión que da la prueba a la propuesta abierta (`applied` o `discarded`).
    pub decision: Option<String>,
    pub opened: Vec<String>,
    pub focused: usize,
    pub hellos: usize,
    /// El `purpose` de cada `hello` (`None` si no lo traía), en orden.
    pub hello_purposes: Vec<Option<String>>,
    /// Una app anterior a decidir desde el chat: `decide_proposal` es un método desconocido.
    pub no_decide: bool,
    /// Las decisiones que llegaron por `decide_proposal` (`apply` o `discard`), en orden.
    pub decide_requests: Vec<String>,
    /// Cuántas conexiones se aceptaron (para probar que reconecta).
    pub connections: usize,
}

pub struct FakeBridge {
    pub state: Arc<Mutex<State>>,
    pub discovery: PathBuf,
    /// Cada vez que sube, las conexiones abiertas se cierran.
    kick: Arc<AtomicU64>,
    _dir: TempDir,
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Documento vacío, como lo guarda un `.tlaku`.
pub fn empty_doc() -> Value {
    serde_json::from_str(&tlaku_doc::Document::default().to_json().unwrap()).unwrap()
}

pub fn tab(id: &str, name: &str) -> FakeTab {
    FakeTab {
        id: json!(id),
        name: name.to_string(),
        path: None,
        revision: 1,
        doc: empty_doc(),
        job_running: false,
    }
}

impl FakeBridge {
    /// Arranca el servidor falso con estas pestañas (la primera es la activa) y el token bueno.
    pub async fn start(tag: &str, tabs: Vec<FakeTab>) -> Self {
        Self::start_with(tag, tabs, TOKEN).await
    }

    /// Como `start`, pero el archivo de descubrimiento trae `discovery_token` (para probar un
    /// token malo).
    pub async fn start_with(tag: &str, tabs: Vec<FakeTab>, discovery_token: &str) -> Self {
        let dir = TempDir::new(&format!("b{tag}"));
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let (socket, address) = if cfg!(windows) {
            let name = format!(r"\\.\pipe\tlaku-mcp-test-{}-{n}", std::process::id());
            (json!({"kind": "pipe", "name": name}), name)
        } else {
            let path = dir.join("m.sock").display().to_string();
            (json!({"kind": "unix", "path": path}), path)
        };
        let discovery = dir.join("mcp-bridge.json");
        std::fs::write(
            &discovery,
            serde_json::to_string(&json!({
                "version": 1, "pid": std::process::id(), "token": discovery_token, "socket": socket
            }))
            .unwrap(),
        )
        .unwrap();

        let state = Arc::new(Mutex::new(State {
            tabs,
            ..State::default()
        }));
        let kick = Arc::new(AtomicU64::new(0));
        let name = address.as_str().to_fs_name::<GenericFilePath>().unwrap();
        let listener = ListenerOptions::new()
            .name(name)
            .create_tokio()
            .expect("el socket falso se crea");
        {
            let (state, kick) = (state.clone(), kick.clone());
            tokio::spawn(async move {
                while let Ok(conn) = listener.accept().await {
                    state.lock().unwrap().connections += 1;
                    tokio::spawn(serve(conn, state.clone(), kick.clone()));
                }
            });
        }
        Self {
            state,
            discovery,
            kick,
            _dir: dir,
        }
    }

    /// Cierra todas las conexiones abiertas (como si la app reiniciara el puente).
    pub fn kick_connections(&self) {
        self.kick.fetch_add(1, Ordering::SeqCst);
    }

    /// El usuario decide sobre la propuesta abierta (`applied` o `discarded`).
    pub fn decide(&self, decision: &str) {
        self.state.lock().unwrap().decision = Some(decision.to_string());
    }

    /// Espera (hasta 5 s) a que haya una propuesta abierta.
    pub async fn wait_for_proposal(&self) {
        for _ in 0..1000 {
            if self.state.lock().unwrap().proposal_open {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("la propuesta no llegó a la app falsa");
    }

    /// El usuario cambia el diseño de una pestaña desde la app: sube su revisión.
    pub fn user_edit(&self, tab_id: &str, doc: Value) {
        let mut s = self.state.lock().unwrap();
        let t = s.tabs.iter_mut().find(|t| t.id == json!(tab_id)).unwrap();
        t.doc = doc;
        t.revision += 1;
    }

    /// El usuario cierra una pestaña (o la app se reinició y sus ids ya no existen).
    pub fn close_tab(&self, tab_id: &str) {
        let mut s = self.state.lock().unwrap();
        s.tabs.retain(|t| t.id != json!(tab_id));
        s.active = 0;
    }

    pub fn set_job_running(&self, tab_id: &str, running: bool) {
        let mut s = self.state.lock().unwrap();
        s.tabs
            .iter_mut()
            .find(|t| t.id == json!(tab_id))
            .unwrap()
            .job_running = running;
    }

    pub fn tab(&self, tab_id: &str) -> FakeTab {
        let s = self.state.lock().unwrap();
        s.tabs
            .iter()
            .find(|t| t.id == json!(tab_id))
            .unwrap()
            .clone()
    }

    pub fn object_count(&self, tab_id: &str) -> usize {
        self.tab(tab_id).doc["objects"]
            .as_array()
            .map_or(0, Vec::len)
    }
}

fn err(id: &Value, code: &str, message: &str, data: Option<Value>) -> Value {
    let mut e = json!({"code": code, "message": message});
    if let Some(d) = data {
        e["data"] = d;
    }
    json!({"id": id, "error": e})
}

async fn serve(conn: Stream, state: Arc<Mutex<State>>, kick: Arc<AtomicU64>) {
    let generation = kick.load(Ordering::SeqCst);
    let mut io = BufReader::new(conn);
    let mut greeted = false;
    loop {
        let mut line = String::new();
        let n = tokio::select! {
            n = io.read_line(&mut line) => n.unwrap_or(0),
            () = wait_kick(&kick, generation) => 0,
        };
        if n == 0 {
            return;
        }
        let Ok(req) = serde_json::from_str::<Value>(line.trim()) else {
            return;
        };
        let id = req["id"].clone();
        let method = req["method"].as_str().unwrap_or("").to_string();
        let params = req["params"].clone();
        if !greeted {
            // Sin `hello` válido la app cierra sin responder nada.
            if method != "hello" || params["token"] != TOKEN {
                return;
            }
            greeted = true;
            let reply = {
                let mut s = state.lock().unwrap();
                s.hellos += 1;
                s.hello_purposes
                    .push(params["purpose"].as_str().map(str::to_string));
                match &s.hello_error {
                    Some(code) => err(&id, code, "refused by the test", None),
                    None => json!({"id": id, "result": {"app_version": "test", "protocol": 1}}),
                }
            };
            if write(&mut io, &reply).await.is_err() {
                return;
            }
            continue;
        }
        if state.lock().unwrap().stall {
            continue;
        }
        let reply = if method == "propose_document" && !state.lock().unwrap().no_propose {
            let r = propose(&state, &id, &params, &kick, generation).await;
            if r.is_null() {
                return; // la conexión se cayó mientras el usuario decidía
            }
            r
        } else {
            handle(&state, &id, &method, &params)
        };
        if write(&mut io, &reply).await.is_err() {
            return;
        }
    }
}

async fn wait_kick(kick: &AtomicU64, generation: u64) {
    while kick.load(Ordering::SeqCst) == generation {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

async fn write(io: &mut BufReader<Stream>, v: &Value) -> std::io::Result<()> {
    let mut text = serde_json::to_string(v).unwrap();
    text.push('\n');
    io.write_all(text.as_bytes()).await?;
    io.flush().await
}

/// `propose_document`: las mismas comprobaciones que `apply_document`; la decisión la da `propose_mode`.
async fn propose(
    state: &Mutex<State>,
    id: &Value,
    params: &Value,
    kick: &AtomicU64,
    generation: u64,
) -> Value {
    let (tab_id, base, mode) = {
        let mut s = state.lock().unwrap();
        let want = &params["tab_id"];
        let Some(i) = s.tabs.iter().position(|t| &t.id == want) else {
            return err(id, "not_found", "There is no tab \"missing\".", None);
        };
        let base = params["base_revision"].as_u64().unwrap_or(u64::MAX);
        if s.tabs[i].job_running {
            return err(id, "job_running", "a job is running", None);
        }
        if s.tabs[i].revision != base {
            let cur = s.tabs[i].revision;
            return err(
                id,
                "conflict",
                &format!("current_revision: {cur}"),
                Some(json!({"current_revision": cur})),
            );
        }
        let proposal = Proposal {
            tab_id: s.tabs[i].id.clone(),
            base_revision: base,
            label: params["label"].as_str().unwrap_or("").to_string(),
            timeout_s: params["timeout_s"].as_u64().unwrap_or(0),
            document: params["document"].clone(),
        };
        s.proposals.push(proposal);
        (s.tabs[i].id.clone(), base, s.propose_mode)
    };
    let decision = match mode {
        ProposeMode::Apply => "applied".to_string(),
        ProposeMode::Discard => "discarded".to_string(),
        ProposeMode::Expire => "expired".to_string(),
        ProposeMode::Wait => {
            state.lock().unwrap().proposal_open = true;
            let decision = loop {
                {
                    let mut s = state.lock().unwrap();
                    if let Some(d) = s.decision.take() {
                        break d;
                    }
                    let rev = s.tabs.iter().find(|t| t.id == tab_id).map(|t| t.revision);
                    if rev != Some(base) {
                        break "expired".to_string();
                    }
                }
                if kick.load(Ordering::SeqCst) != generation {
                    state.lock().unwrap().proposal_open = false;
                    return Value::Null;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            };
            state.lock().unwrap().proposal_open = false;
            decision
        }
    };
    let mut s = state.lock().unwrap();
    if decision == "applied" {
        let Some(i) = s.tabs.iter().position(|t| t.id == tab_id) else {
            return json!({"id": id, "result": {"decision": "expired"}});
        };
        s.tabs[i].doc = params["document"].clone();
        s.tabs[i].revision += 1;
        return json!({"id": id, "result": {"decision": "applied", "revision": s.tabs[i].revision}});
    }
    json!({"id": id, "result": {"decision": decision}})
}

fn handle(state: &Mutex<State>, id: &Value, method: &str, params: &Value) -> Value {
    let mut s = state.lock().unwrap();
    let find = |s: &State, want: &Value| -> Option<usize> {
        if want.is_null() {
            (!s.tabs.is_empty()).then_some(s.active)
        } else {
            s.tabs.iter().position(|t| &t.id == want)
        }
    };
    match method {
        "status" => {
            let tabs: Vec<Value> = s
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    json!({"tab_id": t.id, "name": t.name, "path": t.path, "revision": t.revision,
                           "active": i == s.active, "job_running": t.job_running})
                })
                .collect();
            json!({"id": id, "result": {"live_enabled": true, "tabs": tabs}})
        }
        // La decisión desde el chat: llega por otra conexión mientras `propose_document` espera.
        "decide_proposal" if s.no_decide => {
            err(id, "bad_request", "unknown method decide_proposal", None)
        }
        "decide_proposal" => {
            let decision = params["decision"].as_str().unwrap_or("");
            if !matches!(decision, "apply" | "discard") {
                return err(id, "bad_request", "decision must be apply or discard", None);
            }
            let Some(i) = s.tabs.iter().position(|t| t.id == params["tab_id"]) else {
                return err(id, "no_proposal", "that tab has no open proposal", None);
            };
            if !s.proposal_open {
                return err(id, "no_proposal", "that tab has no open proposal", None);
            }
            if decision == "apply" && s.tabs[i].job_running {
                return err(id, "busy", "a job is running", None);
            }
            s.decide_requests.push(decision.to_string());
            let revision = s.tabs[i].revision + 1;
            if decision == "apply" {
                s.decision = Some("applied".to_string());
                json!({"id": id, "result": {"decision": "applied", "revision": revision}})
            } else {
                s.decision = Some("discarded".to_string());
                json!({"id": id, "result": {"decision": "discarded"}})
            }
        }
        "get_document" => match find(&s, &params["tab_id"]) {
            None => err(id, "not_found", "There is no tab \"missing\".", None),
            Some(i) => {
                let t = &s.tabs[i];
                json!({"id": id, "result": {"tab_id": t.id, "name": t.name, "path": t.path,
                                             "revision": t.revision, "document": t.doc}})
            }
        },
        "apply_document" => {
            let Some(i) = find(&s, &params["tab_id"]) else {
                return err(id, "not_found", "There is no tab \"missing\".", None);
            };
            let base = params["base_revision"].as_u64().unwrap_or(u64::MAX);
            let label = params["label"].as_str().unwrap_or("").to_string();
            let tab_id = s.tabs[i].id.clone();
            if s.tabs[i].job_running {
                return err(id, "job_running", "a job is running", None);
            }
            if s.tabs[i].revision != base {
                let cur = s.tabs[i].revision;
                return err(
                    id,
                    "conflict",
                    &format!("current_revision: {cur}"),
                    Some(json!({"current_revision": cur})),
                );
            }
            s.applied.push(Applied {
                tab_id,
                base_revision: base,
                label,
            });
            s.tabs[i].doc = params["document"].clone();
            s.tabs[i].revision += 1;
            json!({"id": id, "result": {"revision": s.tabs[i].revision}})
        }
        "open_path" => {
            let path = params["path"].as_str().unwrap_or("").to_string();
            if !std::path::Path::new(&path).exists() {
                return err(id, "not_found", "no such file", None);
            }
            let n = s.tabs.len() + 1;
            let mut t = tab(&format!("t{n}"), "opened");
            t.path = Some(path.clone());
            let tab_id = t.id.clone();
            s.tabs.push(t);
            s.opened.push(path);
            json!({"id": id, "result": {"tab_id": tab_id}})
        }
        "focus" => {
            s.focused += 1;
            json!({"id": id, "result": {}})
        }
        other => err(id, "bad_request", &format!("unknown method {other}"), None),
    }
}
