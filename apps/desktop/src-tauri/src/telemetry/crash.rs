//! Cierres inesperados de Rust: el gancho de pánico anota `crash {src: "rust", at}` y escribe el lote en
//! la cola de disco **en el acto** (el proceso puede morir justo después).
//!
//! `at` es `módulo::archivo:línea` de **nuestro** código (`tlaku_raster::scan:196`), nunca el mensaje del
//! pánico (puede traer rutas o textos del usuario) ni la ruta del archivo. Si el pánico ocurre en código
//! de terceros o en una ruta que no reconocemos, `at` es [`UNKNOWN_AT`].

use super::schema::{Event, is_crash_at};

/// Lo que se manda cuando el pánico no es de un archivo nuestro.
pub const UNKNOWN_AT: &str = "other:0";

/// Paquete de la app de escritorio (`apps/desktop/src-tauri`).
const DESKTOP_CRATE: &str = "tlaku_desktop";

/// `módulo::archivo:línea` a partir de `Location::file()` y `Location::line()`. Solo se mira la ruta
/// **relativa a nuestro árbol** (`crates/<paquete>/src/...` o `apps/desktop/src-tauri/src/...`), en
/// cualquier parte de la ruta (con `--remap-path-prefix` o rutas absolutas también sirve). Cualquier otra
/// cosa (registro de Cargo, la biblioteca estándar, rutas de otro equipo) da [`UNKNOWN_AT`].
pub fn crash_at(file: &str, line: u32) -> String {
    module_of(file)
        .map(|m| format!("{m}:{line}"))
        .filter(|at| is_crash_at(at))
        .unwrap_or_else(|| UNKNOWN_AT.to_string())
}

fn module_of(file: &str) -> Option<String> {
    let normalized = file.replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').filter(|p| !p.is_empty()).collect();
    // El código de terceros baja de `.cargo/registry`, `.cargo/git` o `rustlib`: nunca es nuestro.
    if parts
        .iter()
        .any(|p| matches!(*p, "registry" | "git" | "rustlib" | ".cargo" | "vendor"))
    {
        return None;
    }
    let (krate, rest) = if let Some(i) = parts
        .windows(3)
        .position(|w| w[0] == "crates" && w[1].starts_with("tlaku-") && w[2] == "src")
    {
        (parts[i + 1].replace('-', "_"), &parts[i + 3..])
    } else {
        let i = parts
            .windows(3)
            .position(|w| w[0] == "desktop" && w[1] == "src-tauri" && w[2] == "src")?;
        (DESKTOP_CRATE.to_string(), &parts[i + 3..])
    };
    let mut segments = vec![krate];
    for (i, part) in rest.iter().enumerate() {
        let last = i + 1 == rest.len();
        let name = if last {
            part.strip_suffix(".rs")?
        } else {
            part
        };
        // `lib.rs`, `main.rs` y `mod.rs` son la raíz del módulo, no un módulo con ese nombre.
        if last && matches!(name, "lib" | "main" | "mod") {
            continue;
        }
        segments.push(name.to_string());
    }
    Some(segments.join("::"))
}

/// El evento de cierre de Rust para un pánico en `file:line`.
pub fn crash_event(file: &str, line: u32) -> Event {
    Event::Crash {
        src: "rust".to_string(),
        at: crash_at(file, line),
    }
}

/// Engancha el gancho de pánico (una sola vez), encadenando el que ya hubiera. Nunca lee el mensaje.
pub fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let (file, line) = info.location().map_or(("", 0), |l| (l.file(), l.line()));
            super::global().record_crash_now(crash_event(file, line));
            previous(info);
        }));
    });
}
