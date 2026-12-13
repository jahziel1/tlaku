//! `tlaku_import_design`: mete un diseño vectorial (SVG, DXF, PDF...) en un documento abierto.
//!
//! Sin esta herramienta, un SVG solo se podía abrir como documento aparte (`tlaku_open_document`).
//! Aquí se importa con el mismo camino que ese (`project::import_untrusted`: un SVG no lee las
//! imágenes que enlaza por ruta), se escala uniformemente a la medida pedida, se coloca por la
//! esquina inferior izquierda de su caja y se aplica como **un** lote (un paso de deshacer, y
//! también en la app si el documento está vinculado: `edit_doc`).

use super::image::{IMPORT_EXTS, check_at};
use super::{finish, reply};
use crate::describe::{BBox, bbox_of, layer_name, r3};
use crate::error::ToolResult;
use crate::fail;
use crate::layers::{LayerRef, resolve_layer_as};
use crate::ops::{
    Batch, PieceStats, check_id, compact_ids, filter_by_names, id_range, piece_stats, positive,
};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use crate::svg_names::ElInfo;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tlaku_doc::{LayerMode, ObjectKind, affine};

/// Formatos vectoriales que acepta (los mismos que `tlaku_open_document`, sin `.tlaku`).
/// Nombres de elementos SVG que lista la respuesta (con `full_ids` salen todos).
const MAX_NAMES: usize = 100;

const DESIGN_EXTS: &[&str] = &["svg", "dxf", "pdf", "ai", "lbrn", "lbrn2"];

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportDesignInput {
    pub doc_id: String,
    /// Vector file inside an allowed folder (`.svg`, `.dxf`, `.pdf`, `.ai`, `.lbrn`, `.lbrn2`).
    pub path: String,
    /// Bottom-left corner `[x, y]` in mm of the box of everything imported. Default `[0, 0]`.
    pub at: Option<[f64; 2]>,
    /// Scale everything proportionally so its box is this wide (mm). Give this or height_mm, or
    /// neither to keep the real size of the file. The box is that of everything imported (a sea or
    /// background element included): to size by the real content use fit_to (SVG) or leave the
    /// background out with skip.
    pub width_mm: Option<f64>,
    /// Scale everything proportionally so its box is this tall (mm).
    pub height_mm: Option<f64>,
    /// Put everything in this layer (name, `#rrggbb` or index; created if missing). Default: one
    /// layer per color of the file, as when importing in the app.
    pub layer: Option<LayerRef>,
    /// Base for the ids of the created objects: `<prefix>_1`, `<prefix>_2`... (several objects are
    /// also grouped as `<prefix>`). Default: `import`.
    pub id_prefix: Option<String>,
    /// SVG only: keep one object per SVG element (path, rect...) instead of one per color, so each
    /// state or part is its own object. `names` in the reply maps object id to the element's
    /// name (inkscape:label, `<title>` or id). Default false.
    pub one_object_per_element: Option<bool>,
    /// SVG only: import just elements with these names (inkscape:label, `<title>`, id, or the
    /// nearest named group's id); `abc*` is a prefix. Implies one_object_per_element.
    pub only: Option<Vec<String>>,
    /// SVG only: leave out elements with these names (same rules as only): labels, sea...
    pub skip: Option<Vec<String>>,
    /// SVG only: size and place by the box of these elements only (same names as only; `abc*` is a
    /// prefix). width_mm/height_mm and `at` refer to that box and everything else imported is
    /// scaled by the same factor, so a sea or frame element does not distort the scale. Implies
    /// one_object_per_element.
    pub fit_to: Option<Vec<String>>,
    /// List every created id and name (default: the first 20 ids, 100 names).
    pub full_ids: Option<bool>,
    /// Revision you based the call on; if the document moved on, the call fails with a conflict.
    pub base_revision: Option<u64>,
    /// Short description for tlaku_undo and the change history.
    pub label: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ImportDesignOutput {
    pub doc_id: String,
    /// Revision after the call.
    pub revision: u64,
    /// Ids of the objects created (first 20 when there are more; use group, or full_ids).
    pub created: Vec<String>,
    /// How many created ids are not listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_more: Option<usize>,
    /// First .. last id and total, when the list is cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_range: Option<String>,
    /// Group id when several objects were created; use it as an id in apply_ops to move or scale
    /// them together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Names of the layers the objects went to.
    pub layers: Vec<String>,
    /// Box of everything imported, in mm.
    pub bbox_mm: BBox,
    /// Size of that box `[w, h]` in mm.
    pub size_mm: [f64; 2],
    /// SVG with one_object_per_element: object id -> name of the SVG element (label, title or id).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<std::collections::BTreeMap<String, String>>,
    /// SVG only: source fill (`none` or `#rrggbb`) -> object ids; `none` = outline only, paints
    /// nothing. Shown when the file declares fills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_fill: Option<std::collections::BTreeMap<String, String>>,
    /// Loose pieces, holes and open lines of what was imported (a lace-like file shows thousands
    /// of tiny pieces).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<PieceStats>,
    /// Size the file had before scaling `[w, h]` in mm.
    pub file_size_mm: [f64; 2],
    /// Factor applied to the size of the file (1 = real size).
    pub scale: f64,
    pub warnings: Vec<String>,
}

#[tool_router(router = import_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_import_design",
        description = "Put a vector design file (SVG, DXF, PDF, AI, LBRN) into an open document as ONE undoable step; works \
on app-linked documents too. Give the file (path, inside an allowed folder), where its bottom-left corner goes (at, mm) and \
optionally width_mm OR height_mm to scale it proportionally (default: the real size of the file; the box includes a sea or background element: \
leave it out with skip, or size by the real content with fit_to). Without layer, objects go to one \
layer per color of the file; with layer, all of them to that layer. SVG: only/skip import just some named elements. \
The reply counts loose pieces and holes. Returns the ids, group, layers and box in mm. For a bitmap \
use tlaku_import_image (to engrave) or tlaku_trace_image (to get outlines).",
        input_schema = schema_of::<ImportDesignInput>(),
        output_schema = schema_of::<ImportDesignOutput>(),
        annotations(
            title = "Import a vector design",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn import_design(
        &self,
        Parameters(input): Parameters<ImportDesignInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.import_design_impl(&input).await)
    }
}

/// Dice qué herramienta usar si el archivo no es un diseño vectorial.
fn check_extension(path: &str) -> ToolResult<()> {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if IMPORT_EXTS.contains(&ext.as_str()) {
        fail!(
            "'{path}' is a bitmap, not a vector design. Use tlaku_import_image to engrave it as a raster, or tlaku_trace_image to turn it into vector outlines."
        );
    }
    if ext == "tlaku" {
        fail!("'{path}' is a Tlaku project: open it with tlaku_open_document.");
    }
    Ok(())
}

/// Cuántos bytes del inicio de un SVG se miran para hallar su etiqueta raíz.
const SVG_HEAD_BYTES: usize = 64 * 1024;

/// Valor de un atributo de la etiqueta `<svg ...>` (sin espacios de nombres ni comentarios: basta
/// para decidir si hay unidades físicas).
fn root_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before_ok = tag[..at].ends_with(|c: char| c.is_ascii_whitespace());
        let rest = tag[from..].trim_start();
        if before_ok && let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let inner = &rest[1..];
            return inner.find(quote).map(|e| &inner[..e]);
        }
    }
    None
}

/// Nota para un SVG cuyo `width`/`height` no trae unidades físicas (px, sin unidad, porcentaje o
/// sin tamaño): su tamaño real sale de suponer 96 px por pulgada. `None` con mm, cm, in, pt o pc,
/// o si el archivo no es un SVG.
fn svg_units_note(file: &std::path::Path) -> Option<String> {
    use std::io::Read;
    use std::str::FromStr;
    if !file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return None;
    }
    let mut head = Vec::new();
    std::fs::File::open(file)
        .ok()?
        .take(SVG_HEAD_BYTES as u64)
        .read_to_end(&mut head)
        .ok()?;
    let text = String::from_utf8_lossy(&head);
    let start = text.find("<svg")?;
    let tag = &text[start..];
    let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
    let physical = ["width", "height"].iter().any(|name| {
        root_attr(tag, name)
            .and_then(|v| svgtypes::Length::from_str(v.trim()).ok())
            .is_some_and(|l| {
                use svgtypes::LengthUnit::{Cm, In, Mm, Pc, Pt};
                matches!(l.unit, Mm | Cm | In | Pt | Pc)
            })
    });
    (!physical).then(|| {
        "Note: this SVG has no physical units (width/height are px or missing), so its real size \
         was taken at 96 px per inch. width_mm/height_mm set the size explicitly."
            .to_string()
    })
}

impl TlakuServer {
    async fn import_design_impl(&self, input: &ImportDesignInput) -> ToolResult<CallToolResult> {
        let at = check_at(input.at)?;
        if let Some(p) = &input.id_prefix {
            check_id(p)?;
        }
        let wanted = match (input.width_mm, input.height_mm) {
            (None, None) => None,
            (Some(w), None) => Some((positive("width_mm", Some(w), "")?, true)),
            (None, Some(h)) => Some((positive("height_mm", Some(h), "")?, false)),
            (Some(_), Some(_)) => fail!(
                "Give width_mm or height_mm, not both (the other follows the proportions), or neither to keep the real size of the file."
            ),
        };
        check_extension(&input.path)?;
        let file = self.shared.allowed.resolve_read(&input.path, DESIGN_EXTS)?;
        self.edit_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            let filtered = input.only.as_ref().is_some_and(|v| !v.is_empty())
                || input.skip.as_ref().is_some_and(|v| !v.is_empty());
            let fit_to = input.fit_to.as_deref().filter(|v| !v.is_empty());
            let per_element =
                input.one_object_per_element.unwrap_or(false) || filtered || fit_to.is_some();
            let (imported, mut names) = crate::project::import_untrusted_named(&file, per_element)?;
            let mut warnings = imported.warnings;
            let mut objects = imported.objects;
            names.resize(objects.len(), ElInfo::default());
            let removed = filter_by_names(
                &mut objects,
                &mut names,
                input.only.as_deref(),
                input.skip.as_deref(),
            )?;
            if removed > 0 {
                warnings.push(format!("only/skip left out {removed} element(s)."));
            }
            if objects.is_empty() {
                fail!("The file has nothing to import.");
            }
            let Some(all_box) = objects
                .iter()
                .filter_map(|o| o.bounds())
                .reduce(tlaku_doc::union)
            else {
                fail!("The file has no shapes that draw anything.");
            };
            let src_box = match fit_to {
                Some(f) => crate::ops::fit_box(&objects, &names, f)?,
                None => all_box,
            };
            let (src_w, src_h) = (src_box.max.x - src_box.min.x, src_box.max.y - src_box.min.y);
            let k = match wanted {
                None => 1.0,
                Some((w, true)) if src_w > 1e-9 => w / src_w,
                Some((h, false)) if src_h > 1e-9 => h / src_h,
                Some((_, true)) => fail!(
                    "The design has no width (it is a vertical line), so it cannot be sized with width_mm. Use height_mm."
                ),
                Some((_, false)) => fail!(
                    "The design has no height (it is a horizontal line), so it cannot be sized with height_mm. Use width_mm."
                ),
            };
            let place = affine::compose(
                &affine::translate(at[0], at[1]),
                &affine::compose(
                    &affine::scale(k, k),
                    &affine::translate(-src_box.min.x, -src_box.min.y),
                ),
            );

            let mut batch = Batch::new(d.doc.clone(), &self.shared.allowed);
            // Capas: una sola si se pidió; si no, las del archivo (las que falten en el documento).
            let forced = match &input.layer {
                Some(l) => {
                    let all_images = objects.iter().all(|o| matches!(o.kind, ObjectKind::Image(_)));
                    Some(resolve_layer_as(
                        &mut batch.doc,
                        l,
                        all_images.then_some(LayerMode::Image),
                    )?)
                }
                None => {
                    for l in imported.new_layers {
                        if batch.doc.layer(l.color).is_none() {
                            batch.doc.layers.push(l);
                        }
                    }
                    None
                }
            };
            let taken = |doc: &tlaku_doc::Document, name: &str| {
                doc.objects
                    .iter()
                    .any(|o| o.id == name || o.group.as_deref() == Some(name))
            };
            let many = objects.len() > 1;
            let base = match &input.id_prefix {
                Some(p) => {
                    if many && taken(&batch.doc, p) {
                        fail!(
                            "id_prefix '{p}' is already the id of an object or group, and the import is grouped under it. Pick another prefix."
                        );
                    }
                    p.clone()
                }
                None => {
                    let mut n = 0;
                    loop {
                        let cand = if n == 0 { "import".to_string() } else { format!("import{n}") };
                        if !taken(&batch.doc, &cand) && !taken(&batch.doc, &format!("{cand}_1")) {
                            break cand;
                        }
                        n += 1;
                    }
                }
            };

            // Los grupos que ya traía el archivo se conservan con un nombre propio.
            let mut file_groups: Vec<String> = Vec::new();
            let mut created = Vec::new();
            let mut raster_in_vector_layer = false;
            let mut vector_in_image_layer = false;
            let mut layer_colors = Vec::new();
            let mut named_ids = std::collections::BTreeMap::new();
            let mut fills: Vec<crate::svg_names::IdFill> = Vec::new();
            for (oi, o) in objects.iter_mut().enumerate() {
                if let Some(g) = o.group.take() {
                    let i = file_groups.iter().position(|x| *x == g).unwrap_or_else(|| {
                        file_groups.push(g);
                        file_groups.len() - 1
                    });
                    let mut name = format!("{base}_g{}", i + 1);
                    while taken(&batch.doc, &name) {
                        name.push('x');
                    }
                    o.group = Some(name);
                } else if many {
                    o.group = Some(base.clone());
                }
                o.transform = affine::compose(&place, &o.transform);
                if let Some(c) = forced {
                    o.layer = c;
                } else if batch.doc.layer(o.layer).is_none() {
                    // Capa que el archivo no declaró: se crea con los ajustes por defecto.
                    resolve_layer_as(
                        &mut batch.doc,
                        &LayerRef::Name(format!(
                            "#{:02x}{:02x}{:02x}",
                            o.layer.0, o.layer.1, o.layer.2
                        )),
                        matches!(o.kind, ObjectKind::Image(_)).then_some(LayerMode::Image),
                    )?;
                }
                let mode = batch.doc.layer(o.layer).map(|l| l.mode);
                match (&o.kind, mode) {
                    (ObjectKind::Image(_), Some(m)) if m != LayerMode::Image => {
                        raster_in_vector_layer = true;
                    }
                    (ObjectKind::Vector(_) | ObjectKind::Text(_), Some(LayerMode::Image)) => {
                        vector_in_image_layer = true;
                    }
                    _ => {}
                }
                if !layer_colors.contains(&o.layer) {
                    layer_colors.push(o.layer);
                }
                let id = batch.fresh_id(&base);
                o.id = id.clone();
                let info = std::mem::take(&mut names[oi]);
                if per_element && let Some(n) = info.name {
                    named_ids.insert(id.clone(), n);
                }
                fills.push((id.clone(), info.fill));
                created.push(id);
            }
            if raster_in_vector_layer {
                warnings.push(
                    "The file has an embedded bitmap that went to a layer that is not in image mode, so it will not be engraved there."
                        .to_string(),
                );
            }
            if vector_in_image_layer {
                warnings.push(
                    "Some vector shapes went to an image-mode layer, which only engraves rasters: use a line or fill layer (tlaku_set_layer)."
                        .to_string(),
                );
            }
            let group = many.then(|| base.clone());
            let material = piece_stats(&objects);
            for o in objects {
                batch.push(o);
            }
            crate::svg_names::record_fills(&mut batch.doc, &fills);
            let new_doc = batch.doc;
            let bbox = created
                .iter()
                .filter_map(|id| new_doc.object(id).and_then(|o| o.bounds()))
                .reduce(tlaku_doc::union)
                .map(|b| bbox_of(&b))
                .unwrap_or([0.0; 4]);
            let layers: Vec<String> = layer_colors
                .iter()
                .map(|c| layer_name(&new_doc, *c))
                .collect();
            let name = file
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let label = input
                .label
                .clone()
                .unwrap_or_else(|| format!("Agent: import {name}"));
            let revision = d.commit(new_doc, &label);
            if let Some(note) = crate::svg_names::drop_shared_name(&mut named_ids, created.len())
            {
                warnings.push(note);
            }
            if per_element {
                warnings.extend(crate::svg_names::unnamed_note(created.len(), named_ids.len()));
            }
            let full = input.full_ids.unwrap_or(false);
            let created_range = id_range(&created).filter(|_| !full);
            let (created, created_more) = compact_ids(created, full);
            if !full && named_ids.len() > MAX_NAMES {
                let drop: Vec<String> = named_ids.keys().skip(MAX_NAMES).cloned().collect();
                for k in &drop {
                    named_ids.remove(k);
                }
                warnings.push(format!(
                    "names lists only {MAX_NAMES} of {} elements; pass full_ids: true for all of them, or use only/skip.",
                    MAX_NAMES + drop.len()
                ));
            }
            let out = ImportDesignOutput {
                doc_id: d.id.clone(),
                revision,
                created,
                created_more: (created_more > 0).then_some(created_more),
                created_range,
                group,
                layers,
                bbox_mm: bbox,
                size_mm: [r3(bbox[2] - bbox[0]), r3(bbox[3] - bbox[1])],
                names: (!named_ids.is_empty()).then_some(named_ids),
                source_fill: (!fills.iter().all(|f| f.1.is_none())).then(|| {
                    crate::svg_names::group_by_fill(&fills)
                        .into_iter()
                        .map(|(f, ids)| (f, crate::svg_names::compress_ids(&ids, 40)))
                        .collect()
                }),
                material,
                file_size_mm: [r3(src_w), r3(src_h)],
                scale: r3(k),
                warnings,
            };
            let mut text = format!(
                "Imported {name}: {} object(s) in layer(s) {}, box [{}, {}, {}, {}] mm = {} x {} mm (the file is {} x {} mm, scale {}), rev {}. Ids: {}{}.",
                out.created.len() + out.created_more.unwrap_or(0),
                out.layers.join(", "),
                out.bbox_mm[0],
                out.bbox_mm[1],
                out.bbox_mm[2],
                out.bbox_mm[3],
                out.size_mm[0],
                out.size_mm[1],
                out.file_size_mm[0],
                out.file_size_mm[1],
                out.scale,
                out.revision,
                if out.created.len() > 8 {
                    format!(
                        "{} … (+{} more{})",
                        out.created[..8].join(", "),
                        out.created.len() - 8 + out.created_more.unwrap_or(0),
                        out.created_range
                            .as_ref()
                            .map_or(String::new(), |r| format!(", {r}"))
                    )
                } else {
                    out.created.join(", ")
                },
                out.group
                    .as_ref()
                    .map_or(String::new(), |g| format!(" (group '{g}')")),
            );
            if let Some(n) = &out.names {
                let pairs: Vec<(String, String)> =
                    n.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                if let Some(note) = crate::svg_names::names_note(&pairs) {
                    text.push_str(&format!("\n{note}"));
                }
            }
            if let Some(note) = crate::svg_names::fills_note(&fills) {
                text.push_str(&format!("\n{note}"));
            }
            if let Some(m) = &out.material {
                text.push_str(&format!("\n{}", m.sentence()));
            }
            if let Some(note) = svg_units_note(&file) {
                text.push_str(&format!("\n{note}"));
            }
            for w in &out.warnings {
                text.push_str(&format!("\nWarning: {w}"));
            }
            reply(text, &out)
        })
        .await
    }
}
