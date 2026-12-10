//! Archivos que llegan a la app desde fuera: doble clic en un `.tlaku`, «Abrir con Tlaku», o un
//! segundo Tlaku lanzado con un archivo mientras ya hay uno abierto (instancia única).
//!
//! - **Arranque:** Windows y Linux pasan el archivo en los argumentos; macOS lo manda como evento
//!   `RunEvent::Opened` (con la app ya en marcha o recién lanzada).
//! - **Segundo Tlaku:** `tauri-plugin-single-instance` le pasa los argumentos al primero y el
//!   segundo se cierra solo; aquí se convierten en rutas y se mandan a la ventana principal.
//! - **Entrega:** mientras la interfaz no haya pedido sus pendientes (`open_requests_take`), las
//!   rutas se guardan; después se mandan por el evento `app://open-files`. La interfaz las abre con
//!   el flujo normal de abrir/importar (sin diálogos), cada una en una pestaña.
//!
//! `tlaku-desktop mcp ...` no pasa por aquí: `main.rs` lo atiende antes de arrancar Tauri, de modo
//! que el plugin de instancia única ni siquiera se registra en ese proceso.

use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// Evento hacia la ventana principal con rutas por abrir.
pub const EVENT_OPEN_FILES: &str = "app://open-files";
/// Tope de archivos por entrega (un arreglo de argumentos no debe abrir cientos de pestañas).
pub const MAX_PATHS: usize = 16;

#[derive(Default)]
struct Inner {
    pending: Vec<String>,
    ready: bool,
}

/// Rutas pendientes de entregar a la interfaz.
#[derive(Default)]
pub struct OpenFilesState(Mutex<Inner>);

#[derive(Serialize, Clone)]
struct OpenFilesEvent<'a> {
    paths: &'a [String],
}

/// Rutas de archivos entre los argumentos de una línea de comandos (sin el nombre del programa).
/// Se descartan las opciones (`-x`, `--x`, `-psn_…` de macOS) y lo que no sea un archivo existente.
pub fn launch_paths<I, S>(args: I, is_file: impl Fn(&Path) -> bool) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out: Vec<String> = Vec::new();
    for a in args {
        let a = a.as_ref();
        if a.is_empty() || a.starts_with('-') || !is_file(Path::new(a)) {
            continue;
        }
        if !out.iter().any(|p| p == a) {
            out.push(a.to_string());
        }
        if out.len() == MAX_PATHS {
            break;
        }
    }
    out
}

impl OpenFilesState {
    /// Entrega rutas: si la interfaz aún no pidió las suyas, se guardan; si ya, van por el evento.
    pub fn deliver(&self, app: &AppHandle, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if inner.ready {
            drop(inner);
            let _ = app.emit_to("main", EVENT_OPEN_FILES, OpenFilesEvent { paths: &paths });
        } else {
            for p in paths {
                if !inner.pending.contains(&p) && inner.pending.len() < MAX_PATHS {
                    inner.pending.push(p);
                }
            }
        }
    }

    /// Guarda rutas de arranque sin emitir nada (la interfaz todavía no existe).
    pub fn push_initial(&self, paths: Vec<String>) {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for p in paths {
            if !inner.pending.contains(&p) && inner.pending.len() < MAX_PATHS {
                inner.pending.push(p);
            }
        }
    }

    /// La interfaz recoge lo pendiente y, desde ahora, recibe lo nuevo por evento.
    pub fn take(&self) -> Vec<String> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.ready = true;
        std::mem::take(&mut inner.pending)
    }
}

/// Archivos con los que se lanzó la app, y a partir de aquí los que lleguen por evento.
#[tauri::command(rename_all = "snake_case")]
pub fn open_requests_take(state: State<'_, OpenFilesState>) -> Vec<String> {
    state.take()
}

/// Un segundo Tlaku se lanzó con `argv`: se abren sus archivos aquí y la ventana pasa al frente.
pub fn on_second_instance(app: &AppHandle, argv: &[String]) {
    let paths = launch_paths(argv.iter().skip(1), |p| p.is_file());
    app.state::<OpenFilesState>().deliver(app, paths);
    crate::mcp_bridge::focus_main(app);
}

/// macOS: el sistema pidió abrir estas direcciones (`file://…`).
#[cfg(target_os = "macos")]
pub fn on_opened(app: &AppHandle, urls: &[tauri::Url]) {
    let paths: Vec<String> = urls
        .iter()
        .filter_map(|u| u.to_file_path().ok())
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .take(MAX_PATHS)
        .collect();
    app.state::<OpenFilesState>().deliver(app, paths);
    crate::mcp_bridge::focus_main(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(_: &Path) -> bool {
        true
    }

    #[test]
    fn solo_quedan_los_archivos_existentes_sin_opciones() {
        let existing = |p: &Path| p.to_string_lossy().ends_with(".tlaku");
        let got = launch_paths(
            [
                "-psn_0_1234",
                "--flag",
                "/a/uno.tlaku",
                "/a/no_existe.svg",
                "",
                "/a/uno.tlaku",
                "/b/dos.tlaku",
            ],
            existing,
        );
        assert_eq!(got, vec!["/a/uno.tlaku", "/b/dos.tlaku"]);
    }

    #[test]
    fn hay_tope_de_archivos() {
        let args: Vec<String> = (0..40).map(|i| format!("/a/{i}.tlaku")).collect();
        assert_eq!(launch_paths(&args, all).len(), MAX_PATHS);
        assert!(launch_paths(Vec::<String>::new(), all).is_empty());
    }

    #[test]
    fn lo_pendiente_se_entrega_una_sola_vez() {
        let state = OpenFilesState::default();
        state.push_initial(vec![
            "/a.tlaku".into(),
            "/a.tlaku".into(),
            "/b.tlaku".into(),
        ]);
        assert_eq!(state.take(), vec!["/a.tlaku", "/b.tlaku"]);
        assert!(state.take().is_empty());
    }
}
