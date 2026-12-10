//! `tlaku_inspect_image`: qué es esta imagen y cómo conviene llevarla a una pieza.
//!
//! Primer paso del flujo de imagen a pieza (plan 1.6): mide la imagen, sugiere umbral e inversión
//! para el calcador y clasifica (silueta para cortar, dibujo de línea, foto para grabar) diciendo
//! por qué. No cambia nada. La miniatura es solo un extra.

use super::image::IMPORT_EXTS;
use super::{file_uri, finish, next_counter, prune, reply};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::inspect::{Analysis, Kind, analyze, thumbnail_png};
use crate::project::write_atomic;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use base64::Engine as _;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Resource};
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use tlaku_doc::ObjectKind;

/// Decodifica una imagen comprobando primero su tamaño declarado (un PNG diminuto puede declarar
/// miles de millones de píxeles).
pub(super) fn decode_checked(bytes: &[u8], name: &str) -> ToolResult<image::DynamicImage> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| ToolError::new(format!("{name}: {e}")))?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| ToolError::new(format!("{name}: cannot read the image: {e}")))?;
    if w == 0
        || h == 0
        || w > tlaku_trace::MAX_DIMENSION_PX
        || h > tlaku_trace::MAX_DIMENSION_PX
        || u64::from(w) * u64::from(h) > tlaku_trace::MAX_PIXELS
    {
        fail!(
            "The image is {w} x {h} px; at most {} px per side and {} megapixels are accepted. Shrink the image first.",
            tlaku_trace::MAX_DIMENSION_PX,
            tlaku_trace::MAX_PIXELS / 1_000_000
        );
    }
    image::load_from_memory(bytes)
        .map_err(|e| ToolError::new(format!("{name}: cannot decode the image: {e}")))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InspectInput {
    /// Image file inside an allowed folder (png, jpg, jpeg, bmp, webp, tif, tiff, gif, tga). Give
    /// this or object_id.
    pub path: Option<String>,
    /// Id of an image object in the document doc_id (its file must be inside an allowed folder).
    /// Give this or path.
    pub object_id: Option<String>,
    /// Document that holds object_id. Not needed with path.
    pub doc_id: Option<String>,
    /// Also save a small thumbnail (256 px) and return it as an image. Default false: the numbers
    /// are usually enough.
    pub thumbnail: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Classification {
    /// `silhouette` (solid shape: trace it to cut), `line_art` (thin strokes: trace it to engrave),
    /// `photo` (continuous tones: engrave as a raster, do not trace), `mixed` or `blank`.
    pub kind: String,
    /// `high`, `medium` or `low`.
    pub confidence: String,
    /// Why, in numbers.
    pub reason: String,
    /// What to do next with the tools of this server.
    pub next_step: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SuggestedTrace {
    /// Pass it as threshold to tlaku_trace_image (darker pixels are ink).
    pub threshold: f64,
    /// Pass it as invert: true when the background is dark and the shape is the light part.
    pub invert: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DominantColor {
    pub color: String,
    /// Share of the visible pixels, 0 to 1.
    pub share: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct InspectOutput {
    /// File name of the image.
    pub source: String,
    pub width_px: u32,
    pub height_px: u32,
    /// Size of the image object in the document, mm. Absent when the image came from a path: ask
    /// the user for the real size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_size_mm: Option<[f64; 2]>,
    /// Pixels per inch at the object size (for an engraving, 254 to 340 is plenty).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpi: Option<f64>,
    pub has_alpha: bool,
    /// Share of the pixels that are transparent, 0 to 1.
    pub transparent_fraction: f64,
    /// Share of pixels in each eighth of brightness, from dark (index 0) to light (index 7).
    pub histogram: [f64; 8],
    pub mean_brightness: f64,
    /// Share of pixels that are mid-tones (brightness 0.15 to 0.85).
    pub midtone_fraction: f64,
    /// How cleanly the pixels split into two tone groups, 0 to 1 (1 = pure black and white).
    pub two_tone_score: f64,
    /// Rough number of distinct colors (4 bits per channel, groups above 0.1% of the visible pixels).
    pub approx_colors: usize,
    pub dominant_colors: Vec<DominantColor>,
    /// Share of the picture that is ink with the suggested threshold and inversion, 0 to 1.
    pub ink_fraction: f64,
    /// Separate ink shapes (specks excluded) at that threshold.
    pub shapes: usize,
    /// Typical ink thickness as a share of the long side, 0 to 1.
    pub stroke_ratio: f64,
    pub suggested_trace: SuggestedTrace,
    pub classification: Classification,
    pub warnings: Vec<String>,
    /// Where the thumbnail PNG was saved, when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_png_path: Option<String>,
}

fn next_step(a: &Analysis) -> String {
    let (thr, inv) = (a.threshold, a.invert);
    match a.kind {
        Kind::Silhouette => format!(
            "Ask for the real size in mm if you do not have it. Rebuild circles, rectangles and text with tlaku_apply_ops primitives; \
trace the organic outline with tlaku_trace_image (threshold {thr}, invert {inv}) into a cut layer; then tlaku_check_design and \
tlaku_render_view + tlaku_compare_with_reference."
        ),
        Kind::LineArt => format!(
            "Ask for the real size in mm. Trace with tlaku_trace_image (threshold {thr}, invert {inv}) into an engrave layer (fill) or \
engrave the raster with tlaku_import_image. Cutting thin strokes rarely works: check with tlaku_check_design and min_width_mm."
        ),
        Kind::Photo => "Engrave it as a raster: tlaku_import_image at the real size (ask the user) into an image layer. Do not trace it; \
a trace of a photo is thousands of specks. For a cut outline around it, trace a separate silhouette or draw the outline with primitives."
            .to_string(),
        Kind::Mixed => format!(
            "Decide with the user: trace (threshold {thr}, invert {inv}, a little blur_px) if only the two-tone shape matters, \
or engrave it as a raster with tlaku_import_image to keep the grays."
        ),
        Kind::Blank => {
            "Nothing to trace at this contrast. Check the file, or recolor the artwork to a dark color on a light background."
                .to_string()
        }
    }
}

#[tool_router(router = inspect_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_inspect_image",
        description = "Look at an image before using it (changes nothing): size in pixels, a brightness histogram (8 bins), \
the suggested threshold (Otsu) and whether to invert it, approximate number of colors, transparency, and a guess of what it \
is: silhouette (solid shape, trace it to cut), line_art (thin strokes, trace it to engrave), photo (engrave as a raster, do \
not trace), mixed or blank, with the reason in numbers and the next step. Source: an image file in an allowed folder (path) \
or an image object of a document (doc_id + object_id). A 256 px thumbnail comes only with thumbnail: true. Step 1 of turning \
an image into a part: if the user gave no real size in mm, ask for it before tracing. Then rebuild geometric parts with \
primitives, trace the organic parts (tlaku_trace_image with the suggested settings), run tlaku_check_design and compare with \
tlaku_compare_with_reference.",
        input_schema = schema_of::<InspectInput>(),
        output_schema = schema_of::<InspectOutput>(),
        annotations(
            title = "Inspect an image",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn inspect_image(
        &self,
        Parameters(input): Parameters<InspectInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.inspect_image_impl(&input))
    }
}

impl TlakuServer {
    fn inspect_image_impl(&self, input: &InspectInput) -> ToolResult<CallToolResult> {
        // Un documento solo hace falta para leer un objeto imagen.
        let (bytes, name, object_size) = match (&input.path, &input.object_id, &input.doc_id) {
            (Some(_), None, _) => {
                let (b, n) = self.image_source(None, input.path.as_deref(), None, IMPORT_EXTS)?;
                (b, n, None)
            }
            (None, Some(id), Some(doc_id)) => self.with_doc(doc_id, |d| {
                let (b, n) = self.image_source(Some(d), None, Some(id), IMPORT_EXTS)?;
                let size = d.doc.object(id).and_then(|o| match &o.kind {
                    ObjectKind::Image(img) => Some(img.size_mm),
                    _ => None,
                });
                Ok((b, n, size))
            })?,
            (None, Some(_), None) => {
                fail!("object_id needs doc_id (the document that holds the image object).")
            }
            _ => fail!(
                "Give exactly one of path (an image file) or object_id with doc_id (an image object)."
            ),
        };
        let img = decode_checked(&bytes, &name)?;
        let a = analyze(&img);

        let mut warnings = Vec::new();
        if a.transparent_fraction > 0.01 {
            warnings.push(format!(
                "{:.0}% of the image is transparent; the tracer and the raster engraver count transparent areas as white.",
                a.transparent_fraction * 100.0
            ));
        }
        if a.light_on_transparent {
            warnings.push(
                "Light artwork on a transparent background will look empty: recolor it dark (or put it on a dark background) first."
                    .to_string(),
            );
        }
        if object_size.is_none() {
            warnings.push(
                "The real size is unknown (the image came from a file): ask the user for the width or height in mm before tracing or importing."
                    .to_string(),
            );
        }
        let dpi = object_size.map(|s| round1(f64::from(a.width_px) / (s[0] / 25.4)));
        if a.approx_colors > 200 && a.kind != Kind::Photo {
            warnings.push(format!(
                "About {} colors: the picture is noisy, expect a rough trace.",
                a.approx_colors
            ));
        }

        let mut thumb_path = None;
        let mut thumb_png = None;
        if input.thumbnail.unwrap_or(false) {
            let png = thumbnail_png(&img)?;
            std::fs::create_dir_all(&self.shared.render_dir).map_err(|e| {
                ToolError::new(format!("Cannot create the temporary render folder: {e}"))
            })?;
            let p = self
                .shared
                .render_dir
                .join(format!("inspect-{}.png", next_counter()));
            prune(&self.shared.render_dir);
            write_atomic(&p, &png)?;
            thumb_path = Some(p);
            thumb_png = Some(png);
        }

        let out = InspectOutput {
            source: name.clone(),
            width_px: a.width_px,
            height_px: a.height_px,
            object_size_mm: object_size,
            dpi,
            has_alpha: a.has_alpha,
            transparent_fraction: a.transparent_fraction,
            histogram: a.histogram,
            mean_brightness: a.mean_luma,
            midtone_fraction: a.mid_fraction,
            two_tone_score: a.separation,
            approx_colors: a.approx_colors,
            dominant_colors: a
                .dominant_colors
                .iter()
                .map(|(c, s)| DominantColor {
                    color: c.clone(),
                    share: *s,
                })
                .collect(),
            ink_fraction: a.ink_fraction,
            shapes: a.components,
            stroke_ratio: a.stroke_ratio,
            suggested_trace: SuggestedTrace {
                threshold: a.threshold,
                invert: a.invert,
            },
            classification: Classification {
                kind: a.kind.as_str().to_string(),
                confidence: a.confidence.to_string(),
                reason: a.reason.clone(),
                next_step: next_step(&a),
            },
            warnings,
            thumbnail_png_path: thumb_path.as_ref().map(|p| p.display().to_string()),
        };
        let text = format!(
            "{name}: {} x {} px{}; {}{} ({} confidence): {} Suggested trace: threshold {}{}. About {} color(s), {} separate shape(s). {}{}",
            out.width_px,
            out.height_px,
            out.dpi
                .map_or(String::new(), |d| format!(" ({d} dpi at the object size)")),
            out.classification.kind,
            if out.has_alpha && out.transparent_fraction > 0.01 {
                format!(", {:.0}% transparent", out.transparent_fraction * 100.0)
            } else {
                String::new()
            },
            out.classification.confidence,
            out.classification.reason,
            out.suggested_trace.threshold,
            if out.suggested_trace.invert {
                " with invert true"
            } else {
                ""
            },
            out.approx_colors,
            out.shapes,
            out.classification.next_step,
            if out.warnings.is_empty() {
                String::new()
            } else {
                format!(" Warnings: {}", out.warnings.join(" "))
            }
        );
        let mut result = reply(text, &out)?;
        if let (Some(png), Some(p)) = (thumb_png, thumb_path) {
            result.content.push(ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(&png),
                "image/png",
            ));
            result.content.push(ContentBlock::resource_link(
                Resource::new(
                    file_uri(&p),
                    p.file_name().map_or_else(
                        || "thumbnail.png".to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    ),
                )
                .with_mime_type("image/png")
                .with_size(png.len() as u64),
            ));
        }
        Ok(result)
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
