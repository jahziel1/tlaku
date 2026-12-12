//! `import_svg`: SVG como texto o como archivo de una carpeta permitida.
//!
//! El SVG pasa por el mismo importador que la app (`tlaku-pipeline`, que usa `tlaku-svg`): curvas
//! conservadas, Y hacia arriba, un objeto por color. Un SVG recibido como texto se escribe en un
//! archivo temporal privado del proceso solo mientras se importa.

use super::{Batch, Effects, check_id};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, resolve_layer};
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_doc::affine;

/// Tamaño máximo del SVG que se recibe como texto.
const MAX_SVG_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ImportSvg {
    /// Base id of the imported objects: one object keeps it as is; several (one per color) become
    /// `<id>_1`, `<id>_2`... and share the group `<id>`, so `ids: ["<id>"]` in later
    /// operations moves them all. Omit to use "svg".
    pub id: Option<String>,
    /// SVG markup (up to 4 MB). Give this or `path`. Units: mm if the SVG says so, otherwise
    /// 96 px per inch. The SVG's Y axis is flipped to the document's (Y up).
    pub svg: Option<String>,
    /// Path of an `.svg` file inside an allowed folder. Give this or `svg`.
    pub path: Option<String>,
    /// Put everything in this layer (name, `#rrggbb` or index). Default: one layer per SVG color.
    pub layer: Option<LayerRef>,
    /// Move the imported block so its bottom-left corner lands at `[x, y]` mm. Default: keep the
    /// SVG's own position (its bottom-left at the origin).
    pub at: Option<[f64; 2]>,
    /// Keep one object per SVG element (path, rect, circle...) instead of one per color, so
    /// every state/part of a map or drawing is its own object. The notes list `object id =
    /// element name` (its inkscape:label, `<title>` or id). Default false.
    pub one_object_per_element: Option<bool>,
}

/// Carpeta temporal del proceso para los SVG recibidos como texto.
fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("tlaku-mcp-{}", std::process::id()))
}

pub fn import_svg(b: &mut Batch, p: &ImportSvg) -> ToolResult<Effects> {
    let base = p.id.as_deref().unwrap_or("svg");
    check_id(base)?;
    let per_element = p.one_object_per_element.unwrap_or(false);
    let (result, names) = match (&p.svg, &p.path) {
        (Some(text), None) => {
            if text.len() > MAX_SVG_BYTES {
                fail!(
                    "The svg text is too large ({} bytes, limit {MAX_SVG_BYTES}).",
                    text.len()
                );
            }
            let dir = temp_dir();
            std::fs::create_dir_all(&dir)
                .map_err(|e| ToolError::new(format!("Cannot create a temporary folder: {e}")))?;
            static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let file = dir.join(format!("in-{n}.svg"));
            std::fs::write(&file, text)
                .map_err(|e| ToolError::new(format!("Cannot write the temporary SVG: {e}")))?;
            let res = crate::project::import_untrusted_named(&file, per_element);
            let _ = std::fs::remove_file(&file);
            res
        }
        (None, Some(path)) => {
            let file = b.allowed.resolve_read(path, &["svg"])?;
            crate::project::import_untrusted_named(&file, per_element)
        }
        _ => fail!("Give exactly one of svg (the markup) or path (a file in an allowed folder)."),
    }
    .map_err(|e| {
        ToolError::new(format!(
            "{e} Check that the SVG has visible stroked or filled shapes and valid markup."
        ))
    })?;

    let mut objects = result.objects;
    let mut names = names;
    names.resize(objects.len(), None);
    if objects.is_empty() {
        fail!("The SVG has no paths to import.");
    }

    // Capa destino: la pedida, o las que trae el SVG por color.
    match &p.layer {
        Some(l) => {
            let color = resolve_layer(&mut b.doc, l, true)?;
            for o in &mut objects {
                o.layer = color;
            }
        }
        None => {
            for l in result.new_layers {
                if b.doc.layer(l.color).is_none() {
                    b.doc.layers.push(l);
                }
            }
        }
    }

    // Colocación: esquina inferior izquierda del bloque en `at`.
    if let Some(at) = p.at {
        if !at[0].is_finite() || !at[1].is_finite() {
            fail!("at must be two finite numbers [x, y] in mm.");
        }
        let bounds = objects
            .iter()
            .filter_map(|o| o.bounds())
            .reduce(tlaku_doc::union);
        if let Some(bb) = bounds {
            let t = affine::translate(at[0] - bb.min.x, at[1] - bb.min.y);
            for o in &mut objects {
                o.transform = affine::compose(&t, &o.transform);
            }
        }
    }

    let many = objects.len() > 1;
    let mut created = Vec::new();
    let mut named_ids: Vec<(String, String)> = Vec::new();
    // Con varios objetos, el grupo se llama como el id base y los objetos base_1, base_2...
    for (i, mut o) in objects.into_iter().enumerate() {
        let id = if many {
            b.claim_id(Some(&format!("{base}_{}", i + 1)), base)?
        } else {
            b.claim_id(p.id.as_deref(), "svg")?
        };
        o.id = id.clone();
        if many {
            o.group = Some(base.to_string());
        }
        if let Some(n) = names[i].take() {
            named_ids.push((id.clone(), n));
        }
        created.push(id);
        b.push(o);
    }
    let mut notes = result.warnings;
    if per_element {
        notes.extend(crate::svg_names::names_note(&named_ids));
    }
    Ok(Effects {
        created,
        notes,
        ..Effects::default()
    })
}
