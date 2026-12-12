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

/// Techo duro por lado, en píxeles, de una imagen que se acepta aunque haya que reducirla.
pub(super) const HARD_MAX_SIDE_PX: u32 = 20_000;
/// Techo duro de píxeles (100 MP). Por encima de esto se rechaza sin decodificar: protege de las
/// bombas de descompresión (un PNG diminuto que declara miles de millones de píxeles).
pub(super) const HARD_MAX_PIXELS: u64 = 100_000_000;
/// Memoria máxima que se le concede al decodificador (la imagen ya decodificada).
const DECODE_MAX_ALLOC: u64 = 1 << 30;

/// Una imagen lista para analizar, calcar o comparar, con su tamaño original.
pub(super) struct Decoded {
    /// La imagen, reducida si no cabía en el límite del calcador.
    pub image: image::DynamicImage,
    /// Tamaño en píxeles del archivo `[ancho, alto]`.
    pub original_px: [u32; 2],
}

impl Decoded {
    /// `true` si la imagen se redujo respecto al archivo.
    pub fn reduced(&self) -> bool {
        self.image.width() != self.original_px[0] || self.image.height() != self.original_px[1]
    }

    /// Tamaño en píxeles de la imagen que se usa `[ancho, alto]`.
    pub fn used_px(&self) -> [u32; 2] {
        [self.image.width(), self.image.height()]
    }

    /// Aviso para el agente cuando la imagen se redujo.
    pub fn warning(&self) -> Option<String> {
        self.reduced().then(|| {
            let [w, h] = self.original_px;
            let [uw, uh] = self.used_px();
            format!(
                "The image is {w} x {h} px, over the {} px per side / {} megapixel limit of the tracer, so it was reduced \
                 to {uw} x {uh} px (same proportions) before use. Pixel settings such as blur_px and speckle_px count in the reduced \
                 image; region_px is still in the pixels of the original file.",
                tlaku_trace::MAX_DIMENSION_PX,
                tlaku_trace::MAX_PIXELS / 1_000_000
            )
        })
    }
}

/// Tamaño al que hay que reducir una imagen de `w` x `h` para que quepa en el límite del
/// calcador conservando la proporción; el mismo tamaño si ya cabe.
fn fit_size(w: u32, h: u32) -> (u32, u32) {
    let (wf, hf) = (f64::from(w), f64::from(h));
    let by_side = f64::from(tlaku_trace::MAX_DIMENSION_PX) / wf.max(hf);
    let by_area = (tlaku_trace::MAX_PIXELS as f64 / (wf * hf)).sqrt();
    let k = by_side.min(by_area).min(1.0);
    if k >= 1.0 {
        return (w, h);
    }
    let mut nw = ((wf * k).floor() as u32).max(1);
    let mut nh = ((hf * k).floor() as u32).max(1);
    // Por redondeo del lado corto nunca se pasa del límite; se comprueba por si acaso.
    while nw > tlaku_trace::MAX_DIMENSION_PX
        || nh > tlaku_trace::MAX_DIMENSION_PX
        || u64::from(nw) * u64::from(nh) > tlaku_trace::MAX_PIXELS
    {
        nw = nw.saturating_sub(1).max(1);
        nh = nh.saturating_sub(1).max(1);
    }
    (nw, nh)
}

/// Decodifica una imagen comprobando primero su tamaño declarado (un PNG diminuto puede declarar
/// miles de millones de píxeles) y la reduce, conservando la proporción, si pasa del límite del
/// calcador. Solo se rechaza por encima del techo duro (`HARD_MAX_*`). Es el único camino por el
/// que las herramientas de imagen del servidor leen un archivo.
pub(super) fn decode_checked(bytes: &[u8], name: &str) -> ToolResult<Decoded> {
    let open = || {
        image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| ToolError::new(format!("{name}: {e}")))
    };
    let (w, h) = open()?
        .into_dimensions()
        .map_err(|e| ToolError::new(format!("{name}: cannot read the image: {e}")))?;
    if w == 0 || h == 0 {
        fail!("{name}: the image has no pixels.");
    }
    if w > HARD_MAX_SIDE_PX || h > HARD_MAX_SIDE_PX || u64::from(w) * u64::from(h) > HARD_MAX_PIXELS
    {
        fail!(
            "The image is {w} x {h} px; at most {HARD_MAX_SIDE_PX} px per side and {} megapixels are accepted, even to be reduced. \
             Shrink the image first.",
            HARD_MAX_PIXELS / 1_000_000
        );
    }
    let mut reader = open()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(HARD_MAX_SIDE_PX);
    limits.max_image_height = Some(HARD_MAX_SIDE_PX);
    limits.max_alloc = Some(DECODE_MAX_ALLOC);
    reader.limits(limits);
    let full = reader
        .decode()
        .map_err(|e| ToolError::new(format!("{name}: cannot decode the image: {e}")))?;
    let (nw, nh) = fit_size(w, h);
    let image = if (nw, nh) == (w, h) {
        full
    } else {
        full.resize_exact(nw, nh, image::imageops::FilterType::Triangle)
    };
    Ok(Decoded {
        image,
        original_px: [w, h],
    })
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
    /// Only present, with the value `centerline`, when the image is line art with thin strokes of an
    /// even width: pass it as mode to tlaku_trace_image to get ONE line per stroke instead of a
    /// double outline. Absent for filled shapes and photos: use the default mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Typical stroke width in pixels of the image (only with mode centerline): the starting point
    /// for spur_px (the default 5 suits thin strokes; raise it to about this width for thick ones).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_width_px: Option<f64>,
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
    /// Size of the file in pixels.
    pub width_px: u32,
    pub height_px: u32,
    /// Size in pixels `[w, h]` the image was reduced to before measuring it (it was over the
    /// tracer limit); absent when it was used as is. The numbers below come from the reduced image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analyzed_px: Option<[u32; 2]>,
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
    if a.centerline {
        // Arte de líneas de grosor parejo (boceto, firma, letra a mano): un trazo = una línea.
        return format!(
            "Thin strokes of an even width (about {w} px) and no filled areas: trace it with tlaku_trace_image mode \"centerline\" \
(threshold {thr}, invert {inv}) so each stroke comes out as ONE open line. Do not use the default mode: it would outline both \
sides of every stroke (a double line). spur_px defaults to 5; raise it to about {w} if small stubs appear. The lines go to a line \
layer (engrave or cut them as lines). Ask for the real size in mm first; then tlaku_check_design and tlaku_render_view + \
tlaku_compare_with_reference.",
            w = a.stroke_width_px.round().max(1.0),
        );
    }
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
a trace of a photo is thousands of specks. For a cut outline around it, trace a separate silhouette or draw the outline with primitives. \
For layered art (by depth or color, e.g. wood layers), run tlaku_segment_image, then tlaku_trace_image with image_frame_mm."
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
is: silhouette (solid shape, trace it to cut), line_art (thin strokes, trace it to engrave; when the strokes are thin and of \
even width the reply recommends tlaku_trace_image mode centerline in suggested_trace.mode), photo (engrave as a raster, do \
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
        let decoded = decode_checked(&bytes, &name)?;
        let img = &decoded.image;
        let a = analyze(img);
        let [orig_w, orig_h] = decoded.original_px;

        let mut warnings = Vec::new();
        warnings.extend(decoded.warning());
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
        let dpi = object_size.map(|s| round1(f64::from(orig_w) / (s[0] / 25.4)));
        if a.approx_colors > 200 && a.kind != Kind::Photo {
            warnings.push(format!(
                "About {} colors: the picture is noisy, expect a rough trace.",
                a.approx_colors
            ));
        }

        let mut thumb_path = None;
        let mut thumb_png = None;
        if input.thumbnail.unwrap_or(false) {
            let png = thumbnail_png(img)?;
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
            width_px: orig_w,
            height_px: orig_h,
            analyzed_px: decoded.reduced().then(|| decoded.used_px()),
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
                mode: a.centerline.then(|| "centerline".to_string()),
                stroke_width_px: a.centerline.then_some(a.stroke_width_px),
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

#[cfg(test)]
mod tests {
    use super::fit_size;

    #[test]
    fn fit_size_reduces_by_side_by_area_and_leaves_what_fits() {
        // Cabe: igual.
        assert_eq!(fit_size(4000, 4000), (4000, 4000));
        assert_eq!(fit_size(8192, 1953), (8192, 1953));
        // Por lado: 9000 x 400 -> 8192 de ancho, misma proporción.
        let (w, h) = fit_size(9000, 400);
        assert_eq!(w, 8192);
        assert!((f64::from(w) / f64::from(h) - 22.5).abs() < 0.2);
        // Por área: 4100 x 4100 = 16,8 MP cabe por lado pero no por área.
        let (w, h) = fit_size(4100, 4100);
        assert!(
            u64::from(w) * u64::from(h) <= tlaku_trace::MAX_PIXELS,
            "{w} x {h}"
        );
        assert_eq!(w, h);
        assert!(w > 3900);
        // Foto de 24 MP (6000 x 4000): cabe por lado, se reduce por área conservando 3:2.
        let (w, h) = fit_size(6000, 4000);
        assert!(u64::from(w) * u64::from(h) <= tlaku_trace::MAX_PIXELS);
        assert!((f64::from(w) / f64::from(h) - 1.5).abs() < 0.01);
        // Una tira de 1 px de alto no desaparece.
        assert_eq!(fit_size(20_000, 1).1, 1);
    }
}
