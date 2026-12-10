//! Servidor del socket local del puente (`interprocess`: socket Unix o tubería con nombre).
//!
//! Un hilo acepta conexiones y cada conexión tiene su hilo: lee líneas (con tope de tamaño), las
//! pasa a la sesión y escribe la respuesta. Un solo cliente autenticado a la vez (ver `session`).
//! Sin tokio: el puente es sincrónico.

use super::discovery::{self, Discovery, SocketAddr};
use super::protocol::MAX_LINE;
use super::session::{Backend, Outcome, Session, Slot};
use interprocess::local_socket::traits::{Listener as _, Stream as _};
use interprocess::local_socket::{GenericFilePath, ListenerOptions, Stream, ToFsName};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Conexiones abiertas a la vez (con o sin autenticar): más se cierran de inmediato.
const MAX_CONNECTIONS: usize = 8;
/// Tiempo para mandar `hello` tras conectar.
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Cada cuánto el hilo que atiende mira la señal de apagado.
const TICK: Duration = Duration::from_millis(100);

/// Cómo arrancar el puente.
pub struct ServerConfig {
    /// Carpeta de datos de la app (el socket Unix vive en una subcarpeta privada de ella).
    pub app_data_dir: PathBuf,
    /// Archivo de descubrimiento.
    pub discovery_path: PathBuf,
    /// Token de este arranque.
    pub token: String,
    pub app_version: String,
}

/// Puente en marcha. `stop` (o soltarlo) apaga el socket y borra el archivo de descubrimiento.
pub struct BridgeServer {
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    socket_path: PathBuf,
    discovery_path: PathBuf,
    discovery: Discovery,
}

/// Token aleatorio de 64 caracteres hexadecimales (256 bits).
pub fn new_token() -> String {
    random_hex(32)
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("el sistema no pudo generar números aleatorios");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Largo máximo de una ruta de socket Unix que aceptamos (macOS permite 103 útiles, Linux 107).
const MAX_UNIX_PATH: usize = 96;

/// Carpeta donde vive el socket cuando la de datos queda demasiado larga: la de ejecución del
/// usuario (`XDG_RUNTIME_DIR`, privada, en Linux) o, si no hay, la temporal (por usuario en macOS).
fn fallback_base() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

/// Resumen estable (FNV-1a) de la carpeta de datos: da un nombre fijo a la carpeta de respaldo del
/// socket, para que un arranque que no cerró bien no deje una carpeta nueva cada vez.
fn short_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Ruta del socket. Unix: `<datos>/mcp-bridge/mcp.sock`; si es demasiado larga para un socket Unix
/// (carpetas de usuario largas), `<carpeta de ejecución o temporal>/tlaku-mcp-<resumen>/mcp.sock`
/// (nombre estable). Windows: una tubería con nombre al azar (`rand`).
pub fn socket_path(app_data_dir: &Path, rand: &str) -> PathBuf {
    if cfg!(windows) {
        return PathBuf::from(format!(r"\\.\pipe\tlaku-mcp-{rand}"));
    }
    let preferred = app_data_dir.join("mcp-bridge").join("mcp.sock");
    if preferred.as_os_str().len() <= MAX_UNIX_PATH {
        return preferred;
    }
    fallback_base()
        .join(format!(
            "tlaku-mcp-{}",
            short_hash(&app_data_dir.to_string_lossy())
        ))
        .join("mcp.sock")
}

#[cfg(unix)]
fn private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    // Si ya existía con otros permisos, se cierran.
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn private_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

fn name_of(path: &Path) -> io::Result<interprocess::local_socket::Name<'static>> {
    path.to_path_buf().to_fs_name::<GenericFilePath>()
}

/// ¿Hay alguien escuchando en `path`? (Otra instancia de la app viva.)
fn someone_listening(path: &Path) -> bool {
    name_of(path).is_ok_and(|n| Stream::connect(n).is_ok())
}

impl BridgeServer {
    pub fn start(cfg: ServerConfig, backend: Arc<dyn Backend>) -> io::Result<BridgeServer> {
        let socket_path = socket_path(&cfg.app_data_dir, &random_hex(8));
        if !cfg!(windows) {
            if let Some(dir) = socket_path.parent() {
                private_dir(dir)?;
            }
            if socket_path.exists() {
                if someone_listening(&socket_path) {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "otra instancia de Tlaku ya tiene abierto el puente",
                    ));
                }
                // Resto de una instancia que se cerró mal.
                let _ = std::fs::remove_file(&socket_path);
            }
        }
        let listener = ListenerOptions::new()
            .name(name_of(&socket_path)?)
            .create_sync()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600));
        }
        let discovery = Discovery {
            version: 1,
            pid: std::process::id(),
            token: cfg.token.clone(),
            socket: SocketAddr::for_path(&socket_path),
        };
        discovery::write(&cfg.discovery_path, &discovery)?;

        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared {
            token: Arc::from(cfg.token.as_str()),
            app_version: Arc::from(cfg.app_version.as_str()),
            slot: Arc::new(Slot::default()),
            connections: AtomicUsize::new(0),
            stop: Arc::clone(&stop),
            backend,
        });
        let accept = std::thread::Builder::new()
            .name("mcp-bridge-accept".into())
            .spawn(move || accept_loop(listener, shared))?;
        Ok(BridgeServer {
            stop,
            accept: Some(accept),
            socket_path,
            discovery_path: cfg.discovery_path,
            discovery,
        })
    }

    /// Ruta del socket (para las pruebas).
    #[cfg(all(test, unix))]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Apaga el puente: deja de aceptar, avisa a las conexiones, borra el archivo y el socket.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if self.stop.swap(true, Ordering::AcqRel) {
            return;
        }
        // Despierta el `accept` bloqueado con una conexión que no dice nada.
        if let Ok(n) = name_of(&self.socket_path) {
            let _ = Stream::connect(n);
        }
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
        discovery::remove_if_ours(&self.discovery_path, &self.discovery);
        if !cfg!(windows) {
            let _ = std::fs::remove_file(&self.socket_path);
            // La carpeta de respaldo (fuera de la de datos) no se deja huérfana; si no está vacía, no se toca.
            if let Some(dir) = self.socket_path.parent()
                && dir
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("tlaku-mcp-"))
            {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Shared {
    token: Arc<str>,
    app_version: Arc<str>,
    slot: Arc<Slot>,
    connections: AtomicUsize,
    stop: Arc<AtomicBool>,
    backend: Arc<dyn Backend>,
}

/// Lleva la cuenta de conexiones vivas mientras exista.
struct ConnGuard(Arc<Shared>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::AcqRel);
    }
}

fn accept_loop(listener: interprocess::local_socket::Listener, shared: Arc<Shared>) {
    loop {
        let stream = listener.accept();
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let Ok(stream) = stream else {
            // Un fallo de una conexión no apaga el puente; se espera un poco para no girar en vacío.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if shared.connections.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
            shared.connections.fetch_sub(1, Ordering::AcqRel);
            continue; // se cierra al soltarse
        }
        let guard = ConnGuard(Arc::clone(&shared));
        let conn_shared = Arc::clone(&shared);
        // Si no se pudo crear el hilo, el cierre de `guard` y de `stream` deja todo como estaba.
        let _ = std::thread::Builder::new()
            .name("mcp-bridge-conn".into())
            .spawn(move || serve_connection(stream, &conn_shared, &guard));
    }
}

/// Resultado de leer una línea con tope.
#[derive(Debug, PartialEq, Eq)]
pub enum LineRead {
    Line(Vec<u8>),
    TooLong,
    Eof,
}

/// Lector de líneas con tope de tamaño que sobrevive a los tiempos de espera: si la lectura da
/// `WouldBlock`/`TimedOut`, lo ya leído se conserva para la siguiente llamada.
#[derive(Debug)]
pub struct LineReader {
    buf: Vec<u8>,
    max: usize,
}

impl LineReader {
    pub fn new(max: usize) -> Self {
        LineReader {
            buf: Vec::new(),
            max,
        }
    }

    /// Lee la siguiente línea terminada en `\n` (sin incluirlo). Un error de espera agotada
    /// (`WouldBlock`/`TimedOut`) no pierde nada: se vuelve a llamar.
    pub fn read<R: BufRead>(&mut self, r: &mut R) -> io::Result<LineRead> {
        loop {
            let chunk = match r.fill_buf() {
                Ok(c) => c,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if chunk.is_empty() {
                // Fin de la conexión: una línea a medias sin salto final se descarta.
                return Ok(LineRead::Eof);
            }
            match chunk.iter().position(|&b| b == b'\n') {
                Some(i) => {
                    if self.buf.len() + i > self.max {
                        return Ok(LineRead::TooLong);
                    }
                    self.buf.extend_from_slice(&chunk[..i]);
                    r.consume(i + 1);
                    if self.buf.last() == Some(&b'\r') {
                        self.buf.pop();
                    }
                    return Ok(LineRead::Line(std::mem::take(&mut self.buf)));
                }
                None => {
                    if self.buf.len() + chunk.len() > self.max {
                        return Ok(LineRead::TooLong);
                    }
                    self.buf.extend_from_slice(chunk);
                    let n = chunk.len();
                    r.consume(n);
                }
            }
        }
    }
}

fn write_line(mut out: impl Write, line: &[u8]) -> io::Result<()> {
    out.write_all(line)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn is_idle(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// Atiende una conexión en su propio hilo. Al volver se suelta el `Stream` y la conexión se cierra
/// de verdad (el cliente ve el fin de archivo).
///
/// En Unix la lectura tiene un tiempo de espera de [`TICK`], con el que se mira la señal de apagado
/// y el plazo del `hello`. Las tuberías de Windows no admiten tiempos de espera: ahí un cliente
/// callado mantiene su hilo hasta que cierre o hable (la señal de apagado se mira en cada mensaje).
fn serve_connection(stream: Stream, shared: &Shared, _guard: &ConnGuard) {
    let _ = stream.set_recv_timeout(Some(TICK));
    let _ = stream.set_send_timeout(Some(Duration::from_secs(10)));
    let mut session = Session::new(
        Arc::clone(&shared.token),
        Arc::clone(&shared.app_version),
        Arc::clone(&shared.slot),
    );
    let mut reader = BufReader::with_capacity(64 * 1024, ReadRef(&stream));
    let mut lines = LineReader::new(MAX_LINE);
    let started = Instant::now();
    loop {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        if !session.authenticated() && started.elapsed() > HELLO_TIMEOUT {
            return;
        }
        let outcome = match lines.read(&mut reader) {
            Ok(LineRead::Line(line)) => session.handle_line(&line, shared.backend.as_ref()),
            Ok(LineRead::TooLong) => session.too_large(),
            Ok(LineRead::Eof) => return,
            Err(e) if is_idle(&e) => continue,
            Err(_) => return,
        };
        match outcome {
            Outcome::Reply(line) => {
                if write_line(WriteRef(&stream), &line).is_err() {
                    return;
                }
            }
            Outcome::Close => return,
            Outcome::ReplyAndClose(line) => {
                let _ = write_line(WriteRef(&stream), &line);
                return;
            }
        }
    }
}

/// `&Stream` como `Read`.
struct ReadRef<'a>(&'a Stream);

impl Read for ReadRef<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buf)
    }
}

/// `&Stream` como `Write`.
struct WriteRef<'a>(&'a Stream);

impl Write for WriteRef<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self.0).write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
    }
}
