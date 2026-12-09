//! Opciones con las que arranca el servidor (las da `tlaku mcp`).

use std::path::PathBuf;

/// Tope por omisión del lado mayor de las imágenes que devuelve `tlaku_render_view`.
pub const DEFAULT_MAX_RENDER_PX: u32 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Carpetas donde se puede leer y escribir (`--allow-dir`). Sin ninguna, el servidor no toca
    /// archivos: solo trabaja con documentos nuevos en memoria.
    pub allow_dirs: Vec<PathBuf>,
    /// Tope del lado mayor de una vista en píxeles (`--max-image-px`).
    pub max_render_px: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            allow_dirs: Vec::new(),
            max_render_px: DEFAULT_MAX_RENDER_PX,
        }
    }
}
