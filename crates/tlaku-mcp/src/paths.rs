//! Carpetas permitidas (`--allow-dir`): toda ruta que una herramienta lee o escribe pasa por aquí.
//!
//! Reglas (plan 1.7):
//! - Las carpetas se canonizan al arrancar (enlaces simbólicos resueltos).
//! - Se rechaza cualquier ruta con `..`, aunque terminara dentro: el agente no necesita esa forma.
//! - Una ruta relativa se interpreta desde la primera carpeta permitida.
//! - Se canoniza el destino (o, al escribir, su carpeta y el archivo si ya existe) y debe quedar
//!   dentro de alguna carpeta permitida: un enlace que sale de ellas se rechaza.
//! - Solo se leen y escriben las extensiones que la herramienta declara (nunca `.bashrc`,
//!   `.ssh/...` ni binarios cualquiera).
//! - Al escribir no se crean carpetas ni se pisa un archivo sin `overwrite`.

use crate::error::{ToolError, ToolResult};
use std::path::{Component, Path, PathBuf};

/// Tope de tamaño de un archivo que se abre (MB).
const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct AllowedDirs {
    /// Canónicas y sin repetir.
    dirs: Vec<PathBuf>,
}

/// `canonicalize` sin el prefijo `\\?\` que Windows le pone a las rutas con letra de unidad
/// (`\\?\C:\…` → `C:\…`). Así las rutas que se guardan en un `.tlaku` son las normales, las
/// que la app y otros programas abren sin problema. Las rutas de red (`\\?\UNC\…`) se dejan
/// como están. Todas las comparaciones usan esta misma forma.
fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let canon = path.canonicalize()?;
    #[cfg(windows)]
    if let Some(rest) = canon.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && let [drive, b':', b'\\', ..] = rest.as_bytes()
        && drive.is_ascii_alphabetic()
    {
        return Ok(PathBuf::from(rest));
    }
    Ok(canon)
}

impl AllowedDirs {
    /// Canoniza las carpetas; una que no existe o no es carpeta es un error de arranque.
    pub fn new(dirs: &[PathBuf]) -> Result<Self, String> {
        let mut out: Vec<PathBuf> = Vec::new();
        for d in dirs {
            let canon = canonical(d).map_err(|e| format!("--allow-dir {}: {e}", d.display()))?;
            if !canon.is_dir() {
                return Err(format!("--allow-dir {}: no es una carpeta", d.display()));
            }
            if !out.contains(&canon) {
                out.push(canon);
            }
        }
        Ok(Self { dirs: out })
    }

    fn listing(&self) -> String {
        self.dirs
            .iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn contains(&self, path: &Path) -> bool {
        self.dirs.iter().any(|d| path.starts_with(d))
    }

    fn outside(&self, raw: &str) -> ToolError {
        if self.dirs.is_empty() {
            ToolError::new(format!(
                "Path '{raw}' rejected: the server was started without --allow-dir, so it cannot read or write files. \
                 Ask the user to restart `tlaku mcp --allow-dir <folder>`."
            ))
        } else {
            ToolError::new(format!(
                "Path '{raw}' is outside the allowed folders ({}). Use a path inside one of them \
                 (a relative path is resolved from {}).",
                self.listing(),
                self.dirs[0].display()
            ))
        }
    }

    /// Ruta absoluta sin `..` ni NUL; la relativa cuelga de la primera carpeta permitida.
    fn lexical(&self, raw: &str) -> ToolResult<PathBuf> {
        if raw.trim().is_empty() {
            return Err(ToolError::new("The path is empty."));
        }
        if raw.contains('\0') {
            return Err(ToolError::new("The path contains a NUL character."));
        }
        let path = Path::new(raw);
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(ToolError::new(format!(
                "Path '{raw}' rejected: '..' is not allowed. Give the full path inside an allowed folder ({}).",
                if self.dirs.is_empty() {
                    "none configured".to_string()
                } else {
                    self.listing()
                }
            )));
        }
        if path.is_absolute() {
            return Ok(path.to_path_buf());
        }
        let Some(base) = self.dirs.first() else {
            return Err(self.outside(raw));
        };
        Ok(base.join(path))
    }

    fn check_ext(raw: &str, path: &Path, exts: &[&str]) -> ToolResult<()> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if exts.contains(&ext.as_str()) {
            return Ok(());
        }
        Err(ToolError::new(format!(
            "File '{raw}' has an unsupported extension; this tool accepts: {}.",
            exts.iter()
                .map(|e| format!(".{e}"))
                .collect::<Vec<_>>()
                .join(", ")
        )))
    }

    /// Archivo existente y permitido que se puede leer.
    pub fn resolve_read(&self, raw: &str, exts: &[&str]) -> ToolResult<PathBuf> {
        let joined = self.lexical(raw)?;
        let canon = match canonical(&joined) {
            Ok(c) => c,
            Err(_) => {
                // No se revela si existe algo fuera de las carpetas permitidas.
                if !self.contains(&joined) {
                    return Err(self.outside(raw));
                }
                return Err(ToolError::new(format!("File '{raw}' does not exist.")));
            }
        };
        if !self.contains(&canon) {
            return Err(self.outside(raw));
        }
        if !canon.is_file() {
            return Err(ToolError::new(format!("'{raw}' is not a file.")));
        }
        Self::check_ext(raw, &canon, exts)?;
        let size = std::fs::metadata(&canon).map_or(0, |m| m.len());
        if size > MAX_READ_BYTES {
            return Err(ToolError::new(format!(
                "File '{raw}' is too large ({} MB, limit {} MB).",
                size / (1024 * 1024),
                MAX_READ_BYTES / (1024 * 1024)
            )));
        }
        Ok(canon)
    }

    /// Destino permitido para escribir un archivo. La carpeta debe existir; si el archivo ya
    /// existe hace falta `overwrite`.
    pub fn resolve_write(&self, raw: &str, exts: &[&str], overwrite: bool) -> ToolResult<PathBuf> {
        let joined = self.lexical(raw)?;
        let Some(name) = joined.file_name().map(|n| n.to_owned()) else {
            return Err(ToolError::new(format!("'{raw}' is not a file path.")));
        };
        let parent = joined.parent().unwrap_or(Path::new(""));
        let parent_canon = match canonical(parent) {
            Ok(c) => c,
            Err(_) => {
                if !self.contains(parent) {
                    return Err(self.outside(raw));
                }
                return Err(ToolError::new(format!(
                    "The folder of '{raw}' does not exist (the server does not create folders). \
                     Use an existing folder inside the allowed ones."
                )));
            }
        };
        if !self.contains(&parent_canon) {
            return Err(self.outside(raw));
        }
        let mut target = parent_canon.join(&name);
        // Un enlace en el destino que apunta fuera de las carpetas permitidas.
        if let Ok(meta) = std::fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                match canonical(&target) {
                    Ok(real) if self.contains(&real) => target = real,
                    _ => return Err(self.outside(raw)),
                }
            }
            if target.is_dir() {
                return Err(ToolError::new(format!("'{raw}' is a folder, not a file.")));
            }
            if !overwrite {
                return Err(ToolError::new(format!(
                    "File '{raw}' already exists. Pass overwrite: true to replace it, or choose another name."
                )));
            }
        }
        Self::check_ext(raw, &target, exts)?;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tlaku-mcp-paths-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        canonical(&dir).unwrap()
    }

    #[test]
    fn rejects_dotdot_and_foreign_paths() {
        let dir = scratch("a");
        let allowed = AllowedDirs::new(std::slice::from_ref(&dir)).unwrap();
        std::fs::write(dir.join("x.svg"), "<svg/>").unwrap();
        assert!(allowed.resolve_read("x.svg", &["svg"]).is_ok());
        let dotdot = dir.join("..").join("x.svg");
        assert!(
            allowed
                .resolve_read(dotdot.to_str().unwrap(), &["svg"])
                .is_err()
        );
        assert!(allowed.resolve_read("/etc/hosts", &["svg"]).is_err());
        assert!(allowed.resolve_write("/etc/x.svg", &["svg"], true).is_err());
        assert!(allowed.resolve_read("x.svg", &["dxf"]).is_err());
    }

    #[test]
    fn write_needs_overwrite_and_existing_folder() {
        let dir = scratch("b");
        let allowed = AllowedDirs::new(std::slice::from_ref(&dir)).unwrap();
        std::fs::write(dir.join("a.svg"), "x").unwrap();
        assert!(allowed.resolve_write("a.svg", &["svg"], false).is_err());
        assert!(allowed.resolve_write("a.svg", &["svg"], true).is_ok());
        assert!(
            allowed
                .resolve_write("nueva/a.svg", &["svg"], true)
                .is_err()
        );
        assert!(allowed.resolve_write("b.svg", &["svg"], false).is_ok());
        assert!(allowed.resolve_write("b.sh", &["svg"], false).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escaping_is_rejected() {
        let dir = scratch("c");
        let outside = scratch("c-out");
        std::fs::write(outside.join("secret.svg"), "<svg/>").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("salida")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.svg"), dir.join("ln.svg")).unwrap();
        let allowed = AllowedDirs::new(std::slice::from_ref(&dir)).unwrap();
        assert!(allowed.resolve_read("salida/secret.svg", &["svg"]).is_err());
        assert!(allowed.resolve_read("ln.svg", &["svg"]).is_err());
        assert!(
            allowed
                .resolve_write("salida/new.svg", &["svg"], true)
                .is_err()
        );
        assert!(allowed.resolve_write("ln.svg", &["svg"], true).is_err());
    }

    #[test]
    fn no_dirs_means_no_files() {
        let allowed = AllowedDirs::default();
        assert!(allowed.resolve_read("x.svg", &["svg"]).is_err());
        assert!(allowed.resolve_write("x.svg", &["svg"], true).is_err());
    }

    #[test]
    fn resolved_paths_are_plain() {
        let dir = scratch("d");
        std::fs::write(dir.join("a.svg"), "<svg/>").unwrap();
        let allowed = AllowedDirs::new(std::slice::from_ref(&dir)).unwrap();
        let read = allowed.resolve_read("a.svg", &["svg"]).unwrap();
        let write = allowed.resolve_write("b.svg", &["svg"], false).unwrap();
        for p in [read, write] {
            // Sin el prefijo `\\?\` de Windows: es la ruta que se guarda en el proyecto.
            assert!(!p.to_string_lossy().starts_with(r"\\?\"), "{}", p.display());
            assert!(p.is_absolute());
        }
    }
}
