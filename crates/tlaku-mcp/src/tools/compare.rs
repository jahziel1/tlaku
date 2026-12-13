//! `tlaku_compare_with_reference`: ¿se parece el diseño a la imagen de referencia?
//!
//! Rasteriza el diseño (o los objetos indicados) y la referencia binarizada en la misma rejilla,
//! las alinea (por caja, por la posición de un objeto imagen o por una caja dada) y devuelve la
//! intersección sobre unión (IoU), lo que sobra y lo que falta, el desglose por casillas de una
//! rejilla de 3 x 3 o 4 x 4 y, si se pide, una imagen de diferencias. Solo lee el documento.

use super::image::IMPORT_EXTS;
use super::inspect::decode_checked;
use super::{file_uri, finish, next_counter, prune, reply, select};
use crate::compare::{Frame, TraceMemo, TraceRegion, compare_masks, diff_png, ink_box};
use crate::describe::{layer_name, r3};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::inspect::{analyze, downscale};
use crate::layers::{LayerRef, find_layer};
use crate::project::write_atomic;
use crate::render::{MaskLayers, MaskRequest, design_shapes, rasterize_mask};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use crate::tones;
use base64::Engine as _;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Resource};
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tlaku_doc::{ObjectKind, affine};
use tlaku_raster::Luma;
use tlaku_raster::gray::from_dynamic;

/// Lado mayor (px) al que se reduce la referencia antes de binarizarla.
const REFERENCE_MAX_PX: u32 = 2048;
/// Lado mayor por omisión de la rejilla de comparación.
const DEFAULT_COMPARE_PX: u32 = 640;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlignArg {
    /// Scale the reference (keeping its proportions) so the box of its ink fits the box of the
    /// design, centered (default).
    Bbox,
    /// Use the position, size and rotation of the image object in the document (needs object_id).
    Placement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoxOfArg {
    /// The ink of the reference fills the box (margins fall outside).
    Shape,
    /// The whole image, margins included, fills the box.
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayersArg {
    /// Cut layers only.
    Cut,
    /// Engrave (fill) layers only.
    Engrave,
    /// Both (default).
    All,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompareInput {
    pub doc_id: String,
    /// Compare only these object or group ids. Default: every visible vector or text object.
    pub ids: Option<Vec<String>>,
    /// Compare only the objects on these layers (name, `#rrggbb` or index): one whole layer or
    /// several together. With ids, only the ids that are on these layers.
    pub on_layers: Option<Vec<LayerRef>>,
    /// Reference image file inside an allowed folder. Give this or object_id.
    pub path: Option<String>,
    /// Id of an image object of the document to use as the reference. Give this or path.
    pub object_id: Option<String>,
    /// Brightness threshold 0 to 1: darker pixels are the shape. Default: the one the layer was
    /// traced with (tlaku_trace_image, same session), else the suggested one of tlaku_inspect_image;
    /// the reply says which.
    pub threshold: Option<f64>,
    /// Treat the light pixels as the shape (dark background). Default: as the trace used, else as
    /// suggested by tlaku_inspect_image.
    pub invert: Option<bool>,
    /// The design is a stencil sheet (sheet minus the shape, as the stencil of tlaku_trace_image
    /// gives): compare what is cut out of the sheet with the reference shape, so the frame of the
    /// sheet is not an error. Default: on when the layer was traced as a stencil.
    pub stencil: Option<bool>,
    /// How to place the reference over the design: `bbox` (default) or `placement`. Ignored when
    /// reference_box_mm is given.
    pub align: Option<AlignArg>,
    /// Place the reference in this box `[x, y, width, height]` mm (bottom-left corner and size)
    /// instead of aligning by boxes. By default the box holds the SHAPE of the reference (its
    /// ink, not the margins), like width_mm in tlaku_trace_image; see reference_box_of.
    pub reference_box_mm: Option<[f64; 4]>,
    /// What reference_box_mm holds: `shape` (default) or the whole `image` with its margins.
    pub reference_box_of: Option<BoxOfArg>,
    /// Use only this rectangle of the reference, `[x, y, w, h]` in pixels of the file (origin at the
    /// top-left), before binarizing and aligning.
    pub reference_crop_px: Option<[u32; 4]>,
    /// Count only what lies inside this polygon of the reference: points `[[x, y], ...]` (3 or
    /// more) in pixels of the original file from the top-left corner (same coordinates as
    /// reference_crop_px). Both the design and the reference are cut by it, and the alignment by
    /// `bbox` uses only the reference shape inside it. Use it to judge one part of a drawing.
    pub mask_polygon_px: Option<Vec<[f64; 2]>>,
    /// Same as mask_polygon_px with an ellipse or circle `[cx, cy, rx, ry]` in pixels of the file.
    pub mask_ellipse_px: Option<[f64; 4]>,
    /// Which layers count as the design. Default `all`.
    pub layers: Option<LayersArg>,
    /// Split the compared area into a grid of 3 x 3 (default) or 4 x 4 cells.
    pub grid: Option<u32>,
    /// Longest side of the comparison grid in pixels (64 up to the server's maximum; default 640).
    pub max_px: Option<u32>,
    /// Also draw a difference image (red: the design has what the reference lacks; blue: the
    /// reference has what the design lacks; dark gray: both) and return it. Default false.
    pub diff_image: Option<bool>,
    /// Save the difference PNG to this path inside an allowed folder (implies diff_image).
    pub save_to: Option<String>,
    /// Replace save_to if it exists. Default false.
    pub overwrite: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CellOut {
    /// Row from the top (0 = top) and column from the left (0 = left).
    pub row: usize,
    pub col: usize,
    /// For example `top-left`.
    pub position: String,
    /// `[x_min, y_min, x_max, y_max]` in mm.
    pub bbox_mm: [f64; 4],
    /// Overlap of the two in this cell; absent when both are empty here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iou: Option<f64>,
    /// Design material in this cell, mm2, and reference material.
    pub design_mm2: f64,
    pub reference_mm2: f64,
    /// Design material the reference does not have here, mm2.
    pub extra_mm2: f64,
    /// Reference material the design does not cover here, mm2.
    pub missing_mm2: f64,
    /// `ok`, `extra material`, `missing material` or `shifted or reshaped`.
    pub verdict: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Alignment {
    /// `bbox`, `placement`, `box` or `frame` (where the trace put the image).
    pub mode: String,
    /// What was done, in words (which box went into which).
    pub method: String,
    /// The reference shape box in pixels of the (cropped) reference, `[x_min, y_min, x_max, y_max]`
    /// from the top-left, without the specks.
    pub reference_ink_px: [u32; 4],
    /// Specks left out when finding that box.
    pub specks_ignored: usize,
    /// Crop of the reference used, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_crop_px: Option<[u32; 4]>,
    /// Where the shape of the reference ended up, `[x_min, y_min, x_max, y_max]` in mm.
    pub reference_box_mm: [f64; 4],
    /// Box of the design, same format.
    pub design_box_mm: [f64; 4],
    /// Size in mm of one pixel of the reference.
    pub mm_per_reference_px: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CompareOutput {
    pub doc_id: String,
    pub revision: u64,
    /// Intersection over union of the design and the reference, 0 to 1 (1 = identical).
    pub iou: f64,
    /// `excellent` (0.95+), `good` (0.85+), `fair` (0.7+) or `poor`.
    pub verdict: String,
    pub design_mm2: f64,
    pub reference_mm2: f64,
    pub intersection_mm2: f64,
    /// Design material outside the reference.
    pub extra_mm2: f64,
    /// Reference material outside the design.
    pub missing_mm2: f64,
    pub alignment: Alignment,
    /// Threshold and inversion used to binarize the reference.
    pub threshold: f64,
    pub invert: bool,
    /// Where threshold and invert came from: given, the trace of a layer, or suggested.
    pub threshold_from: String,
    /// Tone interval `[from, to]` of the reference when it was a band of a trace with levels
    /// (then threshold does not apply).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<[f64; 2]>,
    /// The design was compared as a stencil (the cut-outs of the sheet).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stencil: Option<bool>,
    /// Size of the comparison grid in pixels and its resolution.
    pub grid_px: [u32; 2],
    pub px_per_mm: f64,
    /// Cells of the N x N split of the compared area, row by row from the top-left.
    pub cells: Vec<CellOut>,
    /// The three worst cells, as sentences.
    pub worst: Vec<String>,
    pub warnings: Vec<String>,
    /// Where the difference PNG was saved, when drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_png_path: Option<String>,
}

fn position_name(row: usize, col: usize, n: usize) -> String {
    if n == 3 {
        let r = ["top", "middle", "bottom"][row];
        let c = ["left", "center", "right"][col];
        match (r, c) {
            ("middle", "center") => "center".to_string(),
            ("middle", c) => c.to_string(),
            (r, "center") => r.to_string(),
            (r, c) => format!("{r}-{c}"),
        }
    } else {
        format!("row {} of {n}, column {} of {n}", row + 1, col + 1)
    }
}

fn verdict_of(iou: f64) -> &'static str {
    if iou >= 0.95 {
        "excellent"
    } else if iou >= 0.85 {
        "good"
    } else if iou >= 0.7 {
        "fair"
    } else {
        "poor"
    }
}

/// Inversa de la afín `[a b c d e f]` aplicada a `(x, y)`; `None` si no es invertible.
/// Punto dentro de un polígono (par-impar).
fn in_polygon(poly: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Si todas las capas de la selección con recuerdo de calco se calcaron con las mismas reglas,
/// devuelve ese recuerdo; si no, `None` y un aviso. `only` = objetos elegidos (todos si `None`).
fn pick_memo<'a>(
    doc: &tlaku_doc::Document,
    memos: &'a [TraceMemo],
    only: Option<&HashSet<usize>>,
    source: &str,
    file_px: [u32; 2],
) -> (Option<&'a TraceMemo>, Option<String>) {
    let mut found: Vec<&TraceMemo> = Vec::new();
    for (i, o) in doc.objects.iter().enumerate() {
        if only.is_some_and(|s| !s.contains(&i)) || o.hidden {
            continue;
        }
        if let Some(m) = memos.iter().find(|m| m.layer == o.layer)
            && !found.iter().any(|f| f.layer == m.layer)
        {
            found.push(m);
        }
    }
    let Some(first) = found.first().copied() else {
        return (None, None);
    };
    let same = |a: &TraceMemo, b: &TraceMemo| {
        (
            a.source.as_str(),
            a.image_px,
            a.threshold,
            a.invert,
            &a.band,
            a.stencil,
            &a.frame_mm,
            &a.region,
        ) == (
            b.source.as_str(),
            b.image_px,
            b.threshold,
            b.invert,
            &b.band,
            b.stencil,
            &b.frame_mm,
            &b.region,
        )
    };
    if !found.iter().all(|m| same(m, first)) {
        return (
            None,
            Some(
                "The layers were traced with different settings (tones, thresholds or regions), so no trace setting was reused; \
                 compare one layer at a time (on_layers) or give threshold and invert."
                    .to_string(),
            ),
        );
    }
    if first.source != source || first.image_px != file_px {
        return (
            None,
            Some(format!(
                "The layer was traced from '{}', not from this reference, so its trace settings were not reused.",
                first.source
            )),
        );
    }
    (Some(first), None)
}

/// ¿Cae el punto dentro de la caja `[x0, y0, x1, y1]`?
fn in_box(b: &[f64; 4], x: f64, y: f64) -> bool {
    x >= b[0] && x < b[2] && y >= b[1] && y < b[3]
}

fn invert_apply(t: &affine::Transform, x: f64, y: f64) -> Option<(f64, f64)> {
    let det = t[0] * t[3] - t[1] * t[2];
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let (dx, dy) = (x - t[4], y - t[5]);
    Some((
        (t[3] * dx - t[2] * dy) / det,
        (-t[1] * dx + t[0] * dy) / det,
    ))
}

#[tool_router(router = compare_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_compare_with_reference",
        description = "How close is the design to the reference image? Draws the design (all visible vector and text \
objects, or the ids you give; cut layers are filled with holes respected, engrave layers filled) and the reference image \
binarized (threshold and invert as tlaku_inspect_image suggests, or yours) on one grid, aligned by fitting the box of the \
reference shape (specks ignored) to the box of the design (default; the reply says what was done), by the placement of an \
image object, or into a reference_box_mm you give; reference_crop_px keeps only part of the reference. Returns the IoU (1 = identical, 0 = \
disjoint) with a verdict, the area of design that sticks out (extra_mm2) and of reference that is missing (missing_mm2), and \
a 3x3 or 4x4 breakdown by region saying where it differs, in mm. diff_image: true (or save_to) also draws a difference \
picture (red: extra, blue: missing). Reads only: nothing in the document changes. Use it after tlaku_render_view and iterate with \
the numbers: fix the worst cell, check again. Open contours are ignored; close them first (tlaku_check_design).",
        input_schema = schema_of::<CompareInput>(),
        output_schema = schema_of::<CompareOutput>(),
        annotations(
            title = "Compare the design with a reference image",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn compare_with_reference(
        &self,
        Parameters(input): Parameters<CompareInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.compare_impl(&input))
    }
}

impl TlakuServer {
    fn compare_impl(&self, input: &CompareInput) -> ToolResult<CallToolResult> {
        let n = match input.grid.unwrap_or(3) {
            g @ (3 | 4) => g as usize,
            g => fail!("grid must be 3 or 4 (got {g})."),
        };
        let ceiling = self.shared.max_render_px;
        let max_px = input.max_px.unwrap_or(ceiling.min(DEFAULT_COMPARE_PX));
        if !(64..=ceiling).contains(&max_px) {
            fail!("max_px must be between 64 and {ceiling} (got {max_px}).");
        }
        if let Some(t) = input.threshold
            && !(0.0..=1.0).contains(&t)
        {
            fail!("threshold must be between 0 and 1 (got {t}).");
        }
        if let Some(b) = input.reference_box_mm
            && (b.iter().any(|v| !v.is_finite()) || b[2] <= 0.0 || b[3] <= 0.0)
        {
            fail!(
                "reference_box_mm must be [x, y, width, height] in mm with width and height above 0."
            );
        }
        let want_diff = input.diff_image.unwrap_or(false) || input.save_to.is_some();
        let save_to = match &input.save_to {
            Some(p) => Some(self.shared.allowed.resolve_write(
                p,
                &["png"],
                input.overwrite.unwrap_or(false),
            )?),
            None => None,
        };
        let layers = match input.layers.unwrap_or(LayersArg::All) {
            LayersArg::Cut => MaskLayers::Cut,
            LayersArg::Engrave => MaskLayers::Engrave,
            LayersArg::All => MaskLayers::All,
        };

        self.with_doc(&input.doc_id, |d| {
            let (bytes, name) = self.image_source(
                Some(d),
                input.path.as_deref(),
                input.object_id.as_deref(),
                IMPORT_EXTS,
            )?;
            let mut only: Option<HashSet<usize>> = match &input.ids {
                Some(ids) => Some(select(&d.doc, ids)?.into_iter().collect()),
                None => None,
            };
            if let Some(refs) = &input.on_layers {
                if refs.is_empty() {
                    fail!("on_layers is empty: give at least one layer (name, #rrggbb or index).");
                }
                let mut colors = Vec::new();
                for r in refs {
                    colors.push(find_layer(&d.doc, r)?);
                }
                let on: HashSet<usize> = d
                    .doc
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(i, o)| {
                        colors.contains(&o.layer) && only.as_ref().is_none_or(|s| s.contains(i))
                    })
                    .map(|(i, _)| i)
                    .collect();
                if on.is_empty() {
                    fail!(
                        "No object{} is on the layers given in on_layers.",
                        if only.is_some() { " of ids" } else { "" }
                    );
                }
                only = Some(on);
            }

            // --- Referencia binarizada ------------------------------------------------------
            let decoded = decode_checked(&bytes, &name)?;
            let (file_w, file_h) = (decoded.original_px[0], decoded.original_px[1]);
            // Cómo se calcó la capa (si se sabe): umbral, banda, plantilla, región y marco.
            let (memo, memo_warning) =
                pick_memo(&d.doc, &d.trace_memos, only.as_ref(), &name, [file_w, file_h]);
            let mut memo_notes: Vec<String> = memo_warning.into_iter().collect();
            if let Some(e) = input.mask_ellipse_px {
                tones::check_ellipse("mask_ellipse_px", e).map_err(ToolError::new)?;
                if input.mask_polygon_px.is_some() {
                    fail!("Give mask_polygon_px or mask_ellipse_px, not both.");
                }
            }
            let explicit_mask = input.mask_polygon_px.is_some() || input.mask_ellipse_px.is_some();
            // La región del calco se repite solo si no se pidió otra.
            let memo_region = memo
                .filter(|_| input.reference_crop_px.is_none() && !explicit_mask)
                .and_then(|m| m.region.as_ref());
            if memo_region.is_some() {
                memo_notes
                    .push("The reference was limited to the region the layer was traced from.".to_string());
            }
            let crop_req = input.reference_crop_px.or(match memo_region {
                Some(TraceRegion::Rect(r)) => Some(*r),
                _ => None,
            });
            let mask_px: Option<Vec<[f64; 2]>> = input
                .mask_polygon_px
                .clone()
                .or_else(|| input.mask_ellipse_px.map(tones::ellipse_polygon))
                .or_else(|| match memo_region {
                    Some(TraceRegion::Polygon(p)) => Some(p.clone()),
                    _ => None,
                });
            // Recorte de la referencia, en píxeles del archivo (la imagen usada puede estar reducida).
            let crop = match crop_req {
                Some([x, y, w, h]) => {
                    if w == 0
                        || h == 0
                        || u64::from(x) + u64::from(w) > u64::from(file_w)
                        || u64::from(y) + u64::from(h) > u64::from(file_h)
                    {
                        fail!(
                            "reference_crop_px [{x}, {y}, {w}, {h}] must lie inside the image ({file_w} x {file_h} px) with width and height above 0. \
                             The origin is the top-left corner."
                        );
                    }
                    Some([x, y, w, h])
                }
                None => None,
            };
            // Polígono de la máscara en (u, v) de la imagen usada (0..1, v hacia abajo).
            let mask_uv: Option<Vec<[f64; 2]>> = match &mask_px {
                None => None,
                Some(poly) => {
                    if poly.len() < 3 || poly.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
                        fail!(
                            "mask_polygon_px needs 3 or more finite points [[x, y], ...] in pixels of the original image."
                        );
                    }
                    let ([ox, oy], [cw, ch]) = match crop {
                        Some([x, y, w, h]) => ([f64::from(x), f64::from(y)], [f64::from(w), f64::from(h)]),
                        None => ([0.0, 0.0], [f64::from(file_w), f64::from(file_h)]),
                    };
                    Some(poly.iter().map(|p| [(p[0] - ox) / cw, (p[1] - oy) / ch]).collect())
                }
            };
            let cropped_image;
            let full: &image::DynamicImage = match crop {
                Some([x, y, w, h]) => {
                    let (fx, fy) = (
                        f64::from(decoded.image.width()) / f64::from(file_w),
                        f64::from(decoded.image.height()) / f64::from(file_h),
                    );
                    let (uw, uh) = (decoded.image.width(), decoded.image.height());
                    let x0 = ((f64::from(x) * fx).floor() as u32).min(uw - 1);
                    let y0 = ((f64::from(y) * fy).floor() as u32).min(uh - 1);
                    let x1 = ((f64::from(x + w) * fx).ceil() as u32).clamp(x0 + 1, uw);
                    let y1 = ((f64::from(y + h) * fy).ceil() as u32).clamp(y0 + 1, uh);
                    cropped_image = decoded.image.crop_imm(x0, y0, x1 - x0, y1 - y0);
                    &cropped_image
                }
                None => &decoded.image,
            };
            let (orig_w, orig_h) = match crop {
                Some([_, _, w, h]) => (f64::from(w), f64::from(h)),
                None => (f64::from(file_w), f64::from(file_h)),
            };
            // Umbral e inversión: lo dado, si no lo del calco de la capa, si no lo sugerido.
            let suggestion = (memo.is_none()
                && (input.threshold.is_none() || input.invert.is_none()))
            .then(|| analyze(full));
            // Una máscara de un solo valor (toda negra o toda blanca) es válida: la sugerencia de
            // `inspect` la toma por un fondo oscuro y la invertiría; aquí negro = forma.
            let small = downscale(full, REFERENCE_MAX_PX);
            let gray = from_dynamic(&small, Luma::Rec601);
            let uniform_ref = gray
                .data
                .first()
                .is_some_and(|f| gray.data.iter().all(|l| (l - f).abs() < 1.5 / 255.0));
            let threshold = input
                .threshold
                .or(memo.map(|m| m.threshold))
                .unwrap_or_else(|| {
                    if uniform_ref {
                        0.5
                    } else {
                        suggestion.as_ref().map_or(0.5, |a| a.threshold)
                    }
                });
            let invert = input
                .invert
                .or(memo.map(|m| m.invert))
                .unwrap_or_else(|| !uniform_ref && suggestion.as_ref().is_some_and(|a| a.invert));
            let band = memo
                .filter(|_| input.threshold.is_none() && input.invert.is_none())
                .and_then(|m| m.band);
            let threshold_from = match (input.threshold, memo) {
                (Some(_), _) => "given".to_string(),
                (None, Some(m)) => format!(
                    "the trace of layer '{}' (from {}){}",
                    layer_name(&d.doc, m.layer),
                    m.source,
                    m.band
                        .map_or(String::new(), |b| format!(", tone band {} to {}", b[0], b[1]))
                ),
                (None, None) => "suggested by tlaku_inspect_image (no trace of this design is known; pass threshold if it was traced with another)".to_string(),
            };
            let (rw, rh) = (gray.width, gray.height);
            let limit = threshold as f32;
            let mut ink: Vec<bool> = match band {
                // Una banda de tonos del calco con levels: lo que cae en su intervalo.
                Some([lo, hi]) => {
                    let (lo, hi) = (lo as f32, hi as f32);
                    gray.data
                        .iter()
                        .map(|&l| l >= lo && (hi >= 1.0 || l < hi))
                        .collect()
                }
                None => gray.data.iter().map(|&l| (l < limit) != invert).collect(),
            };
            if let Some(poly) = &mask_uv {
                for py in 0..rh {
                    for px in 0..rw {
                        let (u, v) = ((px as f64 + 0.5) / rw as f64, (py as f64 + 0.5) / rh as f64);
                        if !in_polygon(poly, u, v) {
                            ink[py * rw + px] = false;
                        }
                    }
                }
            }
            let mut empty_reference = false;
            let ink_found = match ink_box(&ink, rw, rh) {
                None if uniform_ref => {
                    // Máscara vacía (de un solo valor y sin forma): vale, el IoU es 0; la caja para
                    // alinear es la imagen entera.
                    empty_reference = true;
                    Some(([0, 0, rw, rh], 0))
                }
                other => other,
            };
            let Some(([minx, miny, endx, endy], specks_ignored)) = ink_found else {
                fail!(
                    "The reference has no shape at threshold {threshold}{}: nothing is darker than that. Try another threshold or invert, \
                     or look at the image with tlaku_inspect_image.",
                    if invert { " with invert" } else { "" }
                );
            };
            // Caja de la tinta en coordenadas de imagen (0..1, v hacia abajo).
            let (u0, u1) = (minx as f64 / rw as f64, endx as f64 / rw as f64);
            let (v0, v1) = (miny as f64 / rh as f64, endy as f64 / rh as f64);
            let ink_px = [
                (u0 * orig_w).round() as u32,
                (v0 * orig_h).round() as u32,
                (u1 * orig_w).round() as u32,
                (v1 * orig_h).round() as u32,
            ];

            // --- Diseño ----------------------------------------------------------------------
            let (cut, engrave, open_ignored) =
                design_shapes(&d.doc, only.as_ref(), layers, 0.02);
            let all: Vec<_> = cut.iter().chain(engrave.iter().flatten()).cloned().collect();
            let Some(db) = tlaku_doc::bounds_of(&all) else {
                fail!(
                    "The design has no closed contours to compare{}. Add shapes (tlaku_apply_ops) or choose other layers.",
                    if open_ignored > 0 {
                        format!(" ({open_ignored} open contour(s) were ignored: close them first)")
                    } else {
                        String::new()
                    }
                );
            };
            let sheet_box = [db.min.x, db.min.y, db.max.x, db.max.y];
            let stencil = input.stencil.unwrap_or(memo.is_some_and(|m| m.stencil));
            // Una plantilla se compara por lo que se recorta de la hoja: su caja es la de los huecos.
            let design_box = if stencil {
                let (sw, sh) = (sheet_box[2] - sheet_box[0], sheet_box[3] - sheet_box[1]);
                let ppm0 = f64::from(max_px) / sw.max(sh).max(1e-6);
                let (gw0, gh0) = ((sw * ppm0).ceil() as usize + 2, (sh * ppm0).ceil() as usize + 2);
                let x0 = sheet_box[0] - 1.0 / ppm0;
                let y1 = sheet_box[3] + 1.0 / ppm0;
                let view0 = [x0, y1 - gh0 as f64 / ppm0, x0 + gw0 as f64 / ppm0, y1];
                let mat = rasterize_mask(&MaskRequest {
                    doc: &d.doc,
                    only: only.as_ref(),
                    layers,
                    view: view0,
                    width: gw0 as u32,
                    height: gh0 as u32,
                })?;
                let f0 = Frame {
                    width: gw0,
                    height: gh0,
                    view: view0,
                    px_per_mm: ppm0,
                };
                let holes: Vec<bool> = (0..gw0 * gh0)
                    .map(|i| {
                        let (x, y) = f0.center(i % gw0, i / gw0);
                        in_box(&sheet_box, x, y) && !mat[i]
                    })
                    .collect();
                let Some(([bx0, by0, bx1, by1], _)) = ink_box(&holes, gw0, gh0) else {
                    fail!(
                        "The design has no cut-outs inside its sheet, so there is no stencil to compare. \
                         Drop stencil, or choose the layer of the stencil."
                    );
                };
                let (ax, ay) = f0.center(bx0, by0);
                let (bx, by) = f0.center(bx1 - 1, by1 - 1);
                let h = 0.5 / ppm0;
                [ax - h, by - h, bx + h, ay + h]
            } else {
                sheet_box
            };
            let (dw, dh) = (design_box[2] - design_box[0], design_box[3] - design_box[1]);

            // --- Alineación: (u, v) de la imagen a mm del documento ---------------------------
            let mut warnings: Vec<String> = decoded.warning().into_iter().collect();
            if empty_reference {
                warnings.push(format!(
                    "The reference is a single-value image with no shape at threshold {threshold}{}: it is an empty mask, so the IoU is 0 and everything in the design counts as extra. The whole image was used to place it.",
                    if invert { " with invert" } else { "" }
                ));
            }
            if specks_ignored > 0 {
                warnings.push(format!(
                    "{specks_ignored} speck(s) of the reference were left out when finding the box of its shape."
                ));
            }
            let (mode, method, m): (&str, String, affine::Transform) =
                if let Some([x, y, w, h]) = input.reference_box_mm {
                    if input.reference_box_of == Some(BoxOfArg::Image) {
                        (
                            "box",
                            "the whole reference image (margins included) placed in reference_box_mm".to_string(),
                            [w, 0.0, 0.0, -h, x, y + h],
                        )
                    } else {
                        // La tinta ocupa justo la caja dada (la imagen entera queda más grande).
                        let (du, dv) = (u1 - u0, v1 - v0);
                        (
                            "box",
                            "the ink box of the reference placed in reference_box_mm".to_string(),
                            [
                                w / du,
                                0.0,
                                0.0,
                                -h / dv,
                                x - u0 * w / du,
                                y + h + v0 * h / dv,
                            ],
                        )
                    }
                } else if input.align.is_none()
                    && let Some([fx, fy, fw]) = memo.and_then(|m| m.frame_mm)
                {
                    // El calco puso la imagen entera en un marco: la referencia cae igual.
                    let s = fw / f64::from(file_w);
                    let (cx, cy) = crop.map_or((0.0, 0.0), |c| (f64::from(c[0]), f64::from(c[1])));
                    (
                        "frame",
                        format!(
                            "the reference placed where the trace put the image (image_frame_mm, {} mm per pixel)",
                            r3(s)
                        ),
                        [orig_w * s, 0.0, 0.0, -orig_h * s, fx + cx * s, fy + (f64::from(file_h) - cy) * s],
                    )
                } else if input.align == Some(AlignArg::Placement) {
                    let Some(id) = &input.object_id else {
                        fail!("align placement needs object_id (an image object of the document); with a file use bbox or reference_box_mm.");
                    };
                    let Some(o) = d.doc.object(id) else {
                        fail!("No object with id '{id}'.");
                    };
                    let ObjectKind::Image(img) = &o.kind else {
                        fail!("Object '{id}' is not an image.");
                    };
                    let [w, h] = img.size_mm;
                    let placed = affine::compose(&o.transform, &[w, 0.0, 0.0, -h, 0.0, h]);
                    // Con recorte, (u, v) del recorte son una parte de (u, v) de la imagen entera.
                    let part = match crop {
                        Some([x, y, cw, ch]) => [
                            f64::from(cw) / f64::from(file_w),
                            0.0,
                            0.0,
                            f64::from(ch) / f64::from(file_h),
                            f64::from(x) / f64::from(file_w),
                            f64::from(y) / f64::from(file_h),
                        ],
                        None => affine::IDENTITY,
                    };
                    (
                        "placement",
                        format!("the position, size and rotation of image object '{id}'"),
                        affine::compose(&placed, &part),
                    )
                } else {
                    let (inkw, inkh) = ((u1 - u0) * orig_w, (v1 - v0) * orig_h);
                    if dw <= 0.0 || dh <= 0.0 {
                        fail!("The design has no area (it is a line): nothing to align by box.");
                    }
                    let s = (dw / inkw).min(dh / inkh);
                    let ratio = (dw / dh) / (inkw / inkh);
                    if !(0.92..=1.08).contains(&ratio) {
                        warnings.push(format!(
                            "Proportions differ: the design is {} x {} mm ({}:1) and the reference shape is {}:1; the reference was scaled uniformly \
                             and centered, so the IoU is limited by the mismatch. Fix the proportions (check the real size) before polishing details. \
                             If you compare only some objects or layers of the design, use reference_box_mm (box of their shape) instead.",
                            r3(dw),
                            r3(dh),
                            r3(dw / dh),
                            r3(inkw / inkh)
                        ));
                    }
                    let (cx, cy) = ((design_box[0] + design_box[2]) / 2.0, (design_box[1] + design_box[3]) / 2.0);
                    let (uc, vc) = ((u0 + u1) / 2.0 * orig_w, (v0 + v1) / 2.0 * orig_h);
                    (
                        "bbox",
                        format!(
                            "the ink box of the reference ({} x {} px, specks ignored) scaled uniformly by {} mm per pixel to fit the box of the design, centered",
                            ink_px[2] - ink_px[0],
                            ink_px[3] - ink_px[1],
                            r3(s)
                        ),
                        [orig_w * s, 0.0, 0.0, -orig_h * s, cx - uc * s, cy + vc * s],
                    )
                };
            if !affine::is_finite(&m) {
                fail!("The placement is not a valid transform.");
            }
            // Dónde cae la caja de la tinta de la referencia.
            let corners = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(|p| affine::apply(&m, p));
            let ref_box = corners.iter().fold(
                [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
                |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])],
            );
            let cmp_box = [
                design_box[0].min(ref_box[0]),
                design_box[1].min(ref_box[1]),
                design_box[2].max(ref_box[2]),
                design_box[3].max(ref_box[3]),
            ];
            let (cw, ch) = (cmp_box[2] - cmp_box[0], cmp_box[3] - cmp_box[1]);
            if !(cw > 0.0 && ch > 0.0 && cw.is_finite() && ch.is_finite()) {
                fail!("The compared area is empty or not finite.");
            }

            // --- Rejilla común -----------------------------------------------------------------
            let ppm = f64::from(max_px) / cw.max(ch);
            let (gw, gh) = ((cw * ppm).ceil() as usize + 2, (ch * ppm).ceil() as usize + 2);
            let x0 = cmp_box[0] - 1.0 / ppm;
            let y1 = cmp_box[3] + 1.0 / ppm;
            let view = [x0, y1 - gh as f64 / ppm, x0 + gw as f64 / ppm, y1];
            let frame = Frame {
                width: gw,
                height: gh,
                view,
                px_per_mm: ppm,
            };
            let mut design_mask = rasterize_mask(&MaskRequest {
                doc: &d.doc,
                only: only.as_ref(),
                layers,
                view,
                width: gw as u32,
                height: gh as u32,
            })?;
            if stencil {
                // Solo cuentan los huecos de la hoja; el marco de la hoja no es material.
                for iy in 0..gh {
                    for ix in 0..gw {
                        let (x, y) = frame.center(ix, iy);
                        let i = iy * gw + ix;
                        design_mask[i] = in_box(&sheet_box, x, y) && !design_mask[i];
                    }
                }
            }
            let mut reference_mask = vec![false; gw * gh];
            for iy in 0..gh {
                for ix in 0..gw {
                    let (x, y) = frame.center(ix, iy);
                    let Some((u, v)) = invert_apply(&m, x, y) else {
                        fail!("The placement has no area (a zero scale).");
                    };
                    if let Some(poly) = &mask_uv
                        && !in_polygon(poly, u, v)
                    {
                        design_mask[iy * gw + ix] = false;
                        continue;
                    }
                    if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                        let (px, py) = ((u * rw as f64) as usize, (v * rh as f64) as usize);
                        reference_mask[iy * gw + ix] = ink[py.min(rh - 1) * rw + px.min(rw - 1)];
                    }
                }
            }

            let cmp = compare_masks(&design_mask, &reference_mask, &frame, cmp_box, n);
            let cell_area = (cw / n as f64) * (ch / n as f64);
            let cells: Vec<CellOut> = cmp
                .cells
                .iter()
                .map(|c| {
                    let tol = (cell_area * 0.02).max(0.5 / (ppm * ppm));
                    let verdict = match (c.extra_mm2 > tol, c.missing_mm2 > tol) {
                        (false, false) => "ok",
                        (true, false) => "extra material",
                        (false, true) => "missing material",
                        (true, true) => "shifted or reshaped",
                    };
                    CellOut {
                        row: c.row,
                        col: c.col,
                        position: position_name(c.row, c.col, n),
                        bbox_mm: c.bbox_mm.map(r3),
                        iou: c.iou.map(|v| (v * 1000.0).round() / 1000.0),
                        design_mm2: r3(c.design_mm2),
                        reference_mm2: r3(c.reference_mm2),
                        extra_mm2: r3(c.extra_mm2),
                        missing_mm2: r3(c.missing_mm2),
                        verdict: verdict.to_string(),
                    }
                })
                .collect();
            let mut order: Vec<&CellOut> = cells.iter().filter(|c| c.verdict != "ok").collect();
            order.sort_by(|a, b| {
                (b.extra_mm2 + b.missing_mm2)
                    .partial_cmp(&(a.extra_mm2 + a.missing_mm2))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let worst: Vec<String> = order
                .iter()
                .take(3)
                .map(|c| {
                    format!(
                        "{} [{}, {}, {}, {}] mm: {} (extra {} mm2, missing {} mm2)",
                        c.position, c.bbox_mm[0], c.bbox_mm[1], c.bbox_mm[2], c.bbox_mm[3], c.verdict, c.extra_mm2, c.missing_mm2
                    )
                })
                .collect();

            warnings.extend(memo_notes);
            if open_ignored > 0 {
                warnings.push(format!(
                    "{open_ignored} open contour(s) were ignored (only closed shapes count as material)."
                ));
            }
            if cmp.design_mm2 <= 0.0 {
                warnings.push("The design covers no area on the grid (shapes thinner than a pixel?).".to_string());
            }

            // --- Imagen de diferencias ----------------------------------------------------------
            let mut diff_path = None;
            let mut diff_bytes = None;
            if want_diff {
                let png = diff_png(&design_mask, &reference_mask, &frame, cmp_box, n)?;
                let p = match save_to {
                    Some(p) => p,
                    None => {
                        std::fs::create_dir_all(&self.shared.render_dir).map_err(|e| {
                            ToolError::new(format!("Cannot create the temporary render folder: {e}"))
                        })?;
                        let p = self.shared.render_dir.join(format!(
                            "compare-{}-r{}-{}.png",
                            d.id,
                            d.revision,
                            next_counter()
                        ));
                        prune(&self.shared.render_dir);
                        p
                    }
                };
                write_atomic(&p, &png)?;
                diff_path = Some(p);
                diff_bytes = Some(png);
            }

            let iou = (cmp.iou * 10000.0).round() / 10000.0;
            let out = CompareOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                iou,
                verdict: verdict_of(cmp.iou).to_string(),
                design_mm2: r3(cmp.design_mm2),
                reference_mm2: r3(cmp.reference_mm2),
                intersection_mm2: r3(cmp.intersection_mm2),
                extra_mm2: r3(cmp.extra_mm2),
                missing_mm2: r3(cmp.missing_mm2),
                alignment: Alignment {
                    mode: mode.to_string(),
                    method,
                    reference_ink_px: ink_px,
                    specks_ignored,
                    reference_crop_px: crop,
                    reference_box_mm: ref_box.map(r3),
                    design_box_mm: design_box.map(r3),
                    mm_per_reference_px: r3((ref_box[2] - ref_box[0]) / ((u1 - u0) * orig_w)),
                },
                threshold: (threshold * 1000.0).round() / 1000.0,
                invert,
                threshold_from,
                band,
                stencil: stencil.then_some(true),
                grid_px: [gw as u32, gh as u32],
                px_per_mm: r3(ppm),
                cells,
                worst,
                warnings,
                diff_png_path: diff_path.as_ref().map(|p| p.display().to_string()),
            };
            let mut text = format!(
                "{} rev {}: IoU {} ({}). Design {} mm2, reference {} mm2, overlap {} mm2; {} mm2 of design sticks out, {} mm2 of reference is missing. \
Aligned by {}: {}; reference threshold {}{}.",
                out.doc_id,
                out.revision,
                out.iou,
                out.verdict,
                out.design_mm2,
                out.reference_mm2,
                out.intersection_mm2,
                out.extra_mm2,
                out.missing_mm2,
                out.alignment.mode,
                out.alignment.method,
                out.threshold,
                if out.invert { " (inverted)" } else { "" }
            );
            text.push_str(&format!(" Threshold from {}.", out.threshold_from));
            if out.stencil == Some(true) {
                text.push_str(" Compared as a stencil: only what is cut out of the sheet counts.");
            }
            if out.worst.is_empty() {
                text.push_str(" Every region matches.");
            } else {
                text.push_str(" Worst regions: ");
                text.push_str(&out.worst.join("; "));
                text.push('.');
            }
            for w in &out.warnings {
                text.push_str(&format!(" Note: {w}"));
            }
            let mut result = reply(text, &out)?;
            if let (Some(png), Some(p)) = (diff_bytes, diff_path) {
                result.content.push(ContentBlock::image(
                    base64::engine::general_purpose::STANDARD.encode(&png),
                    "image/png",
                ));
                result.content.push(ContentBlock::resource_link(
                    Resource::new(
                        file_uri(&p),
                        p.file_name().map_or_else(
                            || "compare.png".to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        ),
                    )
                    .with_mime_type("image/png")
                    .with_size(png.len() as u64),
                ));
            }
            Ok(result)
        })
    }
}
