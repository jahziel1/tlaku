//! Archivo de descubrimiento `mcp-bridge.json`: cómo encuentra el cliente MCP el socket y el token.
//!
//! Se escribe con permisos 0600 (en Unix) y de forma atómica (archivo temporal y renombrado), se
//! reescribe en cada arranque del puente y se borra al apagarlo. Solo lo borra quien lo escribió:
//! si otra instancia (por ejemplo una de desarrollo) lo reemplazó, no se toca.

use serde::{Deserialize, Serialize};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Nombre del archivo dentro de la carpeta de datos de la app.
pub const FILE_NAME: &str = "mcp-bridge.json";
/// Variable de entorno que cambia la ruta del archivo (para pruebas y desarrollo).
pub const ENV_OVERRIDE: &str = "TLAKU_BRIDGE_FILE";

/// Dónde escucha el puente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SocketAddr {
    /// Socket Unix (macOS y Linux).
    Unix { path: String },
    /// Tubería con nombre de Windows (`\\.\pipe\...`).
    Pipe { name: String },
}

impl SocketAddr {
    /// La dirección de un socket en esta plataforma.
    pub fn for_path(path: &Path) -> SocketAddr {
        let text = path.to_string_lossy().into_owned();
        if cfg!(windows) {
            SocketAddr::Pipe { name: text }
        } else {
            SocketAddr::Unix { path: text }
        }
    }
}

/// Contenido del archivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discovery {
    pub version: u32,
    pub pid: u32,
    pub token: String,
    pub socket: SocketAddr,
}

/// Ruta del archivo: la de `TLAKU_BRIDGE_FILE` si existe, si no `<carpeta de datos>/mcp-bridge.json`.
pub fn file_path(app_data_dir: &Path, env_override: Option<&str>) -> PathBuf {
    match env_override.filter(|v| !v.trim().is_empty()) {
        Some(p) => PathBuf::from(p),
        None => app_data_dir.join(FILE_NAME),
    }
}

/// Escribe el archivo de forma atómica y con permisos 0600.
pub fn write(path: &Path, d: &Discovery) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ruta sin nombre de archivo"))?
        .to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let bytes = serde_json::to_vec_pretty(d).map_err(io::Error::other)?;
    let result = (|| {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Lee el archivo (lo usan las pruebas y la comprobación de dueño).
pub fn read(path: &Path) -> io::Result<Discovery> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

/// Borra el archivo solo si lo escribimos nosotros (mismo `pid` y `token`).
pub fn remove_if_ours(path: &Path, ours: &Discovery) {
    if let Ok(found) = read(path)
        && found.pid == ours.pid
        && found.token == ours.token
    {
        let _ = std::fs::remove_file(path);
    }
}
