//! Imágenes: `tlaku_trace_image` (calcar a vectores) y `tlaku_import_image` (raster para grabar).
//!
//! La imagen sale siempre de un archivo de una carpeta permitida (`paths.rs`) o de un objeto
//! imagen que el documento ya tiene (cuya ruta también debe estar en una carpeta permitida: un
//! `.tlaku` ajeno puede apuntar a cualquier archivo).

use super::{file_uri, finish, next_counter, prune, reply};
use crate::describe::{BBox, bbox_of, count_nodes, layer_name, r3};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, default_layer, resolve_layer};
use crate::ops::{Batch, check_id, new_object, positive};
use crate::project::write_atomic;
use crate::render::trace_overlay;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use crate::state::OpenDoc;
use base64::Engine as _;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Resource};
use rmcp::{Peer, RoleServer, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use tlaku_doc::{LayerMode, LayerSettings, ObjectKind, VectorObject, affine};
use tlaku_trace::{TraceMode, TraceSettings};

/// Formatos que lee el calcador.
const TRACE_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp"];
/// Formatos que acepta el importador de imágenes raster.
pub(super) const IMPORT_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "tga",
];
/// Formas (objetos) que un calco puede crear de una vez.
const MAX_TRACE_SHAPES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TraceModeArg {
    /// Smooth cubic curves (default; fewer nodes, best for organic shapes).
    Spline,
    /// Straight segments only.
    Polygon,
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
    /// Width in mm of the WHOLE image (or of region_px), white margins included, not of the
    /// shape inside it; the height follows the proportions. Give this or height_mm. If the user
    /// gave no size, ask instead of guessing. The reply's bbox_mm is the real box of the shape:
    /// to make the shape itself N mm, scale it afterwards (tlaku_apply_ops transform).
    pub width_mm: Option<f64>,
    /// Height in mm of the whole image (or of region_px), margins included; the width follows
    /// the proportions.
    pub height_mm: Option<f64>,
    /// Bottom-left corner `[x, y]` in mm where the result is placed. Default `[0, 0]`.
    pub at: Option<[f64; 2]>,
    /// Layer for the result (name, `#rrggbb` or index; created if missing). Default: the first
    /// layer.
    pub layer: Option<LayerRef>,
    /// Base id of the created objects (one shape keeps it; several become `<id>_1`, `<id>_2`...
    /// in the group `<id>`). Default: `trace`.
    pub id: Option<String>,
    /// Brightness threshold 0 to 1: darker pixels are ink. Default 0.5.
    pub threshold: Option<f64>,
    /// Trace the light areas instead of the dark ones. Default false.
    pub invert: Option<bool>,
    /// Blur radius in pixels applied first to smooth noisy edges (0 to 50). Default 0.
    pub blur_px: Option<f64>,
    /// Drop specks smaller than this side in pixels. Default 4.
    pub speckle_px: Option<u32>,
    /// Angle in degrees (0 to 180) from which a turn counts as a sharp corner (spline). Default 60.
    pub corner_threshold_deg: Option<f64>,
    /// 0 to 1: higher gives fewer nodes and longer curves. Default 0.2.
    pub smoothing: Option<f64>,
    /// `spline` (default) or `polygon`.
    pub mode: Option<TraceModeArg>,
    /// Trace only this part of the image: `[x, y, w, h]` in pixels from the top-left corner.
    pub region_px: Option<[u32; 4]>,
    /// Also return a small image with the trace drawn over the original. Default true.
    pub preview: Option<bool>,
    /// Revision you based the call on; if the document moved on, the call fails with a conflict.
    pub base_revision: Option<u64>,
    /// Short description for tlaku_undo and the change history.
    pub label: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TraceOutput {
    pub doc_id: String,
    /// Revision after the call.
    pub revision: u64,
    /// Ids of the objects created (one per traced shape).
    pub created: Vec<String>,
    /// Group id when several objects were created; use it as an id in apply_ops to move or scale
    /// them together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub layer: String,
    /// Number of shapes (objects) created.
    pub shapes: usize,
    /// Number of closed contours (outer outlines and holes).
    pub contours: usize,
    /// Number of nodes in total.
    pub nodes: usize,
    /// Box of the result in mm.
    pub bbox_mm: BBox,
    /// Size in mm of the whole traced image area, margins included (what width_mm/height_mm set);
    /// the size of the shape is bbox_mm.
    pub size_mm: [f64; 2],
    /// Pixels of the part of the image that was traced `[x, y, w, h]`.
    pub region_px: [u32; 4],
    /// Size in pixels of the whole image `[w, h]`.
    pub image_px: [u32; 2],
    /// Millimeters per image pixel.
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
    /// Size of the file in pixels `[w, h]`.
    pub image_px: [u32; 2],
    pub warnings: Vec<String>,
}

/// Una y solo una de dos medidas, en mm, para escalar un recuadro de `w_px` x `h_px`.
fn target_size(
    width_mm: Option<f64>,
    height_mm: Option<f64>,
    w_px: u32,
    h_px: u32,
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
        _ => fail!(
            "Give exactly one of width_mm or height_mm (the other follows the image proportions). \
             Ask the user for the real size if you do not know it."
        ),
    }
}

fn check_at(at: Option<[f64; 2]>) -> ToolResult<[f64; 2]> {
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
document (object_id). Give the real size with width_mm OR height_mm (the other follows the proportions) and where to place \
it (at). That size is of the whole image, margins included: the reply's bbox_mm is the shape's real box, so to make \
the shape itself N mm scale it afterwards. Settings: threshold, invert, blur_px, speckle_px, corner_threshold_deg, smoothing, mode (spline or polygon), and \
region_px to trace only part of the image. Run tlaku_inspect_image first for the threshold and invert to use. Best for organic shapes and logos; rebuild geometric parts (circles, \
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
        self.ask_missing_width(
            &peer,
            &input.doc_id,
            &mut input.width_mm,
            input.height_mm,
            "traced shape",
        )
        .await;
        finish(self.trace_image_impl(&input).await)
    }

    #[tool(
        name = "tlaku_import_image",
        description = "Put a bitmap in the document as a raster image object, to engrave it (photos, shaded art). Give \
the file (path, inside an allowed folder; png, jpg, jpeg, bmp, webp, tif, tiff, gif, tga), the real size with width_mm OR \
height_mm (the other follows the proportions) and the position (at, bottom-left corner in mm). It goes to an image-mode \
layer by default. Undoable with tlaku_undo. To turn a drawing into cuttable outlines use tlaku_trace_image instead.",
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
        let message = format!(
            "How wide should the {what} be, in mm? The height follows the image proportions."
        );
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
        let ceiling = self.shared.max_render_px;
        let preview_px = ceiling.min(1024);
        self.edit_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            let (bytes, source_name) =
                self.trace_source(d, input.path.as_deref(), input.object_id.as_deref())?;

            // Primero el tamaño (sin decodificar): un PNG diminuto puede declarar miles de millones
            // de píxeles.
            let reader = image::ImageReader::new(Cursor::new(&bytes))
                .with_guessed_format()
                .map_err(|e| ToolError::new(format!("{source_name}: {e}")))?;
            let (iw, ih) = reader
                .into_dimensions()
                .map_err(|e| ToolError::new(format!("{source_name}: cannot read the image: {e}")))?;
            if iw == 0
                || ih == 0
                || iw > tlaku_trace::MAX_DIMENSION_PX
                || ih > tlaku_trace::MAX_DIMENSION_PX
                || u64::from(iw) * u64::from(ih) > tlaku_trace::MAX_PIXELS
            {
                fail!(
                    "The image is {iw} x {ih} px; the tracer accepts at most {} px per side and {} megapixels. \
                     Shrink the image first or pass region_px with a smaller area.",
                    tlaku_trace::MAX_DIMENSION_PX,
                    tlaku_trace::MAX_PIXELS / 1_000_000
                );
            }
            let full = image::load_from_memory(&bytes)
                .map_err(|e| ToolError::new(format!("{source_name}: cannot decode the image: {e}")))?;

            let region = match input.region_px {
                Some([x, y, w, h]) => {
                    if w == 0 || h == 0 || u64::from(x) + u64::from(w) > u64::from(iw) || u64::from(y) + u64::from(h) > u64::from(ih) {
                        fail!(
                            "region_px [{x}, {y}, {w}, {h}] must lie inside the image ({iw} x {ih} px) with width and height above 0. \
                             The origin is the top-left corner."
                        );
                    }
                    [x, y, w, h]
                }
                None => [0, 0, iw, ih],
            };
            let cropped = if input.region_px.is_some() {
                full.crop_imm(region[0], region[1], region[2], region[3])
            } else {
                full
            };
            let size = target_size(input.width_mm, input.height_mm, region[2], region[3])?;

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
                };
            }
            let traced = tlaku_trace::trace(&cropped, &settings, size)?;
            if traced.paths.is_empty() {
                let mut msg = String::from(
                    "The trace found no shapes. Try a different threshold (higher traces more of the image), invert: true if the \
                     drawing is light on a dark background, or a smaller speckle_px.",
                );
                for w in &traced.warnings {
                    msg.push_str(&format!(" ({w})"));
                }
                fail!("{msg}");
            }
            if traced.paths.len() > MAX_TRACE_SHAPES {
                fail!(
                    "The trace produced {} shapes (limit {MAX_TRACE_SHAPES}); it looks like a photo or a noisy image. \
                     Raise speckle_px or blur_px, change the threshold, trace a smaller region_px, or use tlaku_import_image to engrave it as a raster.",
                    traced.paths.len()
                );
            }

            // Un lote con una sola entrada de deshacer.
            let mut batch = Batch::new(d.doc.clone(), &self.shared.allowed);
            let color = match &input.layer {
                Some(l) => resolve_layer(&mut batch.doc, l, true)?,
                None => default_layer(&mut batch.doc),
            };
            let many = traced.paths.len() > 1;
            let base = match &input.id {
                Some(id) => id.clone(),
                None => {
                    // Un nombre libre para el objeto o el grupo y para `<base>_1`.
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
                        if !taken(&cand) && !taken(&format!("{cand}_1")) {
                            break cand;
                        }
                        n += 1;
                    }
                }
            };
            let place = affine::translate(at[0], at[1]);
            let mut created = Vec::new();
            for (i, path) in traced.paths.iter().enumerate() {
                let id = if many {
                    batch.claim_id(Some(&format!("{base}_{}", i + 1)), &base)?
                } else {
                    batch.claim_id(Some(&base), &base)?
                };
                let mut o = new_object(
                    id.clone(),
                    color,
                    ObjectKind::Vector(VectorObject::new(vec![path.clone()])),
                );
                o.transform = place;
                if many {
                    o.group = Some(base.clone());
                }
                batch.push(o);
                created.push(id);
            }
            let new_doc = batch.doc;
            let nodes = count_nodes(&traced.paths);
            let contours = traced
                .paths
                .iter()
                .map(|p| crate::describe::subpaths(p).len())
                .sum();
            let bbox = created
                .iter()
                .filter_map(|id| new_doc.object(id).and_then(|o| o.bounds()))
                .reduce(tlaku_doc::union)
                .map(|b| bbox_of(&b))
                .unwrap_or([0.0; 4]);
            let layer = layer_name(&new_doc, color);

            // Vista previa: el calco en rojo sobre el original (si falla, el calco se aplica igual).
            let mut warnings = traced.warnings.clone();
            let (shape_w, shape_h) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
            if shape_w < size[0] * 0.97 && shape_h < size[1] * 0.97 {
                warnings.push(format!(
                    "The shape is {} x {} mm, smaller than the {} x {} mm you asked for: width_mm/height_mm size the whole image (or \
                     region_px), white margins included. For a shape of N mm wide, scale it with tlaku_apply_ops transform scale \
                     (N / {}), or trace a tighter region_px.",
                    r3(shape_w), r3(shape_h), r3(size[0]), r3(size[1]), r3(shape_w)
                ));
            }
            let mut preview_path = None;
            let mut preview_png = None;
            if input.preview.unwrap_or(true) {
                match trace_overlay(&cropped, &traced.paths, size, preview_px) {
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
            let out = TraceOutput {
                doc_id: d.id.clone(),
                revision,
                group: many.then(|| base.clone()),
                created,
                layer,
                shapes: traced.paths.len(),
                contours,
                nodes,
                bbox_mm: bbox,
                size_mm: [r3(size[0]), r3(size[1])],
                region_px: region,
                image_px: [iw, ih],
                mm_per_px: r3(size[0] / f64::from(region[2])),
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
            let (wpx, hpx) = (img.width_px, img.height_px);
            if wpx == 0 || hpx == 0 {
                fail!("The image has no pixels.");
            }
            let size = target_size(input.width_mm, input.height_mm, wpx, hpx)?;
            img.size_mm = size;
            obj.transform = affine::translate(at[0], at[1]);

            let mut batch = Batch::new(d.doc.clone(), &self.shared.allowed);
            let color = match &input.layer {
                Some(l) => resolve_layer(&mut batch.doc, l, true)?,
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
                warnings,
            };
            let mut text = format!(
                "Imported the image as '{}' in layer '{}' ({}): {} x {} mm at [{}, {}], rev {}. The file is {} x {} px.",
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
            for w in &out.warnings {
                text.push_str(&format!("\nWarning: {w}"));
            }
            reply(text, &out)
        }).await
    }
}

fn trace_text(out: &TraceOutput, source: &str) -> String {
    let mut text = format!(
        "Traced {source} into {} shape(s) ({} contours, {} nodes) in layer '{}', rev {}. Ids: {}{}. Box [{}, {}, {}, {}] mm = {} x {} mm for the shape ({} mm per pixel; the whole image area is {} x {} mm).",
        out.shapes,
        out.contours,
        out.nodes,
        out.layer,
        out.revision,
        if out.created.len() > 8 {
            format!(
                "{} … (+{} more)",
                out.created[..8].join(", "),
                out.created.len() - 8
            )
        } else {
            out.created.join(", ")
        },
        out.group
            .as_ref()
            .map_or(String::new(), |g| format!(" (group '{g}')")),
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
    for w in &out.warnings {
        text.push_str(&format!("\nWarning: {w}"));
    }
    if out.preview_png_path.is_some() {
        text.push_str("\nPreview: the trace in red over the original image is attached.");
    }
    text
}
