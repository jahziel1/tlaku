//! Leer y escribir proyectos `.tlaku` (JSON de `tlaku_doc::Document`).
//!
//! Misma lógica que `save_project`/`load_project` de la app (`apps/desktop/src-tauri/src/engine.rs`),
//! sin depender de ese crate: las fuentes de datos cercanas al archivo se guardan con ruta relativa
//! y se vuelven absolutas al leer; la escritura es atómica (archivo temporal y renombrado).

use crate::error::{ToolError, ToolResult};
use std::io::Write as _;
use std::path::Path;
use tlaku_doc::Document;

/// Importa un archivo de otro formato (SVG, DXF, imagen...) **sin leer nada más del disco** que
/// el archivo mismo: un SVG puede enlazar imágenes por ruta (`<image href="/etc/...">`), y el
/// agente o la web de donde salió no deben poder usarlo para leer archivos ajenos.
pub fn import_untrusted(path: &Path) -> Result<tlaku_doc::ImportResult, String> {
    tlaku_pipeline::import_file_untrusted(
        path,
        &tlaku_pipeline::ImportOptions::default(),
        &tlaku_pipeline::ImportExtras::default(),
    )
}

/// Como [`import_untrusted`], más los nombres de los elementos del SVG (`id`, `inkscape:label`,
/// `<title>`) casados con los objetos que salen; ver `svg_names`. Con `per_element` cada elemento
/// del SVG es un objeto. Los avisos del casado se suman a los del importador.
pub fn import_untrusted_named(
    path: &Path,
    per_element: bool,
) -> Result<(tlaku_doc::ImportResult, Vec<crate::svg_names::ElInfo>), String> {
    let mut result = import_untrusted(path)?;
    let named =
        crate::svg_names::name_objects(path, std::mem::take(&mut result.objects), per_element);
    result.objects = named.objects;
    result.warnings.extend(named.notes);
    Ok((result, named.names))
}

/// Como [`import_untrusted_named`] para un SVG que ya está **en memoria** (el texto que manda el
/// agente o un script): no escribe ningún archivo temporal ni lee nada del disco (ni siquiera las
/// imágenes que el SVG enlaza por ruta). Un SVG que solo trae imágenes incrustadas es un error.
pub fn import_svg_text_named(
    data: &[u8],
    per_element: bool,
) -> Result<(tlaku_doc::ImportResult, Vec<crate::svg_names::ElInfo>), String> {
    let mut result = tlaku_pipeline::import_svg_bytes_untrusted(
        data,
        &tlaku_pipeline::ImportOptions::default(),
        &tlaku_pipeline::ImportExtras::default(),
    )?;
    let named = crate::svg_names::name_objects_bytes(
        data,
        std::mem::take(&mut result.objects),
        per_element,
    );
    result.objects = named.objects;
    result.warnings.extend(named.notes);
    Ok((result, named.names))
}

pub fn load(path: &Path) -> ToolResult<Document> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))?;
    let mut doc = Document::from_json(&text)
        .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))?;
    if let Some(dir) = path.parent() {
        doc.absolutize_data_paths(dir);
    }
    Ok(doc)
}

/// Escribe `bytes` junto a `path` y lo renombra: un fallo a mitad no deja un archivo a medias.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> ToolResult<()> {
    let name = path
        .file_name()
        .ok_or_else(|| ToolError::new(format!("{} is not a file path.", path.display())))?;
    let mut tmp_name = name.to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        ToolError::new(format!("{}: {e}", path.display()))
    })
}

pub fn save(path: &Path, doc: &Document) -> ToolResult<usize> {
    let mut doc = doc.clone();
    if let Some(dir) = path.parent()
        && (!doc.variable_text.sources.is_empty() || doc.variable_text.csv_path.is_some())
    {
        doc.relativize_data_paths(dir);
    }
    let text = doc.to_json()?;
    write_atomic(path, text.as_bytes())?;
    Ok(text.len())
}
