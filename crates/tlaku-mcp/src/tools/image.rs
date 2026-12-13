//! Imágenes: `tlaku_trace_image` (calcar a vectores) y `tlaku_import_image` (raster para grabar).
//!
//! La imagen sale siempre de un archivo de una carpeta permitida (`paths.rs`) o de un objeto
//! imagen que el documento ya tiene (cuya ruta también debe estar en una carpeta permitida: un
//! `.tlaku` ajeno puede apuntar a cualquier archivo).

use super::inspect::decode_checked;
use super::{file_uri, finish, next_counter, prune, reply};
use crate::compare::{TraceMemo, TraceRegion};
use crate::describe::{BBox, bbox_of, count_nodes, layer_name, r3};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, default_layer, resolve_layer, resolve_layer_as};
use crate::ops::stencil::{StencilParams, make_stencil};
use crate::ops::{Batch, FLATTEN_MM, check_id, new_object, positive};
use crate::project::write_atomic;
use crate::render::trace_overlay;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use crate::state::OpenDoc;
use crate::tones::{self, Band, Stack};
use base64::Engine as _;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Resource};
use rmcp::{Peer, RoleServer, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tlaku_doc::{BezPath, LayerMode, LayerSettings, ObjectKind, VectorObject, affine};
use tlaku_trace::{TraceMode, TraceSettings};

/// Formatos que lee el calcador.
const TRACE_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp"];
/// Formatos que acepta el importador de imágenes raster.
pub(super) const IMPORT_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "tga",
];
/// Píxeles máximos de una imagen que se recorta con `crop_px` (la misma cota que `decode_checked`).
const MAX_CROP_PIXELS: u64 = 100_000_000;
/// Formas (objetos) que un calco puede crear de una vez.
const MAX_TRACE_SHAPES: usize = 2000;
/// Ids que la respuesta lista de una vez; con más objetos se usa el grupo.
const MAX_LISTED_IDS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TraceModeArg {
    /// Smooth cubic curves (default; fewer nodes, best for organic shapes).
    Spline,
    /// Straight segments only.
    Polygon,
    /// Axis of each stroke as an open line, not its outline (line art, one-stroke letters).
    Centerline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StackArg {
    /// Each band holds only its own interval (default).
    Bands,
    /// Each band also holds all the darker ones.
    Cumulative,
}

/// Stencil mode of a trace with levels.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StencilArg {
    /// Sheet around the common box of all the bands, in mm (above 0, at most 1000). Default 5.
    pub margin_mm: Option<f64>,
    /// Width in mm of the bridges that tie each loose island (the centre of an "O") to the sheet
    /// (0 = no bridges, at most 100). Default 1.2.
    pub bridge_width_mm: Option<f64>,
    /// Strips of material and cut-outs thinner/smaller than this many mm are cleaned away
    /// (0 = keep them, at most 50). Default 0.8. Rounds sharp corners by half of it.
    pub min_strip_mm: Option<f64>,
}

/// Where the whole image sits on the sheet, so that every trace of it lines up.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageFrameArg {
    /// Bottom-left corner of the whole image, in mm.
    pub x: f64,
    pub y: f64,
    /// Width in mm of the whole image (the height follows its proportions).
    pub width: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TraceInput {
    pub doc_id: String,
    /// Image file inside an allowed folder (`.png`, `.jpg`, `.jpeg`, `.bmp`). Give this or
    /// object_id.
    pub path: Option<String>,
    /// Id of an image object already in the document (its file must be inside an allowed
    /// folder). Give this or path.
    pub object_id: Option<String>,
    /// Width in mm of the traced shape: the box of all the shapes together, not the image with its
    /// margins; the height follows the proportions. Give this or height_mm (or image_frame_mm). If
    /// the user gave no size, ask instead of guessing.
    pub width_mm: Option<f64>,
    /// Height in mm of the traced shape (box of all the shapes together); the width follows the
    /// proportions.
    pub height_mm: Option<f64>,
    /// Bottom-left corner `[x, y]` in mm of the box of the traced shape. Default `[0, 0]`.
    pub at: Option<[f64; 2]>,
    /// Layer for the result (name, `#rrggbb` or index; created if missing). Default: the first
    /// layer.
    pub layer: Option<LayerRef>,
    /// Base id of the created objects (one shape keeps it; several become `<id>_1`, `<id>_2`...
    /// in the group `<id>`). Default: `trace`.
    pub id: Option<String>,
    /// Brightness threshold 0 to 1: darker pixels are ink. Default 0.5. Not with levels.
    pub threshold: Option<f64>,
    /// Trace the light areas instead of the dark ones. Default false. Not with levels.
    pub invert: Option<bool>,
    /// Trace by tones instead of one threshold: increasing brightness thresholds, e.g. `[0.33, 0.66]`
    /// (1 to 7). Gives one band per interval, darkest first, all with the same size and position
    /// (width_mm/height_mm size the box of all of them together). Each band goes to its own layer.
    pub levels: Option<Vec<f64>>,
    /// With levels: one layer per band, darkest first (name, `#rrggbb` or index; created if
    /// missing). Default: new layers `Tone 1`, `Tone 2`...
    pub layers: Option<Vec<LayerRef>>,
    /// With levels: `bands` (default; each band only holds its interval, so they fit without
    /// overlapping: multi-tone stencil, layered wood) or `cumulative` (each band also holds all the
    /// darker ones: stacked layers).
    pub stack: Option<StackArg>,
    /// With levels: leave out the lightest band, usually the background. Default true.
    pub skip_lightest: Option<bool>,
    /// With levels: instead of the regions to cut, give each band as a stencil: the sheet (common
    /// box + margin) minus the band, with bridges and thin strips cleaned. One object per band,
    /// ready to cut its layer. Omit for plain regions.
    pub stencil: Option<StencilArg>,
    /// Blur radius in pixels applied first to smooth noisy edges (0 to 50). Default 0.
    pub blur_px: Option<f64>,
    /// Drop specks smaller than this side in pixels. Default 4.
    pub speckle_px: Option<u32>,
    /// Angle in degrees (0 to 180) from which a turn counts as a sharp corner (spline). Default 60.
    pub corner_threshold_deg: Option<f64>,
    /// 0 to 1: higher gives fewer nodes and longer curves. Default 0.2.
    pub smoothing: Option<f64>,
    /// `spline` (default), `polygon` or `centerline` (the axis of each stroke as an open path: use it for
    /// thin-stroke drawings such as sketches, signatures and hand lettering, where the other modes give a
    /// double outline per stroke).
    pub mode: Option<TraceModeArg>,
    /// Only with centerline: drop side stubs shorter than this many pixels. Default 5; 0 keeps all;
    /// about the stroke width for thick lines.
    pub spur_px: Option<u32>,
    /// Trace only this part of the image: `[x, y, w, h]` in pixels of the original file from the
    /// top-left corner.
    pub region_px: Option<[u32; 4]>,
    /// Trace only what is inside this polygon: points `[[x, y], ...]` (3 or more) in pixels of the
    /// original file from the top-left corner; the rest counts as background. Not with region_px.
    pub region_polygon_px: Option<Vec<[f64; 2]>>,
    /// Trace only what is inside this ellipse (or circle): `[cx, cy, rx, ry]` in pixels of the
    /// original file from the top-left corner. Not with region_px or region_polygon_px.
    pub region_ellipse_px: Option<[f64; 4]>,
    /// Place the WHOLE image at `{x, y, width}` mm (bottom-left corner and width of the full
    /// image, not of the region). Each shape then lands where it is in the image, at one fixed
    /// mm per pixel, so traces of the same image (regions, thresholds, levels, stencil,
    /// centerline) line up without rescaling. Replaces width_mm, height_mm and at.
    pub image_frame_mm: Option<ImageFrameArg>,
    /// Also return a small image with the trace drawn over the original. Default true.
    pub preview: Option<bool>,
    /// Revision you based the call on; if the document moved on, the call fails with a conflict.
    pub base_revision: Option<u64>,
    /// Short description for tlaku_undo and the change history.
    pub label: Option<String>,
}

/// One tone band of a trace with levels.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BandOut {
    /// Band number, 1 is the darkest.
    pub band: usize,
    /// Brightness interval `[from, to]` (0 black, 1 white) of the band.
    pub tone: [f64; 2],
    pub layer: String,
    /// Group id of the band's objects when it has several; use it as `ids: ["<group>"]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Number of objects in the band.
    pub objects: usize,
    /// Ids of the band's objects (the first 20 at most).
    pub created: Vec<String>,
    /// Material area of the band in mm2 (holes subtracted).
    pub area_mm2: f64,
    /// Box of the band in mm; absent when the band came out empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TraceOutput {
    pub doc_id: String,
    /// Revision after the call.
    pub revision: u64,
    /// Ids of the objects created (one per traced shape). Only the first 20 when there are more
    /// (see created_more): use group instead.
    pub created: Vec<String>,
    /// Ids not listed in created. Absent when created has them all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_more: Option<usize>,
    /// Group id when several objects were created; use it as an id (`ids: ["<group>"]`) in
    /// apply_ops to move or scale them together. With levels each band has its own group (see
    /// bands) and this is absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Layer of the result; with levels, the layers of the bands joined with commas.
    pub layer: String,
    /// With levels: one entry per band, darkest first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bands: Option<Vec<BandOut>>,
    /// Number of shapes (objects) created.
    pub shapes: usize,
    /// Number of closed contours (outer outlines and holes).
    pub contours: usize,
    /// Number of nodes in total.
    pub nodes: usize,
    /// Box of the result in mm.
    pub bbox_mm: BBox,
    /// Size in mm of the whole traced image area (region_px), margins included. The size of the
    /// shape itself is bbox_mm, which is what width_mm/height_mm set.
    pub size_mm: [f64; 2],
    /// Pixels of the part of the image that was traced `[x, y, w, h]`.
    pub region_px: [u32; 4],
    /// Size in pixels of the whole image file `[w, h]`.
    pub image_px: [u32; 2],
    /// Size in pixels `[w, h]` the image was reduced to before tracing because it was over the
    /// tracer limit. Absent when it was traced as is. region_px and image_px stay in the pixels
    /// of the original file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traced_px: Option<[u32; 2]>,
    /// Millimeters per pixel of the original file (the scale used; fixed by image_frame_mm).
    pub mm_per_px: f64,
    pub warnings: Vec<String>,
    /// Where the preview PNG (trace in red over the original) was saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_png_path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportImageInput {
    pub doc_id: String,
    /// Image file inside an allowed folder (`.png`, `.jpg`, `.jpeg`, `.bmp`, `.webp`, `.tif`,
    /// `.tiff`, `.gif`, `.tga`).
    pub path: String,
    /// Width in mm; the height follows the image proportions. Give this or height_mm.
    pub width_mm: Option<f64>,
    /// Height in mm; the width follows the image proportions.
    pub height_mm: Option<f64>,
    /// Bottom-left corner `[x, y]` in mm. Default `[0, 0]`.
    pub at: Option<[f64; 2]>,
    /// Keep only this rectangle of the file, `[x, y, w, h]` in pixels of the original (origin at the
    /// top-left). The size in mm then applies to the cropped area. A cropped copy is written next to
    /// the file (`<name>.tlaku-crop-x-y-w-h.png`). With width_mm AND height_mm, crop to that proportion.
    pub crop_px: Option<[u32; 4]>,
    /// Layer for the image (name, `#rrggbb` or index). Default: the first image-mode layer
    /// (created if the document has none).
    pub layer: Option<LayerRef>,
    /// Id of the new object. Default `image_1`, `image_2`...
    pub id: Option<String>,
    pub base_revision: Option<u64>,
    /// Short description for tlaku_undo and the change history.
    pub label: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ImportImageOutput {
    pub doc_id: String,
    pub revision: u64,
    pub id: String,
    pub layer: String,
    /// Mode of that layer (`image` engraves the raster; `line` or `fill` ignore it).
    pub layer_mode: String,
    pub size_mm: [f64; 2],
    pub bbox_mm: BBox,
    /// Size of the file in pixels `[w, h]` (of the cropped area if `crop_px` was given).
    pub image_px: [u32; 2],
    /// Cropped copy written when `crop_px` was given; the object points to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cropped_file: Option<String>,
    pub warnings: Vec<String>,
}

/// Una de dos medidas, en mm, para escalar un recuadro de `w_px` x `h_px`. Con `allow_both` se
/// aceptan las dos si respetan la proporción (1 %); si no, el error propone `crop_px`.
fn target_size(
    width_mm: Option<f64>,
    height_mm: Option<f64>,
    w_px: u32,
    h_px: u32,
    allow_both: bool,
) -> ToolResult<[f64; 2]> {
    let ratio = f64::from(h_px) / f64::from(w_px);
    match (width_mm, height_mm) {
        (Some(w), None) => {
            let w = positive("width_mm", Some(w), "")?;
            Ok([w, w * ratio])
        }
        (None, Some(h)) => {
            let h = positive("height_mm", Some(h), "")?;
            Ok([h / ratio, h])
        }
        (Some(w), Some(h)) if allow_both => {
            let w = positive("width_mm", Some(w), "")?;
            let h = positive("height_mm", Some(h), "")?;
            if ((h / w) / ratio - 1.0).abs() <= 0.01 {
                return Ok([w, h]);
            }
            // Recorte centrado con la proporción pedida, como punto de partida.
            let want = h / w;
            let (cw, ch) = if want > ratio {
                (
                    (f64::from(h_px) / want).round().clamp(1.0, f64::from(w_px)) as u32,
                    h_px,
                )
            } else {
                (
                    w_px,
                    (f64::from(w_px) * want).round().clamp(1.0, f64::from(h_px)) as u32,
                )
            };
            fail!(
                "width_mm x height_mm ({w} x {h}, ratio {:.3}) does not match the image ({w_px} x {h_px} px, \
                 ratio {:.3}); the image is not stretched. Give only one of them, or pass crop_px to keep an area \
                 with that proportion, for example [{}, {}, {cw}, {ch}] (centered).",
                want,
                ratio,
                (w_px - cw) / 2,
                (h_px - ch) / 2
            );
        }
        _ => fail!(
            "Give exactly one of width_mm or height_mm (the other follows the image proportions). \
             Ask the user for the real size if you do not know it."
        ),
    }
}

/// Lo que `levels` pide: las bandas y, si se dieron, las capas de cada una.
struct ToneSpec {
    bands: Vec<Band>,
    layers: Option<Vec<LayerRef>>,
    stencil: Option<StencilParams>,
}

/// Valida `stencil` y completa sus valores por omisión.
fn stencil_params(s: &StencilArg) -> ToolResult<StencilParams> {
    let margin_mm = s.margin_mm.unwrap_or(5.0);
    let bridge_width_mm = s.bridge_width_mm.unwrap_or(1.2);
    let min_strip_mm = s.min_strip_mm.unwrap_or(0.8);
    let ok = |v: f64, lo: f64, hi: f64| v.is_finite() && v >= lo && v <= hi;
    if !ok(margin_mm, 0.01, 1000.0) {
        fail!("stencil.margin_mm must be above 0 and at most 1000 mm (got {margin_mm}).");
    }
    if !ok(bridge_width_mm, 0.0, 100.0) {
        fail!(
            "stencil.bridge_width_mm must be between 0 (no bridges) and 100 mm (got {bridge_width_mm})."
        );
    }
    if !ok(min_strip_mm, 0.0, 50.0) {
        fail!(
            "stencil.min_strip_mm must be between 0 (no cleaning) and 50 mm (got {min_strip_mm})."
        );
    }
    Ok(StencilParams {
        margin_mm,
        bridge_width_mm,
        min_strip_mm,
    })
}

/// Revisa las combinaciones de ajustes del calco antes de abrir nada. Devuelve el plan de bandas
/// si se pidió `levels`.
fn check_trace_options(input: &TraceInput) -> ToolResult<Option<ToneSpec>> {
    if [
        input.region_px.is_some(),
        input.region_polygon_px.is_some(),
        input.region_ellipse_px.is_some(),
    ]
    .iter()
    .filter(|g| **g)
    .count()
        > 1
    {
        fail!(
            "Give only one region: region_px (rectangle), region_polygon_px (polygon) or region_ellipse_px (ellipse), not both."
        );
    }
    if let Some(e) = input.region_ellipse_px {
        tones::check_ellipse("region_ellipse_px", e).map_err(ToolError::new)?;
    }
    if let Some(f) = &input.image_frame_mm {
        if !f.x.is_finite()
            || !f.y.is_finite()
            || !f.width.is_finite()
            || f.width <= 0.0
            || f.width > 100_000.0
        {
            fail!(
                "image_frame_mm must be {{x, y, width}} in mm: finite, with width above 0 (at most 100000)."
            );
        }
        for (name, given) in [
            ("width_mm", input.width_mm.is_some()),
            ("height_mm", input.height_mm.is_some()),
            ("at", input.at.is_some()),
        ] {
            if given {
                fail!(
                    "image_frame_mm already fixes the size and position (the whole image at x, y, width): drop {name}."
                );
            }
        }
    }
    if let Some(poly) = &input.region_polygon_px {
        if poly.len() < 3 {
            fail!(
                "region_polygon_px needs 3 or more points [[x, y], ...] in pixels of the original image; it has {}.",
                poly.len()
            );
        }
        if poly.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
            fail!("region_polygon_px points must be finite numbers.");
        }
    }
    if input.spur_px.is_some() && input.mode != Some(TraceModeArg::Centerline) {
        fail!("spur_px only applies with mode: \"centerline\". Add that mode, or drop spur_px.");
    }
    if input.mode == Some(TraceModeArg::Centerline) && input.levels.is_some() {
        fail!(
            "mode centerline does not combine with levels (it traces the lines of one threshold). \
             Trace each tone in its own call with threshold and region_polygon_px, or drop levels."
        );
    }
    let Some(levels) = &input.levels else {
        for (name, given) in [
            ("layers", input.layers.is_some()),
            ("stack", input.stack.is_some()),
            ("skip_lightest", input.skip_lightest.is_some()),
            ("stencil", input.stencil.is_some()),
        ] {
            if given {
                fail!(
                    "{name} only applies with levels (tracing by tones). Add levels, or drop {name}."
                );
            }
        }
        return Ok(None);
    };
    if input.threshold.is_some() || input.invert.is_some() {
        fail!(
            "levels replaces threshold and invert: the bands go from dark to light. Drop threshold/invert \
             (to trace the light areas, use the lighter bands and skip_lightest: false)."
        );
    }
    if input.layer.is_some() {
        fail!(
            "With levels each band has its own layer: use layers (one per band, darkest first), not layer."
        );
    }
    tones::check_levels(levels).map_err(ToolError::new)?;
    let stack = match input.stack.unwrap_or(StackArg::Bands) {
        StackArg::Bands => Stack::Bands,
        StackArg::Cumulative => Stack::Cumulative,
    };
    let bands = tones::plan_bands(levels, stack, input.skip_lightest.unwrap_or(true));
    if let Some(layers) = &input.layers
        && layers.len() != bands.len()
    {
        fail!(
            "layers has {} entries but levels gives {} band(s){}. Give one layer per band, darkest first.",
            layers.len(),
            bands.len(),
            if input.skip_lightest.unwrap_or(true) {
                " (the lightest one is left out; skip_lightest: false adds it)"
            } else {
                ""
            }
        );
    }
    let stencil = input.stencil.as_ref().map(stencil_params).transpose()?;
    Ok(Some(ToneSpec {
        bands,
        layers: input.layers.clone(),
        stencil,
    }))
}

/// Caja en píxeles `[x, y, w, h]` de un polígono, recortada a la imagen.
fn polygon_box(poly: &[[f64; 2]], iw: u32, ih: u32) -> ToolResult<[u32; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in poly {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let (x0, y0) = (x0.floor().max(0.0), y0.floor().max(0.0));
    let (x1, y1) = (x1.ceil().min(f64::from(iw)), y1.ceil().min(f64::from(ih)));
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        fail!(
            "region_polygon_px lies outside the image ({iw} x {ih} px) or has no area. \
             Its points are pixels of the original file from the top-left corner."
        );
    }
    Ok([x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

/// Nombre libre `Tone N` para la capa de una banda (sin repetir una capa que ya exista).
fn free_layer_name(doc: &tlaku_doc::Document, n: usize) -> String {
    let exists = |name: &str| {
        doc.layers
            .iter()
            .any(|l| l.name.trim().eq_ignore_ascii_case(name))
    };
    let mut name = format!("Tone {n}");
    let mut extra = 2;
    while exists(&name) {
        name = format!("Tone {n} ({extra})");
        extra += 1;
    }
    name
}

pub(super) fn check_at(at: Option<[f64; 2]>) -> ToolResult<[f64; 2]> {
    let at = at.unwrap_or([0.0, 0.0]);
    if !at[0].is_finite() || !at[1].is_finite() {
        fail!("at must be two finite numbers [x, y] in mm.");
    }
    Ok(at)
}

impl TlakuServer {
    /// Bytes del archivo de imagen que pide el agente: una ruta permitida, o el archivo de un
    /// objeto imagen del documento (que también tiene que estar en una carpeta permitida).
    fn trace_source(
        &self,
        d: &OpenDoc,
        path: Option<&str>,
        object_id: Option<&str>,
    ) -> ToolResult<(Vec<u8>, String)> {
        self.image_source(Some(d), path, object_id, TRACE_EXTS)
    }

    /// Como `trace_source`, con los formatos que se pidan y sin documento si solo se da una ruta
    /// (`tlaku_inspect_image` no necesita abrir ninguno).
    pub(super) fn image_source(
        &self,
        d: Option<&OpenDoc>,
        path: Option<&str>,
        object_id: Option<&str>,
        exts: &[&str],
    ) -> ToolResult<(Vec<u8>, String)> {
        let raw = match (path, object_id) {
            (Some(p), None) => p.to_string(),
            (None, Some(id)) => {
                let Some(d) = d else {
                    fail!("object_id needs doc_id: the id belongs to an open document.");
                };
                match d.doc.object(id) {
                    Some(o) => match &o.kind {
                        ObjectKind::Image(img) => img.source_path.clone(),
                        _ => fail!(
                            "Object '{id}' is not an image. Give an image object id, or a path to an image file."
                        ),
                    },
                    None => {
                        fail!("No object with id '{id}'. Use tlaku_list_objects to see the ids.")
                    }
                }
            }
            _ => fail!("Give exactly one of path (an image file) or object_id (an image object)."),
        };
        let file = self.shared.allowed.resolve_read(&raw, exts).map_err(|e| {
            if object_id.is_some() {
                ToolError::new(format!(
                    "The image file of object '{}' cannot be read: {} \
                     Copy the image into an allowed folder and pass it with path.",
                    object_id.unwrap_or_default(),
                    e.message()
                ))
            } else {
                e
            }
        })?;
        let bytes =
            std::fs::read(&file).map_err(|e| ToolError::new(format!("{}: {e}", file.display())))?;
        let name = file
            .file_name()
            .map_or_else(|| raw.clone(), |n| n.to_string_lossy().into_owned());
        Ok((bytes, name))
    }
}

#[tool_router(router = image_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_trace_image",
        description = "Trace a bitmap into vector shapes for cutting or engraving and add them to the document as ONE \
undoable step. Source: an image file in an allowed folder (path: png, jpg, jpeg, bmp) or an image object already in the \
document (object_id). Give the real size of the SHAPE with width_mm OR height_mm (the other follows the exact pixel proportions of the traced area, so a 1920 x 1446 px photo at width_mm 200 is 150.625 mm tall, not 150: use region_px with the proportion you need; margins \
of the image do not count, and if the shape does not fill the image the reply gives the size of the whole area and says to use image_frame_mm to fix it) and where to place its bottom-left corner (at). Images over 8192 px per side or 16 megapixels are \
reduced first (the reply says so). If you already have a vector file (SVG, DXF), use tlaku_import_design instead. Settings: threshold, invert, blur_px, speckle_px, corner_threshold_deg, smoothing, mode (spline, polygon, or centerline: the axis of each stroke as ONE open line, for thin-stroke drawings such as sketches, signatures, hand lettering, line art and hatching, where the default modes outline both sides of every stroke and give a double line; tlaku_inspect_image recommends it in suggested_trace.mode; spur_px prunes stubs), and \
region_px (rectangle), region_polygon_px (polygon) or region_ellipse_px (ellipse, in image pixels) to trace only part of the image. To line up several traces of one image (regions, thresholds, levels) give the same image_frame_mm {x, y, width} instead of width_mm/at: every shape lands where it is in the image, at one mm per pixel. For several tones \
use levels (e.g. [0.33, 0.66]) instead of threshold: one band per tone, darkest first, each in its own layer (layers, \
stack bands|cumulative, skip_lightest, stencil for ready-to-cut stencil sheets), all with the same size and position. Run tlaku_inspect_image first for the threshold and invert to use. Best for organic shapes and logos; rebuild geometric parts (circles, \
rectangles, text) with add_shape / add_text instead, which come out cleaner. Returns the ids, number of shapes, contours \
and nodes, the box in mm, and a small preview with the trace in red over the original. Check the result with \
tlaku_check_design and compare it with the source via tlaku_compare_with_reference.",
        input_schema = schema_of::<TraceInput>(),
        output_schema = schema_of::<TraceOutput>(),
        annotations(
            title = "Trace an image into vector shapes",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn trace_image(
        &self,
        Parameters(mut input): Parameters<TraceInput>,
        peer: Peer<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        if input.image_frame_mm.is_none() {
            self.ask_missing_width(
                &peer,
                &input.doc_id,
                &mut input.width_mm,
                input.height_mm,
                "traced shape",
            )
            .await;
        }
        finish(self.trace_image_impl(&input).await)
    }

    #[tool(
        name = "tlaku_import_image",
        description = "Put a bitmap in the document as a raster image object, to engrave it (photos, shaded art). Give \
the file (path, inside an allowed folder; png, jpg, jpeg, bmp, webp, tif, tiff, gif, tga), the real size with width_mm OR \
height_mm (the other follows the proportions) and the position (at, bottom-left corner in mm). crop_px keeps only a \
rectangle of the picture (the size then measures that area). It goes to an image-mode layer by default. Undoable with tlaku_undo. To turn a drawing into cuttable outlines use tlaku_trace_image instead.",
        input_schema = schema_of::<ImportImageInput>(),
        output_schema = schema_of::<ImportImageOutput>(),
        annotations(
            title = "Import a raster image",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn import_image(
        &self,
        Parameters(mut input): Parameters<ImportImageInput>,
        peer: Peer<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask_missing_width(
            &peer,
            &input.doc_id,
            &mut input.width_mm,
            input.height_mm,
            "image",
        )
        .await;
        finish(self.import_image_impl(&input).await)
    }
}

/// Respuesta del formulario que pide la medida real (el cliente la muestra como un solo número).
#[derive(Debug, Deserialize, JsonSchema)]
struct WidthAnswer {
    /// Width in mm
    width_mm: f64,
}
rmcp::elicit_safe!(WidthAnswer);

impl TlakuServer {
    /// Si no se dio ninguna medida (`width_mm` ni `height_mm`) y el cliente **declaró** la capacidad
    /// de elicitation, le pregunta al usuario el ancho en mm con un formulario de un número.
    ///
    /// Es solo una ayuda: si el cliente no la soporta, el usuario cancela o rechaza, no contesta
    /// dentro de `elicit_timeout` (120 s), o contesta algo que no es un número positivo, no cambia
    /// nada y la herramienta se comporta como siempre (el error claro de `target_size`). Nunca
    /// espera sin límite. Tampoco pregunta si el documento no existe: esa llamada va a fallar igual.
    async fn ask_missing_width(
        &self,
        peer: &Peer<RoleServer>,
        doc_id: &str,
        width_mm: &mut Option<f64>,
        height_mm: Option<f64>,
        what: &str,
    ) {
        if width_mm.is_some() || height_mm.is_some() {
            return;
        }
        if self.with_doc(doc_id, |_| Ok(())).is_err() {
            return;
        }
        let message =
            format!("How wide should the {what} be, in mm? The height follows the proportions.");
        if let Ok(Some(WidthAnswer { width_mm: w })) = peer
            .elicit_with_timeout::<WidthAnswer>(message, Some(self.elicit_timeout))
            .await
            && w.is_finite()
            && w > 0.0
        {
            *width_mm = Some(w);
        }
    }

    async fn trace_image_impl(&self, input: &TraceInput) -> ToolResult<CallToolResult> {
        let at = check_at(input.at)?;
        if let Some(id) = &input.id {
            check_id(id)?;
        }
        let tones = check_trace_options(input)?;
        // La elipse se traza como un polígono de muchos lados.
        let polygon: Option<Vec<[f64; 2]>> = input
            .region_polygon_px
            .clone()
            .or_else(|| input.region_ellipse_px.map(tones::ellipse_polygon));
        let ceiling = self.shared.max_render_px;
        let preview_px = ceiling.min(1024);
        self.edit_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            let (bytes, source_name) =
                self.trace_source(d, input.path.as_deref(), input.object_id.as_deref())?;

            // Tamaño declarado primero y, si pasa del límite del calcador, se reduce (ver
            // `decode_checked`); `region_px` siempre va en píxeles del archivo original.
            let decoded = decode_checked(&bytes, &source_name)?;
            let [iw, ih] = decoded.original_px;
            let reduction_warning = decoded.warning();
            let traced_px = decoded.reduced().then(|| decoded.used_px());
            let (uw, uh) = (decoded.image.width(), decoded.image.height());
            let full = decoded.image;

            // Región: el rectángulo pedido o la caja del polígono (que además enmascara).
            let region = match (input.region_px, &polygon) {
                (Some([x, y, w, h]), _) => {
                    if w == 0 || h == 0 || u64::from(x) + u64::from(w) > u64::from(iw) || u64::from(y) + u64::from(h) > u64::from(ih) {
                        fail!(
                            "region_px [{x}, {y}, {w}, {h}] must lie inside the image ({iw} x {ih} px) with width and height above 0. \
                             The origin is the top-left corner."
                        );
                    }
                    [x, y, w, h]
                }
                (None, Some(poly)) => polygon_box(poly, iw, ih)?,
                (None, None) => [0, 0, iw, ih],
            };
            // La región en píxeles de la imagen que de verdad se calca (la misma si no se redujo).
            let (fx, fy) = if traced_px.is_some() {
                (f64::from(uw) / f64::from(iw), f64::from(uh) / f64::from(ih))
            } else {
                (1.0, 1.0)
            };
            let used_region = if traced_px.is_some() {
                let x0 = ((f64::from(region[0]) * fx).floor() as u32).min(uw - 1);
                let y0 = ((f64::from(region[1]) * fy).floor() as u32).min(uh - 1);
                let x1 = ((f64::from(region[0] + region[2]) * fx).ceil() as u32).clamp(x0 + 1, uw);
                let y1 = ((f64::from(region[1] + region[3]) * fy).ceil() as u32).clamp(y0 + 1, uh);
                [x0, y0, x1 - x0, y1 - y0]
            } else {
                region
            };
            let has_region = input.region_px.is_some() || polygon.is_some();
            let cropped = if has_region {
                full.crop_imm(used_region[0], used_region[1], used_region[2], used_region[3])
            } else {
                full
            };
            // Máscara del polígono en los píxeles del recorte (dentro = true).
            let mask = polygon.as_ref().map(|poly| {
                let local: Vec<[f64; 2]> = poly
                    .iter()
                    .map(|p| [p[0] * fx - f64::from(used_region[0]), p[1] * fy - f64::from(used_region[1])])
                    .collect();
                tones::polygon_mask(used_region[2], used_region[3], &local)
            });
            if let Some(m) = &mask
                && !m.iter().any(|v| *v)
            {
                fail!(
                    "The region (region_polygon_px or region_ellipse_px) covers no pixel of the image (too small or degenerate). \
                     Give an area in pixels of the original file."
                );
            }
            // Medida provisional de todo el recuadro; luego se escala para que la FORMA mida lo pedido.
            // Con `image_frame_mm` la escala es fija: mm por píxel del archivo original.
            let frame_scale = input.image_frame_mm.map(|f| f.width / f64::from(iw));
            let size = match frame_scale {
                Some(s) => [f64::from(region[2]) * s, f64::from(region[3]) * s],
                None => target_size(input.width_mm, input.height_mm, used_region[2], used_region[3], false)?,
            };

            let mut settings = TraceSettings::default();
            if let Some(v) = input.threshold {
                settings.threshold = v;
            }
            if let Some(v) = input.invert {
                settings.invert = v;
            }
            if let Some(v) = input.blur_px {
                settings.blur_px = v;
            }
            if let Some(v) = input.speckle_px {
                settings.speckle_px = v;
            }
            if let Some(v) = input.corner_threshold_deg {
                settings.corner_threshold_deg = v;
            }
            if let Some(v) = input.smoothing {
                settings.smoothing = v;
            }
            if let Some(m) = input.mode {
                settings.mode = match m {
                    TraceModeArg::Spline => TraceMode::Spline,
                    TraceModeArg::Polygon => TraceMode::Polygon,
                    TraceModeArg::Centerline => TraceMode::Centerline,
                };
            }
            if let Some(v) = input.spur_px {
                settings.spur_px = v;
            }
            let centerline = settings.mode == TraceMode::Centerline;
            let trace_size = size;

            // Un grupo de formas por banda (uno solo, sin tono, si no se pidió `levels`).
            let mut groups: Vec<Vec<BezPath>> = Vec::new();
            let mut trace_warnings: Vec<String> = Vec::new();
            if let Some(t) = &tones {
                // Cada banda es una imagen en blanco y negro con el mismo recuadro.
                let gray = tones::blurred(tones::luma(&cropped), settings.blur_px);
                let mut band_settings = settings.clone();
                band_settings.threshold = 0.5;
                band_settings.invert = false;
                band_settings.blur_px = 0.0;
                for (i, band) in t.bands.iter().enumerate() {
                    let img = tones::band_image(&gray, mask.as_deref(), band);
                    let traced = tlaku_trace::trace(&img, &band_settings, trace_size)?;
                    for w in traced.warnings {
                        trace_warnings.push(format!("Band {}: {w}", i + 1));
                    }
                    groups.push(traced.paths);
                }
            } else if let Some(m) = &mask {
                // Un solo umbral dentro del polígono: misma regla que el calcador, con lo de fuera
                // como fondo.
                let gray = tones::blurred(tones::luma(&cropped), settings.blur_px);
                let limit = (settings.threshold * 255.0) as f32;
                let band = if settings.invert {
                    tones::Band { lo: limit, hi: f32::INFINITY }
                } else {
                    tones::Band { lo: 0.0, hi: limit }
                };
                let img = tones::band_image(&gray, Some(m), &band);
                let mut s = settings.clone();
                s.threshold = 0.5;
                s.invert = false;
                s.blur_px = 0.0;
                let traced = tlaku_trace::trace(&img, &s, trace_size)?;
                trace_warnings.extend(traced.warnings);
                groups.push(traced.paths);
            } else {
                let traced = tlaku_trace::trace(&cropped, &settings, trace_size)?;
                trace_warnings.extend(traced.warnings);
                groups.push(traced.paths);
            }
            let total_shapes: usize = groups.iter().map(Vec::len).sum();
            if total_shapes == 0 {
                let mut msg = if tones.is_some() {
                    String::from(
                        "The trace found no shapes in any band. Check levels against the image (tlaku_inspect_image shows its brightness), \
                         set skip_lightest: false if the shapes are the light ones, or use a smaller speckle_px.",
                    )
                } else {
                    String::from(
                        "The trace found no shapes. Try a different threshold (higher traces more of the image), invert: true if the \
                         drawing is light on a dark background, or a smaller speckle_px.",
                    )
                };
                for w in &trace_warnings {
                    msg.push_str(&format!(" ({w})"));
                }
                fail!("{msg}");
            }
            if total_shapes > MAX_TRACE_SHAPES {
                fail!(
                    "The trace produced {total_shapes} shapes (limit {MAX_TRACE_SHAPES}); it looks like a photo or a noisy image. \
                     Raise speckle_px or blur_px, change the threshold or levels, trace a smaller region_px, or use tlaku_import_image to engrave it as a raster."
                );
            }

            // width_mm / height_mm miden la caja de TODAS las formas (de todas las bandas): se
            // escala uniformemente y la esquina inferior izquierda de esa caja va en `at`.
            let Some(shape_box) = groups
                .iter()
                .flatten()
                .filter_map(BezPath::bounds)
                .reduce(tlaku_doc::union)
            else {
                fail!("The trace has no measurable shape.");
            };
            let (shape_w, shape_h) = (
                shape_box.max.x - shape_box.min.x,
                shape_box.max.y - shape_box.min.y,
            );
            let k = if frame_scale.is_some() {
                // La escala ya es la del marco: la forma queda donde está en la imagen.
                1.0
            } else {
                let (wanted, have, axis) = match (input.width_mm, input.height_mm) {
                    (Some(w), _) => (w, shape_w, "width"),
                    (_, Some(h)) => (h, shape_h, "height"),
                    _ => unreachable!("target_size ya comprobó que hay una medida"),
                };
                if have <= 1e-9 {
                    fail!(
                        "The traced shape has no {axis} (it is a line), so it cannot be sized by {axis}_mm. \
                         Give the other measure, or trace with different settings."
                    );
                }
                wanted / have
            };
            let size = [size[0] * k, size[1] * k];

            // Un lote con una sola entrada de deshacer.
            let mut batch = Batch::new(d.doc.clone(), &self.shared.allowed);
            let single_color = if tones.is_none() {
                Some(match &input.layer {
                    Some(l) => resolve_layer(&mut batch.doc, l, true)?,
                    // Las líneas centrales son para cortar o marcar: la primera capa de línea.
                    None if centerline => {
                        let line = batch
                            .doc
                            .layers
                            .iter()
                            .find(|l| l.mode == LayerMode::Line)
                            .map(|l| l.color);
                        line.unwrap_or_else(|| default_layer(&mut batch.doc))
                    }
                    None => default_layer(&mut batch.doc),
                })
            } else {
                None
            };
            let base = match &input.id {
                Some(id) => id.clone(),
                None => {
                    // Un nombre libre para el objeto o el grupo, para `<base>_1` y `<base>_t1`.
                    let taken = |name: &str| {
                        batch
                            .doc
                            .objects
                            .iter()
                            .any(|o| o.id == name || o.group.as_deref() == Some(name))
                    };
                    let mut n = 0;
                    loop {
                        let cand = if n == 0 { "trace".to_string() } else { format!("trace{n}") };
                        if !taken(&cand) && !taken(&format!("{cand}_1")) && !taken(&format!("{cand}_t1")) {
                            break cand;
                        }
                        n += 1;
                    }
                }
            };
            let place = match (input.image_frame_mm, frame_scale) {
                // La esquina inferior izquierda de la región cae donde está en la imagen entera.
                (Some(f), Some(s)) => affine::translate(
                    f.x + f64::from(region[0]) * s,
                    f.y + f64::from(ih - region[1] - region[3]) * s,
                ),
                _ => affine::compose(
                    &affine::translate(at[0], at[1]),
                    &affine::compose(
                        &affine::scale(k, k),
                        &affine::translate(-shape_box.min.x, -shape_box.min.y),
                    ),
                ),
            };
            // Esquina inferior izquierda de la caja de las formas, ya en el documento.
            let box_min = affine::apply(&place, [shape_box.min.x, shape_box.min.y]);

            // Crea los objetos de cada grupo (una banda, o todo junto sin `levels`).
            let mut band_out: Vec<BandOut> = Vec::new();
            let mut all_ids: Vec<String> = Vec::new();
            let mut layer_names: Vec<String> = Vec::new();
            let mut single_group = None;
            let mut stencil_notes: Vec<String> = Vec::new();
            // Capa y banda de cada grupo con formas, para recordar cómo se calcó.
            let mut memo_layers: Vec<(tlaku_core::Rgb, Option<[f64; 2]>)> = Vec::new();
            for (gi, paths) in groups.iter().enumerate() {
                let color = match (&single_color, &tones) {
                    (Some(c), _) => *c,
                    (None, Some(t)) => match &t.layers {
                        Some(list) => resolve_layer(&mut batch.doc, &list[gi], true)?,
                        None => {
                            let name = free_layer_name(&batch.doc, gi + 1);
                            resolve_layer(&mut batch.doc, &LayerRef::Name(name), true)?
                        }
                    },
                    (None, None) => unreachable!("sin levels hay una capa única"),
                };
                let layer = layer_name(&batch.doc, color);
                if !paths.is_empty() {
                    memo_layers.push((color, tones.as_ref().map(|t| t.bands[gi].tone_range())));
                }
                let gbase = if tones.is_some() { format!("{base}_t{}", gi + 1) } else { base.clone() };
                let stencil = tones.as_ref().and_then(|t| t.stencil);
                let many = paths.len() > 1 && stencil.is_none();
                let mut ids = Vec::new();
                if let Some(sp) = stencil.filter(|_| !paths.is_empty()) {
                    // Una plantilla por banda: la hoja menos la banda, en un solo objeto.
                    let id = batch.claim_id(Some(&gbase), &gbase)?;
                    let mut o = new_object(
                        id.clone(),
                        color,
                        ObjectKind::Vector(VectorObject::new(paths.clone())),
                    );
                    o.transform = place;
                    batch.push(o);
                    let sheet = [
                        box_min[0] - sp.margin_mm,
                        box_min[1] - sp.margin_mm,
                        box_min[0] + shape_w * k + sp.margin_mm,
                        box_min[1] + shape_h * k + sp.margin_mm,
                    ];
                    for n in make_stencil(&mut batch, &id, sheet, &sp)? {
                        stencil_notes.push(format!("Band {}: {n}", gi + 1));
                    }
                    ids.push(id);
                }
                for (i, path) in paths.iter().enumerate().filter(|_| stencil.is_none()) {
                    let id = if many {
                        batch.claim_id(Some(&format!("{gbase}_{}", i + 1)), &gbase)?
                    } else {
                        batch.claim_id(Some(&gbase), &gbase)?
                    };
                    let mut o = new_object(
                        id.clone(),
                        color,
                        ObjectKind::Vector(VectorObject::new(vec![path.clone()])),
                    );
                    o.transform = place;
                    if many {
                        o.group = Some(gbase.clone());
                    }
                    batch.push(o);
                    ids.push(id);
                }
                if let Some(t) = &tones {
                    // Área y caja de la banda, ya con la escala final.
                    let objs: Vec<_> = ids.iter().filter_map(|id| batch.doc.object(id)).collect();
                    let polys: Vec<_> = objs
                        .iter()
                        .flat_map(|o| o.polylines_with(FLATTEN_MM))
                        .collect();
                    let area = crate::measure::area_perimeter(&polys).1.unwrap_or(0.0);
                    let bbox = objs
                        .iter()
                        .filter_map(|o| o.bounds())
                        .reduce(tlaku_doc::union)
                        .map(|b| bbox_of(&b));
                    band_out.push(BandOut {
                        band: gi + 1,
                        tone: t.bands[gi].tone_range(),
                        layer: layer.clone(),
                        group: many.then(|| gbase.clone()),
                        objects: ids.len(),
                        created: ids.iter().take(MAX_LISTED_IDS).cloned().collect(),
                        area_mm2: r3(area),
                        bbox_mm: bbox,
                    });
                } else if many {
                    single_group = Some(gbase.clone());
                }
                layer_names.push(layer);
                all_ids.extend(ids);
            }
            let new_doc = batch.doc;
            let all_paths: Vec<BezPath> = groups.iter().flatten().cloned().collect();
            let nodes = count_nodes(&all_paths);
            let contours = all_paths
                .iter()
                .map(|p| crate::describe::subpaths(p).len())
                .sum();
            let bbox = all_ids
                .iter()
                .filter_map(|id| new_doc.object(id).and_then(|o| o.bounds()))
                .reduce(tlaku_doc::union)
                .map(|b| bbox_of(&b))
                .unwrap_or([0.0; 4]);
            let layer = layer_names.join(", ");

            // Vista previa: el calco en rojo sobre el original (si falla, el calco se aplica igual).
            let mut warnings: Vec<String> = reduction_warning.into_iter().collect();
            warnings.extend(trace_warnings);
            warnings.extend(stencil_notes);
            if let Some(t) = &tones {
                for (i, g) in groups.iter().enumerate() {
                    if g.is_empty() {
                        let [from, to] = t.bands[i].tone_range();
                        warnings.push(format!(
                            "Band {} (brightness {from} to {to}) came out empty; its layer has no objects.",
                            i + 1
                        ));
                    }
                }
            }
            if centerline
                && let Some(color) = single_color
                && let Some(l) = new_doc.layer(color)
                && l.mode != LayerMode::Line
            {
                warnings.push(format!(
                    "Layer '{}' is not in line mode, so these open lines will not be cut or marked there; use a line-mode layer (omit layer, or tlaku_set_layer with mode line).",
                    layer_name(&new_doc, color)
                ));
            }
            let mut preview_path = None;
            let mut preview_png = None;
            if input.preview.unwrap_or(true) {
                match trace_overlay(&cropped, &all_paths, trace_size, preview_px, !centerline) {
                    Ok(png) => {
                        std::fs::create_dir_all(&self.shared.render_dir).map_err(|e| {
                            ToolError::new(format!("Cannot create the temporary render folder: {e}"))
                        })?;
                        let n = next_counter();
                        let p = self
                            .shared
                            .render_dir
                            .join(format!("trace-{}-r{}-{n}.png", d.id, d.revision + 1));
                        prune(&self.shared.render_dir);
                        write_atomic(&p, &png)?;
                        preview_path = Some(p);
                        preview_png = Some(png);
                    }
                    Err(e) => warnings.push(format!("The preview could not be drawn: {e}")),
                }
            }

            let label = input
                .label
                .clone()
                .unwrap_or_else(|| format!("Agent: trace {source_name}"));
            let revision = d.commit(new_doc, &label);
            let region_memo = match (input.region_px, &polygon) {
                (Some(r), _) => Some(TraceRegion::Rect(r)),
                (None, Some(poly)) => Some(TraceRegion::Polygon(poly.clone())),
                (None, None) => None,
            };
            for (color, band) in memo_layers {
                TraceMemo {
                    layer: color,
                    source: source_name.clone(),
                    image_px: [iw, ih],
                    threshold: settings.threshold,
                    invert: settings.invert,
                    band,
                    stencil: tones.as_ref().is_some_and(|t| t.stencil.is_some()),
                    frame_mm: input.image_frame_mm.map(|f| [f.x, f.y, f.width]),
                    region: region_memo.clone(),
                }
                .remember(&mut d.trace_memos);
            }
            let listed = all_ids.len().min(MAX_LISTED_IDS);
            let out = TraceOutput {
                doc_id: d.id.clone(),
                revision,
                created_more: (all_ids.len() > listed).then(|| all_ids.len() - listed),
                created: all_ids.into_iter().take(MAX_LISTED_IDS).collect(),
                group: single_group,
                layer,
                bands: tones.is_some().then_some(band_out),
                shapes: total_shapes,
                contours,
                nodes,
                bbox_mm: bbox,
                size_mm: [r3(size[0]), r3(size[1])],
                region_px: region,
                image_px: [iw, ih],
                traced_px,
                mm_per_px: (size[0] / f64::from(region[2]) * 1e6).round() / 1e6,
                warnings,
                preview_png_path: preview_path.as_ref().map(|p| p.display().to_string()),
            };
            let mut result = reply(trace_text(&out, &source_name), &out)?;
            if let (Some(png), Some(p)) = (preview_png, preview_path) {
                result.content.push(ContentBlock::image(
                    base64::engine::general_purpose::STANDARD.encode(&png),
                    "image/png",
                ));
                result.content.push(ContentBlock::resource_link(
                    Resource::new(
                        file_uri(&p),
                        p.file_name().map_or_else(
                            || "trace.png".to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        ),
                    )
                    .with_mime_type("image/png")
                    .with_size(png.len() as u64),
                ));
            }
            Ok(result)
        }).await
    }

    async fn import_image_impl(&self, input: &ImportImageInput) -> ToolResult<CallToolResult> {
        let at = check_at(input.at)?;
        if let Some(id) = &input.id {
            check_id(id)?;
        }
        let file = self.shared.allowed.resolve_read(&input.path, IMPORT_EXTS)?;
        self.edit_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            let imported = crate::project::import_untrusted(&file)?;
            let mut warnings = imported.warnings;
            let Some(mut obj) = imported.objects.into_iter().next() else {
                fail!("The file has no image to import.");
            };
            let ObjectKind::Image(img) = &mut obj.kind else {
                fail!("The file is not a raster image.");
            };
            let (mut wpx, mut hpx) = (img.width_px, img.height_px);
            if wpx == 0 || hpx == 0 {
                fail!("The image has no pixels.");
            }
            let mut cropped_file = None;
            if let Some(c) = input.crop_px {
                let (path, w, h) = self.crop_image_file(&img.source_path, c, wpx, hpx)?;
                if let Some(path) = path {
                    img.source_path = path.clone();
                    cropped_file = Some(path);
                }
                (wpx, hpx) = (w, h);
                img.width_px = w;
                img.height_px = h;
            }
            let size = target_size(input.width_mm, input.height_mm, wpx, hpx, true)?;
            img.size_mm = size;
            obj.transform = affine::translate(at[0], at[1]);

            let mut batch = Batch::new(d.doc.clone(), &self.shared.allowed);
            let color = match &input.layer {
                Some(l) => resolve_layer_as(&mut batch.doc, l, Some(LayerMode::Image))?,
                None => {
                    match batch
                        .doc
                        .layers
                        .iter()
                        .find(|l| l.mode == LayerMode::Image)
                        .map(|l| l.color)
                    {
                        Some(c) => c,
                        None => {
                            for l in imported.new_layers {
                                if batch.doc.layer(l.color).is_none() {
                                    batch.doc.layers.push(l);
                                }
                            }
                            if batch.doc.layer(LayerSettings::IMAGE_COLOR).is_none() {
                                batch.doc.layers.push(LayerSettings::for_images());
                            }
                            LayerSettings::IMAGE_COLOR
                        }
                    }
                }
            };
            let mode = batch.doc.layer(color).map(|l| l.mode);
            if mode != Some(LayerMode::Image) {
                warnings.push(format!(
                    "Layer '{}' is not in image mode, so the raster will not be engraved there; use an image-mode layer (omit layer, or tlaku_set_layer with mode image).",
                    layer_name(&batch.doc, color)
                ));
            }
            obj.layer = color;
            let id = batch.claim_id(input.id.as_deref(), "image")?;
            obj.id = id.clone();
            batch.push(obj);
            let new_doc = batch.doc;
            let bbox = new_doc
                .object(&id)
                .and_then(|o| o.bounds())
                .map(|b| bbox_of(&b))
                .unwrap_or([0.0; 4]);
            let layer = layer_name(&new_doc, color);
            let layer_mode = new_doc
                .layer(color)
                .map_or("line", |l| l.mode.name())
                .to_string();
            let label = input.label.clone().unwrap_or_else(|| {
                format!(
                    "Agent: import image {}",
                    file.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())
                )
            });
            let revision = d.commit(new_doc, &label);
            let out = ImportImageOutput {
                doc_id: d.id.clone(),
                revision,
                id,
                layer,
                layer_mode,
                size_mm: [r3(size[0]), r3(size[1])],
                bbox_mm: bbox,
                image_px: [wpx, hpx],
                cropped_file,
                warnings,
            };
            let mut text = format!(
                "Imported the image as '{}' in layer '{}' ({}): {} x {} mm at [{}, {}], rev {}. The image is {} x {} px.",
                out.id,
                out.layer,
                out.layer_mode,
                out.size_mm[0],
                out.size_mm[1],
                out.bbox_mm[0],
                out.bbox_mm[1],
                out.revision,
                wpx,
                hpx
            );
            if let Some(f) = &out.cropped_file {
                text.push_str(&format!("\nCropped copy written to {f}; the object uses it."));
            }
            for w in &out.warnings {
                text.push_str(&format!("\nWarning: {w}"));
            }
            reply(text, &out)
        }).await
    }

    /// Recorta `crop` (`[x, y, w, h]` en píxeles del original) y guarda la copia como PNG junto al
    /// archivo (solo en carpetas permitidas). Devuelve la ruta de la copia (`None` si el recorte
    /// es la imagen entera) y su tamaño en píxeles.
    fn crop_image_file(
        &self,
        source: &str,
        crop: [u32; 4],
        wpx: u32,
        hpx: u32,
    ) -> ToolResult<(Option<String>, u32, u32)> {
        let [x, y, w, h] = crop;
        if w == 0
            || h == 0
            || u64::from(x) + u64::from(w) > u64::from(wpx)
            || u64::from(y) + u64::from(h) > u64::from(hpx)
        {
            fail!(
                "crop_px [{x}, {y}, {w}, {h}] must lie inside the image ({wpx} x {hpx} px) with width and height above 0. \
                 The origin is the top-left corner."
            );
        }
        if crop == [0, 0, wpx, hpx] {
            return Ok((None, wpx, hpx));
        }
        if u64::from(wpx) * u64::from(hpx) > MAX_CROP_PIXELS {
            fail!(
                "The image is too large to crop here ({wpx} x {hpx} px). Reduce it first, or use a smaller file."
            );
        }
        let src = self.shared.allowed.resolve_read(source, IMPORT_EXTS)?;
        let img =
            image::open(&src).map_err(|e| ToolError::new(format!("{}: {e}", src.display())))?;
        if img.width() != wpx || img.height() != hpx {
            fail!(
                "The image on disk is {} x {} px but the document says {wpx} x {hpx}. Re-import the file.",
                img.width(),
                img.height()
            );
        }
        let part = img.crop_imm(x, y, w, h);
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .trim_end_matches(".tlaku");
        let name = format!("{stem}.tlaku-crop-{x}-{y}-{w}-{h}.png");
        let target = src.with_file_name(name);
        let target =
            self.shared
                .allowed
                .resolve_write(&target.to_string_lossy(), &["png"], true)?;
        let mut bytes = Vec::new();
        part.write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .map_err(|e| ToolError::new(format!("Cannot write the cropped copy: {e}")))?;
        write_atomic(&target, &bytes)?;
        Ok((Some(target.to_string_lossy().into_owned()), w, h))
    }
}

fn trace_text(out: &TraceOutput, source: &str) -> String {
    let mut text = format!(
        "Traced {source} into {} shape(s) ({} contours, {} nodes) in layer '{}', rev {}. Ids: {}{}. Box [{}, {}, {}, {}] mm = {} x {} mm for the shape ({} mm per pixel; the whole image area is {} x {} mm: width_mm/height_mm size the shape, so to make that whole area an exact size use image_frame_mm).",
        out.shapes,
        out.contours,
        out.nodes,
        out.layer,
        out.revision,
        if out.created.len() > 8 {
            format!(
                "{} … (+{} more)",
                out.created[..8].join(", "),
                out.created.len() - 8 + out.created_more.unwrap_or(0)
            )
        } else {
            out.created.join(", ")
        },
        out.group.as_ref().map_or(String::new(), |g| format!(
            " (group '{g}': use ids [\"{g}\"] to act on all)"
        )),
        out.bbox_mm[0],
        out.bbox_mm[1],
        out.bbox_mm[2],
        out.bbox_mm[3],
        r3(out.bbox_mm[2] - out.bbox_mm[0]),
        r3(out.bbox_mm[3] - out.bbox_mm[1]),
        out.mm_per_px,
        out.size_mm[0],
        out.size_mm[1]
    );
    if let Some(bands) = &out.bands {
        for b in bands {
            text.push_str(&format!(
                "\nBand {} (brightness {} to {}): layer '{}', {} object(s){}, {} mm2.",
                b.band,
                b.tone[0],
                b.tone[1],
                b.layer,
                b.objects,
                b.group
                    .as_ref()
                    .map_or(String::new(), |g| format!(", group '{g}'")),
                b.area_mm2
            ));
        }
    }
    for w in &out.warnings {
        text.push_str(&format!("\nWarning: {w}"));
    }
    if out.preview_png_path.is_some() {
        text.push_str("\nPreview: the trace in red over the original image is attached.");
    }
    text
}
