//! El motor en un **proceso hijo** que se mata a la fuerza si se pasa del tiempo (S3, etapa A).
//!
//! El gancho de interrupción de QuickJS corta los bucles de JavaScript, pero no una operación nativa
//! larga (una expresión regular catastrófica, una booleana enorme) ni un fallo de memoria del código C
//! del motor: eso colgaría o tumbaría la app. Por eso `script_inspect` y `script_run` de la app corren
//! el motor y aplican el lote en otro proceso (el mismo ejecutable con el argumento `script-worker`) y
//! esperan con un plazo; si el plazo se cumple, el padre lo mata (`Child::kill` + `wait`: sin zombis).
//!
//! Dos mitades:
//! - [`serve`]: lo que hace el hijo. Lee **una** petición JSON de stdin (con tope), corre `inspect` o
//!   `run` (motor + aplicar el lote, igual que en proceso) y escribe **una** respuesta JSON en stdout.
//!   No escribe nada más en stdout y no crea archivos (solo las tuberías).
//! - [`run_in_child`]: lo que hace el padre. Lanza, escribe la petición, lee la respuesta con tope y
//!   mata al hijo si pasa el plazo, si se pasa de tamaño o si la interfaz cancela.
//!
//! **Lo que cubre y lo que no.** Cubre cuelgues, caídas (señal o código distinto de 0) y respuestas
//! enormes o basura: la app responde con un error y sigue. No es un sandbox del sistema operativo: el
//! hijo tiene los mismos permisos que la app. Lo que impide que un script toque archivos o la máquina
//! sigue siendo el propio motor (sin E/S) y que este crate no dependa de crates de máquina. El tope de
//! memoria del sistema es una defensa extra: `RLIMIT_AS` de 1 GiB en Linux, Job Object con límite de
//! 1 GiB en Windows y **nada en macOS** (`RLIMIT_AS` no se respeta ahí).

use crate::apply::{ScriptRun, run_script_full};
use crate::engine::{ScriptEngine, ScriptMeta};
use crate::error::ScriptError;
use crate::limits::Limits;
use crate::quickjs::QuickJsEngine;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use tlaku_doc::Document;

/// Tope de la petición (el documento va dentro). Más que eso no es un diseño razonable.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;
/// Tope de la respuesta (el documento propuesto va dentro).
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
/// Memoria que el sistema deja al hijo (Linux y Windows). QuickJS ya está limitado a 32 MiB; esto
/// cubre el resto del hijo (el documento, el lote, el código C si se desboca).
pub const CHILD_MEMORY_BYTES: usize = 1024 * 1024 * 1024;
/// Si el padre desapareció y el hijo sigue colgado, él mismo se termina pasado este tiempo.
const SELF_DESTRUCT: Duration = Duration::from_secs(30);
/// Margen sobre los límites del motor para arrancar el hijo y mover el documento por las tuberías.
const MARGIN: Duration = Duration::from_secs(1);
/// Cada cuánto mira el padre el reloj y la bandera de cancelar.
const POLL: Duration = Duration::from_millis(10);

/// Lo que el padre le pide al hijo.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Leer lo que el archivo declara, sin llamar a `run`.
    Inspect { source: String },
    /// Correr el script y aplicar el lote sobre una copia del documento.
    Run {
        source: String,
        document: Box<Document>,
        selection: Vec<String>,
        #[serde(default)]
        values: Map<String, Value>,
        /// Ancho y alto de la cama del perfil activo (`tlaku.doc.bed_mm`); ausente = `null` para el script.
        #[serde(default)]
        bed_mm: Option<[f64; 2]>,
    },
}

/// Lo que el hijo contesta: lo mismo que daría el motor en proceso.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
// Un valor vive un instante (se arma, se serializa o se entrega): no vale la pena la indirección.
#[allow(clippy::large_enum_variant)]
pub enum Response {
    Inspect(Result<ScriptMeta, ScriptError>),
    Run(Result<ScriptRun, ScriptError>),
    /// El hijo no entendió la petición (JSON roto o más grande que el tope).
    Rejected(String),
}

impl Request {
    /// Plazo total de esta petición: lo que el motor puede tardar según `limits` más un margen.
    /// - `Inspect`: `inspect_time` (0,5 s) + 1 s = 1,5 s.
    /// - `Run`: `run_time` (2 s) + `batch_time` (10 s, aplicar el lote) + 1 s = 13 s.
    pub fn deadline(&self, limits: &Limits) -> Duration {
        match self {
            Request::Inspect { .. } => limits.inspect_time + MARGIN,
            Request::Run { .. } => limits.run_time + limits.batch_time + MARGIN,
        }
    }
}

/// Por qué el padre no pudo darle a la interfaz una respuesta del hijo. La app lo traduce.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerError {
    /// No se pudo lanzar el proceso hijo.
    Spawn(String),
    /// Pasó el plazo y se mató al hijo.
    TimedOut { limit_ms: u64 },
    /// La interfaz canceló y se mató al hijo.
    Cancelled,
    /// El hijo terminó sin dar respuesta: con código distinto de 0 o por una señal.
    Crashed {
        code: Option<i32>,
        signal: Option<i32>,
    },
    /// Lo que dijo el hijo no es una respuesta válida (basura, vacío, demasiado grande, otro tipo).
    BadResponse(String),
    /// La petición pasa el tope de tamaño; ni se lanza el hijo.
    RequestTooLarge { max_bytes: usize },
    /// El hijo dijo que no entendió la petición.
    Rejected(String),
    /// Falló una tubería.
    Io(String),
}

impl std::fmt::Display for WorkerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkerError::Spawn(e) => write!(f, "could not start the script process: {e}"),
            WorkerError::TimedOut { limit_ms } => {
                write!(f, "the script took more than {limit_ms} ms and was stopped")
            }
            WorkerError::Cancelled => f.write_str("the script was cancelled"),
            WorkerError::Crashed { code, signal } => {
                write!(f, "the script process ended unexpectedly")?;
                if let Some(s) = signal {
                    write!(f, " (signal {s})")?;
                } else if let Some(c) = code {
                    write!(f, " (code {c})")?;
                }
                Ok(())
            }
            WorkerError::BadResponse(e) => write!(f, "invalid reply from the script process: {e}"),
            WorkerError::RequestTooLarge { max_bytes } => {
                write!(f, "the request is larger than {max_bytes} bytes")
            }
            WorkerError::Rejected(e) => write!(f, "the script process rejected the request: {e}"),
            WorkerError::Io(e) => write!(f, "pipe error with the script process: {e}"),
        }
    }
}

impl std::error::Error for WorkerError {}

// ---------------------------------------------------------------------------------------------
// El hijo
// ---------------------------------------------------------------------------------------------

/// Atiende **una** petición: lee todo `input` (hasta el tope), responde por `output` y devuelve el código
/// de salida del proceso (0 si respondió). Antes de leer aplica las defensas del sistema ([`harden`]).
pub fn serve<R: Read, W: Write>(input: R, output: W) -> i32 {
    harden();
    serve_unhardened(input, output)
}

/// Como [`serve`] pero sin tope de memoria del sistema ni temporizador de autodestrucción: para probar
/// la lógica dentro del proceso de pruebas (que no debe limitarse ni morir sola).
pub fn serve_unhardened<R: Read, W: Write>(mut input: R, mut output: W) -> i32 {
    let mut buf = Vec::new();
    let limit = MAX_REQUEST_BYTES as u64 + 1;
    let response = match input.by_ref().take(limit).read_to_end(&mut buf) {
        Err(e) => Response::Rejected(format!("could not read the request: {e}")),
        Ok(_) if buf.len() > MAX_REQUEST_BYTES => Response::Rejected(format!(
            "the request is larger than {MAX_REQUEST_BYTES} bytes"
        )),
        Ok(_) => match serde_json::from_slice::<Request>(&buf) {
            Ok(request) => {
                drop(buf);
                handle(request)
            }
            Err(e) => Response::Rejected(format!("the request is not valid: {e}")),
        },
    };
    let rejected = matches!(response, Response::Rejected(_));
    let ok = serde_json::to_vec(&response)
        .map_err(std::io::Error::from)
        .and_then(|bytes| {
            output.write_all(&bytes)?;
            output.flush()
        })
        .is_ok();
    match (ok, rejected) {
        (true, false) => 0,
        (true, true) => 2,
        (false, _) => 3,
    }
}

/// El trabajo, sin tuberías: lo mismo que haría la app en proceso.
pub fn handle(request: Request) -> Response {
    let limits = Limits::default();
    match request {
        Request::Inspect { source } => Response::Inspect(QuickJsEngine.inspect(&source, &limits)),
        Request::Run {
            source,
            document,
            selection,
            values,
            bed_mm,
        } => Response::Run(run_script_full(
            &QuickJsEngine,
            &source,
            &document,
            &selection,
            &values,
            bed_mm,
            &limits,
        )),
    }
}

/// Defensas extra del hijo: tope de memoria del sistema (donde se puede) y un temporizador que lo
/// termina solo si el padre desapareció y él sigue colgado. La llama [`serve`]; es pública solo para
/// que el binario de pruebas reserve memoria **después** del tope, como lo haría un script desbocado.
#[doc(hidden)]
pub fn harden() {
    limit_memory(CHILD_MEMORY_BYTES);
    let _ = std::thread::Builder::new()
        .name("script-worker-watchdog".into())
        .spawn(|| {
            std::thread::sleep(SELF_DESTRUCT);
            std::process::exit(124);
        });
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn limit_memory(bytes: usize) {
    let lim = libc::rlimit {
        rlim_cur: bytes as libc::rlim_t,
        rlim_max: bytes as libc::rlim_t,
    };
    // SAFETY: `setrlimit` solo lee la estructura que le pasamos; si falla, seguimos sin tope.
    let _ = unsafe { libc::setrlimit(libc::RLIMIT_AS, &lim) };
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn limit_memory(bytes: usize) {
    use std::ffi::c_void;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: llamadas de la API de Windows con estructuras propias, inicializadas en ceros; si algo
    // falla, el hijo sigue sin tope del sistema (el motor conserva su límite de 32 MiB).
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.ProcessMemoryLimit = bytes;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast::<c_void>(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if set != 0 {
            let _ = AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }
}

/// macOS y el resto: `RLIMIT_AS` no se respeta, no hay tope del sistema (se dice en el doc del módulo).
#[cfg(not(any(target_os = "linux", windows)))]
fn limit_memory(_bytes: usize) {}

// ---------------------------------------------------------------------------------------------
// El padre
// ---------------------------------------------------------------------------------------------

/// Lanza `exe prefix_args...`, le manda `request`, espera la respuesta hasta `deadline` y la devuelve.
/// Si pasa el plazo mata al hijo y devuelve [`WorkerError::TimedOut`]. Siempre espera (`wait`) al
/// hijo antes de volver: no deja procesos zombi.
pub fn run_in_child(
    exe: &Path,
    prefix_args: &[&str],
    request: &Request,
    deadline: Duration,
) -> Result<Response, WorkerError> {
    run_in_child_cancellable(exe, prefix_args, request, deadline, None)
}

/// Como [`run_in_child`], y si `cancel` se sube a mitad de la espera mata al hijo y devuelve
/// [`WorkerError::Cancelled`].
pub fn run_in_child_cancellable(
    exe: &Path,
    prefix_args: &[&str],
    request: &Request,
    deadline: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<Response, WorkerError> {
    let payload = serde_json::to_vec(request).map_err(|e| WorkerError::Io(e.to_string()))?;
    if payload.len() > MAX_REQUEST_BYTES {
        return Err(WorkerError::RequestTooLarge {
            max_bytes: MAX_REQUEST_BYTES,
        });
    }
    let limit_ms = u64::try_from(deadline.as_millis()).unwrap_or(u64::MAX);
    let started = Instant::now();

    let mut cmd = Command::new(exe);
    cmd.args(prefix_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        // Sin ventana de consola parpadeando detrás de la app.
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| WorkerError::Spawn(e.to_string()))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else {
        reap(&mut child);
        return Err(WorkerError::Io("the pipes were not created".into()));
    };

    // Escribir y leer en hilos propios: un hijo que no lee o no escribe no puede colgar al padre.
    let writer = std::thread::spawn(move || {
        // Un error aquí (el hijo murió o no quiso leer) lo explica el estado de salida.
        let _ = stdin.write_all(&payload);
    });
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let r = stdout
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_to_end(&mut buf);
        let _ = tx.send((r, buf));
    });

    // El plazo y la cancelación se miran con la misma regla en las dos esperas.
    let stop = |child: &mut std::process::Child| -> Option<WorkerError> {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            reap(child);
            return Some(WorkerError::Cancelled);
        }
        if started.elapsed() >= deadline {
            reap(child);
            return Some(WorkerError::TimedOut { limit_ms });
        }
        None
    };

    // 1) La respuesta (el hijo cierra stdout al terminar) o el tope de tamaño.
    let outcome = loop {
        match rx.recv_timeout(POLL) {
            Ok(done) => break Ok(done),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(e) = stop(&mut child) {
                    break Err(e);
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                break Err(WorkerError::Io("the reader stopped".into()));
            }
        }
    };
    let (read, bytes) = match outcome {
        Ok(done) => done,
        Err(e) => {
            reap(&mut child);
            let _ = writer.join();
            let _ = reader.join();
            return Err(e);
        }
    };
    if bytes.len() > MAX_RESPONSE_BYTES {
        reap(&mut child);
        let _ = writer.join();
        let _ = reader.join();
        return Err(WorkerError::BadResponse(format!(
            "the reply is larger than {MAX_RESPONSE_BYTES} bytes"
        )));
    }

    // 2) Que el hijo termine de verdad (cerró stdout pero podría seguir vivo).
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if let Some(e) = stop(&mut child) {
                    let _ = writer.join();
                    let _ = reader.join();
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => {
                reap(&mut child);
                let _ = writer.join();
                let _ = reader.join();
                return Err(WorkerError::Io(e.to_string()));
            }
        }
    };
    let _ = writer.join();
    let _ = reader.join();

    if let Err(e) = read {
        return Err(WorkerError::Io(e.to_string()));
    }
    let response = serde_json::from_slice::<Response>(&bytes);
    if !status.success() {
        // Un hijo que respondió «no entendí» sale con 2: su mensaje es más útil que el código.
        if let Ok(Response::Rejected(m)) = response {
            return Err(WorkerError::Rejected(m));
        }
        return Err(WorkerError::Crashed {
            code: status.code(),
            signal: signal_of(&status),
        });
    }
    match response {
        Ok(Response::Rejected(m)) => Err(WorkerError::Rejected(m)),
        Ok(r) => Ok(r),
        Err(e) if bytes.is_empty() => Err(WorkerError::BadResponse(format!("empty reply ({e})"))),
        Err(e) => Err(WorkerError::BadResponse(e.to_string())),
    }
}

/// Matar y esperar: así el sistema libera el proceso (sin zombis).
fn reap(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn signal_of(status: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(not(unix))]
fn signal_of(_status: &std::process::ExitStatus) -> Option<i32> {
    None
}
