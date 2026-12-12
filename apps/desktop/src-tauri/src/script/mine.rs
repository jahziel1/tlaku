//! «Mis scripts» (S3, etapa C): la carpeta propia de la app donde la persona guarda sus scripts
//! (`<datos de la app>/scripts/<nombre>.tlakuscript`).
//!
//! **Solo texto, nunca se ejecuta nada aquí.** Listar solo mira nombres, fechas y tamaños (la descripción
//! de un script la da `script_inspect` cuando la persona lo abre, igual que con cualquier archivo ajeno).
//! El nombre del archivo se **sanea** (sin rutas, sin caracteres reservados, sin puntos al inicio ni al
//! final) y el código pesa como mucho lo que un script (64 KiB, el tope del motor). Se escribe de forma
//! atómica. Un enlace simbólico o una carpeta dentro de la carpeta no cuentan como script.
//!
//! Importar y exportar son composiciones de la interfaz con el diálogo de archivos: leer un archivo
//! (`read_settings_backup`, con su tope) y guardarlo aquí, o leer de aquí y escribir donde se elija
//! (`write_settings_backup`). Por eso no hay comandos de ruta nuevos.

use crate::engine::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager};
use tlaku_i18n::tr;
use tlaku_script::Limits;

const DIR_NAME: &str = "scripts";
const EXT: &str = "tlakuscript";
const MAX_NAME_CHARS: usize = 80;
/// Scripts guardados como máximo (la carpeta no crece sin fin).
pub const MAX_SCRIPTS: usize = 500;
/// Nombre de archivo que reservan los sistemas de Windows (con cualquier extensión).
const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Lo que se muestra de un script guardado sin abrirlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MineInfo {
    /// Nombre (sin extensión): el del archivo.
    pub name: String,
    /// Última modificación, en milisegundos desde 1970.
    pub saved_at_ms: u64,
    pub size_bytes: u64,
}

fn io_error(path: &Path, e: &std::io::Error) -> String {
    format!("{}: {e}", path.display())
}

/// Un nombre ya limpio es válido como nombre de archivo (lo que `sanitize` deja y `list` acepta).
fn is_clean(name: &str) -> bool {
    let bad_char = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.chars().any(bad_char)
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && name.trim() == name
        && !RESERVED.contains(&name.split('.').next().unwrap_or("").to_lowercase().as_str())
}

/// Convierte lo que escribió la persona (o el nombre de un archivo) en un nombre de archivo seguro: quita la
/// extensión `.tlakuscript`, cambia separadores y caracteres reservados por `_`, quita puntos y espacios de
/// los bordes, corta a 80 caracteres y evita los nombres reservados de Windows. Un nombre que queda vacío es
/// un error. `../../x` da `_.._x`... sin salir nunca de la carpeta: el resultado no contiene separadores.
pub fn sanitize(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let suffix = format!(".{EXT}");
    let raw = match raw.len().checked_sub(suffix.len()) {
        Some(cut) if raw.is_char_boundary(cut) && raw[cut..].eq_ignore_ascii_case(&suffix) => {
            &raw[..cut]
        }
        _ => raw,
    };
    let bad_char = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    let mut name: String = raw
        .chars()
        .map(|c| if bad_char(c) { '_' } else { c })
        .collect();
    name = name
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    name = name
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    if name.is_empty() {
        return Err(tr!("desktop.script.mine_name_empty"));
    }
    if !is_clean(&name) {
        // Solo queda un nombre reservado de Windows (`con`, `nul`...): se le pone un guion bajo delante.
        name.insert(0, '_');
    }
    Ok(name)
}

fn file_of(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{EXT}"))
}

/// Datos de un archivo de la carpeta si es un script guardado: archivo normal (no enlace ni carpeta),
/// con la extensión y un nombre limpio.
fn info_of(path: &Path) -> Option<MineInfo> {
    if path.extension()?.to_str()? != EXT {
        return None;
    }
    let name = path.file_stem()?.to_str()?.to_string();
    if !is_clean(&name) {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let saved_at_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    Some(MineInfo {
        name,
        saved_at_ms,
        size_bytes: meta.len(),
    })
}

/// Scripts guardados, por nombre (sin distinguir mayúsculas). No lee su contenido.
pub fn list(dir: &Path) -> Vec<MineInfo> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<MineInfo> = entries
        .flatten()
        .filter_map(|e| info_of(&e.path()))
        .take(MAX_SCRIPTS)
        .collect();
    out.sort_by_key(|t| (t.name.to_lowercase(), t.name.clone()));
    out
}

/// Guarda (o reemplaza) el script `name` (se sanea: ver [`sanitize`]). Devuelve cómo quedó.
pub fn save(dir: &Path, name: &str, source: &str) -> Result<MineInfo, String> {
    let name = sanitize(name)?;
    let max = Limits::default().max_source_bytes;
    if source.len() > max {
        return Err(tr!("desktop.script.mine_too_big", kib = max / 1024));
    }
    let file = file_of(dir, &name);
    let replacing = info_of(&file).is_some();
    if !replacing && list(dir).len() >= MAX_SCRIPTS {
        return Err(tr!("desktop.script.mine_too_many", max = MAX_SCRIPTS));
    }
    fs::create_dir_all(dir).map_err(|e| io_error(dir, &e))?;
    write_atomic(&file, source)?;
    info_of(&file).ok_or_else(|| tr!("desktop.script.mine_read_back", path = file.display()))
}

/// Lee el código de un script guardado. **No lo ejecuta ni lo inspecciona.**
pub fn load(dir: &Path, name: &str) -> Result<String, String> {
    let name = sanitize(name)?;
    let file = file_of(dir, &name);
    let Some(info) = info_of(&file) else {
        return Err(tr!("desktop.script.mine_not_found", name = name));
    };
    let max = Limits::default().max_source_bytes;
    if info.size_bytes > max as u64 {
        return Err(tr!("desktop.script.mine_too_big", kib = max / 1024));
    }
    fs::read_to_string(&file).map_err(|e| io_error(&file, &e))
}

/// Borra el script. No es error que no exista. Es un borrado normal (la app no tiene papelera): la
/// interfaz pide confirmación antes.
pub fn remove(dir: &Path, name: &str) -> Result<(), String> {
    let name = sanitize(name)?;
    let file = file_of(dir, &name);
    // Solo se borra lo que `list` mostraría: nunca un enlace simbólico ni una carpeta.
    if info_of(&file).is_none() {
        return Ok(());
    }
    match fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error(&file, &e)),
    }
}

// ---------------------------------------------------------------------------
// Comandos de Tauri
// ---------------------------------------------------------------------------

fn mine_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join(DIR_NAME))
        .map_err(|e| tr!("desktop.script.mine_data_dir", err = e))
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|e| tr!("desktop.common.task_interrupted", err = e))?
}

/// Scripts de «Mis scripts» (nombre, fecha y tamaño; no se leen ni se ejecutan).
#[tauri::command(rename_all = "snake_case")]
pub async fn script_mine_list(app: AppHandle) -> Result<Vec<MineInfo>, String> {
    let dir = mine_dir(&app)?;
    blocking(move || Ok(list(&dir))).await
}

/// El código de un script guardado. La interfaz lo carga **sin inspeccionarlo ni ejecutarlo**.
#[tauri::command(rename_all = "snake_case")]
pub async fn script_mine_load(app: AppHandle, name: String) -> Result<String, String> {
    let dir = mine_dir(&app)?;
    blocking(move || load(&dir, &name)).await
}

/// Guarda (o reemplaza) un script; el nombre se sanea y devuelve el que quedó.
#[tauri::command(rename_all = "snake_case")]
pub async fn script_mine_save(
    app: AppHandle,
    name: String,
    source: String,
) -> Result<MineInfo, String> {
    let dir = mine_dir(&app)?;
    blocking(move || save(&dir, &name, &source)).await
}

/// Borra un script guardado (borrado normal; la interfaz confirma antes).
#[tauri::command(rename_all = "snake_case")]
pub async fn script_mine_delete(app: AppHandle, name: String) -> Result<(), String> {
    let dir = mine_dir(&app)?;
    blocking(move || remove(&dir, &name)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("tlaku-mis-scripts-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const SRC: &str = "tlaku.script({ name: 'x', run() {} });";

    #[test]
    fn guarda_lista_carga_y_borra() {
        let tmp = TempDir::new();
        let dir = tmp.0.join("datos/scripts");
        assert!(list(&dir).is_empty());
        let info = save(&dir, "  Llaveros ", SRC).unwrap();
        assert_eq!(info.name, "Llaveros");
        assert_eq!(info.size_bytes, SRC.len() as u64);
        save(&dir, "acrílico.tlakuscript", "// otro").unwrap();
        let names: Vec<_> = list(&dir).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["acrílico", "Llaveros"]);
        assert_eq!(load(&dir, "Llaveros").unwrap(), SRC);
        // Guardar con el mismo nombre reemplaza.
        save(&dir, "Llaveros", "// nuevo").unwrap();
        assert_eq!(load(&dir, "Llaveros").unwrap(), "// nuevo");
        assert_eq!(list(&dir).len(), 2);
        remove(&dir, "Llaveros").unwrap();
        remove(&dir, "Llaveros").unwrap();
        assert_eq!(list(&dir).len(), 1);
        assert!(
            load(&dir, "Llaveros")
                .unwrap_err()
                .contains("No existe el script")
        );
        assert!(!dir.join("acrílico.tlakuscript.tmp").exists());
    }

    #[test]
    fn los_nombres_raros_nunca_salen_de_la_carpeta() {
        let tmp = TempDir::new();
        let dir = tmp.0.join("scripts");
        for raw in [
            "../fuera",
            "../../etc/passwd",
            "a/b",
            "a\\b",
            "C:\\Windows\\x",
            "/abs/ruta",
            ".oculto",
            "fin.",
            "con:dos",
            "a\nb",
            "..\\..\\x",
            "x/../../y",
            "CON",
            "nul.txt",
            "  espacios  ",
            "x.TLAKUSCRIPT",
        ] {
            let info = save(&dir, raw, SRC).unwrap_or_else(|e| panic!("{raw:?}: {e}"));
            assert!(
                !info.name.contains(['/', '\\', ':']) && !info.name.starts_with('.'),
                "{raw:?} -> {:?}",
                info.name
            );
            // El archivo está exactamente dentro de la carpeta, nunca fuera.
            let file = file_of(&dir, &info.name);
            assert_eq!(file.parent().unwrap(), dir, "{raw:?}");
            assert!(file.exists(), "{raw:?}");
        }
        assert!(!tmp.0.join("fuera.tlakuscript").exists());
        assert!(!tmp.0.join("passwd.tlakuscript").exists());
        assert!(!tmp.0.join("etc").exists());
        // Un nombre vacío (o de solo puntos y espacios) es un error claro.
        for bad in ["", "   ", "...", " . ", ".."] {
            assert!(save(&dir, bad, SRC).is_err(), "{bad:?}");
        }
        // Largo: se corta a 80 caracteres.
        let long = save(&dir, &"x".repeat(300), SRC).unwrap();
        assert_eq!(long.name.chars().count(), MAX_NAME_CHARS);
        // Todo lo guardado vuelve en la lista y se puede abrir con el mismo nombre que dio `save`.
        for i in list(&dir) {
            assert_eq!(load(&dir, &i.name).unwrap(), SRC, "{}", i.name);
        }
        // Y el nombre de un archivo cualquiera se limpia igual (`sanitize` es idempotente).
        for i in list(&dir) {
            assert_eq!(sanitize(&i.name).unwrap(), i.name);
        }
    }

    #[test]
    fn el_tope_de_64_kib_es_exacto() {
        let tmp = TempDir::new();
        let max = Limits::default().max_source_bytes;
        assert_eq!(max, 64 * 1024);
        save(&tmp.0, "justo", &"a".repeat(max)).unwrap();
        let e = save(&tmp.0, "pasado", &"a".repeat(max + 1)).unwrap_err();
        assert!(e.contains("64 KiB"), "{e}");
        assert!(!file_of(&tmp.0, "pasado").exists());
        assert_eq!(load(&tmp.0, "justo").unwrap().len(), max);
        // Un archivo que llegó a la carpeta por fuera y pesa más no se carga.
        fs::write(file_of(&tmp.0, "gordo"), "a".repeat(max + 1)).unwrap();
        assert!(load(&tmp.0, "gordo").unwrap_err().contains("64 KiB"));
    }

    #[test]
    fn la_lista_omite_lo_que_no_es_un_script() {
        let tmp = TempDir::new();
        save(&tmp.0, "bueno", SRC).unwrap();
        fs::write(tmp.0.join("nota.txt"), "x").unwrap();
        fs::write(tmp.0.join(".oculto.tlakuscript"), "x").unwrap();
        fs::write(tmp.0.join("a:b.tlakuscript"), "x").ok();
        fs::create_dir(tmp.0.join("carpeta.tlakuscript")).unwrap();
        let names: Vec<_> = list(&tmp.0).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["bueno"]);
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_simbolico_no_cuenta_ni_se_lee_ni_se_borra() {
        let tmp = TempDir::new();
        let secret = tmp.0.join("secreto.txt");
        fs::write(&secret, "contraseña").unwrap();
        let dir = tmp.0.join("scripts");
        fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&secret, file_of(&dir, "enlace")).unwrap();
        assert!(list(&dir).is_empty());
        assert!(load(&dir, "enlace").is_err());
        remove(&dir, "enlace").unwrap();
        // El enlace sigue ahí y el archivo al que apunta intacto.
        assert!(
            fs::symlink_metadata(file_of(&dir, "enlace"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&secret).unwrap(), "contraseña");
    }

    #[test]
    fn la_carpeta_tiene_un_tope_de_scripts() {
        let tmp = TempDir::new();
        for i in 0..MAX_SCRIPTS {
            fs::write(file_of(&tmp.0, &format!("s{i}")), "x").unwrap();
        }
        assert_eq!(list(&tmp.0).len(), MAX_SCRIPTS);
        let e = save(&tmp.0, "uno más", SRC).unwrap_err();
        assert!(e.contains("500"), "{e}");
        // Reemplazar uno que ya existe sí se puede.
        save(&tmp.0, "s7", SRC).unwrap();
    }
}
