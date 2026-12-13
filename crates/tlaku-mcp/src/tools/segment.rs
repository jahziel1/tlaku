//! `tlaku_segment_image`: separa una imagen en regiones de color (k-means en Lab, determinista)
//! para arte en capas, como un paisaje por profundidad, donde los niveles de tono no bastan.
//!
//! Dos pasos con los mismos ajustes: primero los grupos numerados con su vista previa; después
//! las máscaras en blanco y negro (negro = forma) de las combinaciones de grupos que elige quien
//! llama, que se calcan con `tlaku_trace_image`. La lógica pura está en `segment/algo.rs` y el
//! dibujo de la vista previa en `segment/preview.rs`.

mod algo;
mod preview;

use super::image::IMPORT_EXTS;
use super::inspect::decode_checked;
use super::{file_uri, finish, reply};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::project::write_atomic;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use crate::state::SegParams;
use algo::Rgb;
use base64::Engine as _;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Resource};
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::Cursor;

/// Píxeles máximos de la rejilla donde se agrupa (lo que pasa de aquí se reduce para analizar;
/// las máscaras salen igual al tamaño de la región original).
const MAX_WORK_PX: u64 = 1_500_000;
const MAX_CLUSTERS: u32 = 16;
const MAX_MASKS: usize = 24;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaskSpec {
    /// Letters, digits, - and _: file <image>.tlaku-mask-<name>.png.
    pub name: String,
    /// Group ids that are the shape of this mask.
    pub clusters: Vec<u32>,
    /// Group ids to leave OUT of this mask even when cumulative would bring them in from the masks
    /// in front (for example the foreground, which a back layer should not carry). They are only
    /// removed from this mask, never from the others. Default: none.
    pub exclude_clusters: Option<Vec<u32>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SegmentInput {
    /// Image file in an allowed folder.
    pub path: String,
    /// Number of color groups, 2 to 16. Default 6 (with write_masks: that of the last segmentation of
    /// this image).
    pub clusters: Option<u32>,
    /// Only this part: `[x, y, w, h]` in original px, top-left origin. Masks get its size.
    pub region_px: Option<[u32; 4]>,
    /// Weight of vertical position, 0 to 2. Default 0 (color only).
    pub y_weight: Option<f64>,
    /// Majority-filter radius in px, 0 to 8. Default 2.
    pub smooth_px: Option<u32>,
    /// Smaller regions join their neighbor. Default 0.1% of the image.
    pub min_region_px: Option<u32>,
    /// Step 2: one B/W PNG per entry (black = shape), back to front. Omit clusters, region_px,
    /// y_weight, smooth_px and min_region_px to reuse step 1's (the reply says so).
    pub write_masks: Option<Vec<MaskSpec>>,
    /// Stacked layers: mask n = the groups of masks n to the last, that is its own plus those of
    /// every mask IN FRONT of it (later in write_masks), so each layer has no holes where the ones
    /// above it sit. Default false: each mask holds only its own groups. To keep some groups out
    /// of a cumulative mask give exclude_clusters in that entry; the reply lists the final groups of
    /// every mask (clusters).
    pub cumulative: Option<bool>,
    /// Real width of the whole region in mm: masks then carry trace {image_frame_mm}.
    pub width_mm: Option<f64>,
    /// Bottom-left of the region in mm, with width_mm. Default [0, 0].
    pub at: Option<[f64; 2]>,
    /// Numbered preview. Default true, false with write_masks.
    pub preview: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupOut {
    /// 1 = highest group of the image.
    pub id: u32,
    pub color: String,
    pub area_pct: f64,
    /// `[x, y, w, h]` in original image px.
    pub bbox_px: [u32; 4],
    /// 100 = top of the region, 0 = bottom.
    pub mean_height_pct: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FrameHint {
    pub x: f64,
    pub y: f64,
    pub width: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TraceHint {
    /// Pass as is to tlaku_trace_image: the mask is the whole frame, so every layer lands in place.
    pub image_frame_mm: FrameHint,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MaskOut {
    pub name: String,
    pub path: String,
    /// Groups that are black (more than asked when cumulative).
    pub clusters: Vec<u32>,
    pub black_pct: f64,
    /// Box of the shape `[x, y, w, h]` in mask px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_px: Option<[u32; 4]>,
    /// With width_mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceHint>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SegmentOutput {
    pub source: String,
    /// Region `[w, h]` in px = size of every mask.
    pub size_px: [u32; 2],
    /// Grid the colors were grouped on, when smaller than size_px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analysis_px: Option<[u32; 2]>,
    pub groups: Vec<GroupOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_png_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub masks: Option<Vec<MaskOut>>,
    /// Grouping settings taken from the previous segmentation of this image (write_masks without them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reused_settings: Option<String>,
    pub warnings: Vec<String>,
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 40
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn png_bytes(img: image::DynamicImage) -> ToolResult<Vec<u8>> {
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| ToolError::new(format!("Cannot encode the PNG: {e}")))?;
    Ok(out)
}

/// Máscara de `ow` x `oh` desde el mapa de etiquetas `ww` x `wh`: 0 (negro) donde la etiqueta
/// está en `black`, 255 donde no. Devuelve los píxeles, cuántos son forma y su caja `[x, y, w, h]`.
fn build_mask(
    labels: &[u8],
    (ww, wh): (usize, usize),
    (ow, oh): (usize, usize),
    black: &[bool],
) -> (Vec<u8>, usize, Option<[u32; 4]>) {
    let cols: Vec<usize> = (0..ow).map(|x| x * ww / ow).collect();
    let mut buf = vec![255u8; ow * oh];
    let mut count = 0usize;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..oh {
        let row = &labels[(y * wh / oh) * ww..][..ww];
        for (x, &c) in cols.iter().enumerate() {
            if black[usize::from(row[c])] {
                buf[y * ow + x] = 0;
                count += 1;
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    let bbox = (count > 0).then(|| [x0, y0, x1 - x0, y1 - y0].map(|v| v as u32));
    (buf, count, bbox)
}

/// El valor dado o, si falta, el de la segmentación anterior. Solo anota que se reusó lo que
/// cambia el resultado: un valor igual al de fábrica sale igual sin reuso.
fn pick<T: std::fmt::Debug + PartialEq>(
    given: Option<T>,
    prev: Option<T>,
    default: Option<T>,
    label: &str,
    reused: &mut Vec<String>,
) -> Option<T> {
    if given.is_none()
        && let Some(p) = &prev
        && prev != default
    {
        reused.push(format!("{label} {p:?}"));
    }
    given.or(prev)
}

#[tool_router(router = segment_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_segment_image",
        description = "Split an image into color regions (k-means in Lab, deterministic) for layered art such as a landscape by \
depth, where tone levels of tlaku_trace_image are not enough. Changes no document. Step 1: give clusters (3 to 12), optionally \
y_weight 0.3 to 0.6 (depth grows with height), region_px, smooth_px, min_region_px; the reply lists the groups numbered from the \
top of the image down (color, area %, box, mean height) and a preview PNG with the numbers; look at it. Step 2: call with the path \
and write_masks [{name, clusters:[ids]}], back to front (omitted settings reuse the last segmentation of that image; different ones segment again), \
and cumulative true for stacked layers (mask n = its own groups plus those of every later mask, i.e. everything in front of it; add exclude_clusters to an entry to leave groups out of that mask; the reply lists each mask's final groups). Each mask is a PNG, black = shape, the size of the region; trace each with tlaku_trace_image. Give width_mm (and at) to get \
the image_frame_mm to pass so every layer keeps the same scale and position.",
        input_schema = schema_of::<SegmentInput>(),
        output_schema = schema_of::<SegmentOutput>(),
        annotations(
            title = "Segment an image by color",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn segment_image(
        &self,
        Parameters(input): Parameters<SegmentInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.segment_image_impl(&input))
    }
}

impl TlakuServer {
    fn segment_image_impl(&self, input: &SegmentInput) -> ToolResult<CallToolResult> {
        let file = self.shared.allowed.resolve_read(&input.path, IMPORT_EXTS)?;
        let stamp = std::fs::metadata(&file)
            .ok()
            .and_then(|m| m.modified().ok().map(|t| (m.len(), t)));
        // Con máscaras, lo que no se da se toma de la última segmentación de esta imagen.
        let previous = if input.write_masks.is_some() {
            self.shared
                .workspace
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .last_segmentation(&file, stamp)
        } else {
            None
        };
        let mut reused: Vec<String> = Vec::new();
        let prev = previous.as_ref();
        let k_opt = pick(
            input.clusters,
            prev.map(|p| p.clusters),
            Some(6),
            "clusters",
            &mut reused,
        );
        let y_opt = pick(
            input.y_weight,
            prev.map(|p| p.y_weight),
            Some(0.0),
            "y_weight",
            &mut reused,
        );
        let smooth_opt = pick(
            input.smooth_px,
            prev.map(|p| p.smooth_px),
            Some(2),
            "smooth_px",
            &mut reused,
        );
        let region_opt = pick(
            input.region_px,
            prev.and_then(|p| p.region_px),
            None,
            "region_px",
            &mut reused,
        );
        let min_opt = pick(
            input.min_region_px,
            prev.and_then(|p| p.min_region_px),
            None,
            "min_region_px",
            &mut reused,
        );
        let k = k_opt.unwrap_or(6);
        if !(2..=MAX_CLUSTERS).contains(&k) {
            fail!("clusters must be between 2 and {MAX_CLUSTERS} (got {k}).");
        }
        let y_weight = y_opt.unwrap_or(0.0);
        if !(0.0..=2.0).contains(&y_weight) {
            fail!("y_weight must be between 0 and 2 (got {y_weight}).");
        }
        let smooth = smooth_opt.unwrap_or(2);
        if smooth > 8 {
            fail!("smooth_px must be between 0 and 8 (got {smooth}).");
        }
        let specs = input.write_masks.as_deref().unwrap_or(&[]);
        if input.write_masks.is_some() && specs.is_empty() {
            fail!("write_masks is empty: give at least one {{name, clusters}}.");
        }
        if specs.len() > MAX_MASKS {
            fail!("At most {MAX_MASKS} masks per call (got {}).", specs.len());
        }
        for (i, s) in specs.iter().enumerate() {
            if !valid_name(&s.name) {
                fail!(
                    "Mask name '{}' is not valid: use 1 to 40 letters, digits, - or _.",
                    s.name
                );
            }
            if specs[..i].iter().any(|o| o.name == s.name) {
                fail!("Two masks are named '{}'.", s.name);
            }
            if s.clusters.is_empty() {
                fail!("Mask '{}' has no clusters.", s.name);
            }
        }
        if let Some(w) = input.width_mm
            && !(w.is_finite() && w > 0.0)
        {
            fail!("width_mm must be above 0.");
        }

        // Decodificación con los límites de siempre.
        let bytes =
            std::fs::read(&file).map_err(|e| ToolError::new(format!("{}: {e}", file.display())))?;
        let name = file
            .file_name()
            .map_or_else(|| input.path.clone(), |n| n.to_string_lossy().into_owned());
        let decoded = decode_checked(&bytes, &name)?;
        drop(bytes);
        let [ow, oh] = decoded.original_px;
        let [rx, ry, rw, rh] = region_opt.unwrap_or([0, 0, ow, oh]);
        if rw == 0
            || rh == 0
            || u64::from(rx) + u64::from(rw) > u64::from(ow)
            || u64::from(ry) + u64::from(rh) > u64::from(oh)
        {
            fail!(
                "region_px [{rx}, {ry}, {rw}, {rh}] must lie inside the image ({ow} x {oh} px) with width and height above 0. \
                 The origin is the top-left corner."
            );
        }

        // Región en la imagen que se usa (puede venir reducida) y rejilla de análisis.
        let [uw, uh] = decoded.used_px();
        let (sx, sy) = (f64::from(uw) / f64::from(ow), f64::from(uh) / f64::from(oh));
        let cx = ((f64::from(rx) * sx).round() as u32).min(uw - 1);
        let cy = ((f64::from(ry) * sy).round() as u32).min(uh - 1);
        let cw = ((f64::from(rw) * sx).round() as u32).clamp(1, uw - cx);
        let ch = ((f64::from(rh) * sy).round() as u32).clamp(1, uh - cy);
        let mut rgba = decoded.image.crop_imm(cx, cy, cw, ch).to_rgba8();
        drop(decoded);
        let area = u64::from(cw) * u64::from(ch);
        if area > MAX_WORK_PX {
            let f = (MAX_WORK_PX as f64 / area as f64).sqrt();
            let nw = ((f64::from(cw) * f).floor() as u32).max(1);
            let nh = ((f64::from(ch) * f).floor() as u32).max(1);
            rgba = image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle);
        }
        let (ww, wh) = (rgba.width() as usize, rgba.height() as usize);
        let pixels: Vec<Rgb> = rgba
            .pixels()
            .map(|p| {
                let a = u32::from(p[3]);
                [0, 1, 2].map(|i| ((u32::from(p[i]) * a + 255 * (255 - a) + 127) / 255) as u8)
            })
            .collect();
        drop(rgba);

        let total = ww * wh;
        let min_region = min_opt.map_or_else(|| (total / 1000).max(8), |v| v as usize);
        let (labels, groups) = algo::segment(
            &pixels,
            ww,
            wh,
            k as usize,
            y_weight,
            smooth as usize,
            min_region,
        );
        drop(pixels);

        let (rwu, rhu) = (rw as usize, rh as usize);
        let group_out: Vec<GroupOut> = groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let [bx0, by0, bx1, by1] = g.bbox;
                let x0 = bx0 * rwu / ww;
                let y0 = by0 * rhu / wh;
                let x1 = (bx1 * rwu).div_ceil(ww).min(rwu);
                let y1 = (by1 * rhu).div_ceil(wh).min(rhu);
                GroupOut {
                    id: i as u32 + 1,
                    color: format!("#{:02x}{:02x}{:02x}", g.color[0], g.color[1], g.color[2]),
                    area_pct: r1(g.pixels as f64 * 100.0 / total as f64),
                    bbox_px: [
                        rx + x0 as u32,
                        ry + y0 as u32,
                        (x1 - x0) as u32,
                        (y1 - y0) as u32,
                    ],
                    mean_height_pct: r1((1.0 - (g.mean_row + 0.5) / wh as f64) * 100.0),
                }
            })
            .collect();

        // Los ajustes quedan para el siguiente paso (las máscaras de esta imagen).
        self.shared
            .workspace
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remember_segmentation(
                &file,
                stamp,
                SegParams {
                    clusters: k,
                    region_px: region_opt,
                    y_weight,
                    smooth_px: smooth,
                    min_region_px: min_opt,
                },
            );
        let reused_settings = (!reused.is_empty()).then(|| reused.join(", "));

        let mut warnings: Vec<String> = Vec::new();
        if (groups.len() as u32) < k {
            warnings.push(format!(
                "Only {} group(s) came out of the {k} asked (fewer distinct colors, or small regions merged).",
                groups.len()
            ));
        }
        if (ww, wh) != (rwu, rhu) {
            warnings.push(format!(
                "Colors were grouped on a {ww} x {wh} px grid (the region is {rw} x {rh} px): smooth_px and min_region_px count on that grid; \
                 the masks keep the full size with blockier edges."
            ));
        }

        // Máscaras.
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string();
        let mut masks_out: Vec<MaskOut> = Vec::new();
        if !specs.is_empty() {
            let cumulative = input.cumulative.unwrap_or(false);
            for s in specs {
                if let Some(bad) = s
                    .clusters
                    .iter()
                    .find(|&&c| c == 0 || c as usize > groups.len())
                {
                    fail!(
                        "Mask '{}': group {bad} does not exist; with these settings the groups are 1 to {}. \
                         Use the numbers of the call whose settings apply (omit the settings to reuse the last ones).",
                        s.name,
                        groups.len()
                    );
                }
            }
            for s in specs {
                if let Some(bad) = s
                    .exclude_clusters
                    .iter()
                    .flatten()
                    .find(|&&c| c == 0 || c as usize > groups.len())
                {
                    fail!(
                        "Mask '{}': exclude_clusters has group {bad}, which does not exist; the groups are 1 to {}.",
                        s.name,
                        groups.len()
                    );
                }
            }
            let at = input.at.unwrap_or([0.0, 0.0]);
            for i in 0..specs.len() {
                let to = if cumulative { specs.len() } else { i + 1 };
                let mut black = vec![false; groups.len()];
                for s in &specs[i..to] {
                    for &c in &s.clusters {
                        black[c as usize - 1] = true;
                    }
                }
                for &c in specs[i].exclude_clusters.iter().flatten() {
                    black[c as usize - 1] = false;
                }
                let (buf, count, bbox) = build_mask(&labels, (ww, wh), (rwu, rhu), &black);
                let img = image::GrayImage::from_raw(rw, rh, buf)
                    .ok_or_else(|| ToolError::new("Cannot build the mask image."))?;
                let png = png_bytes(image::DynamicImage::ImageLuma8(img))?;
                let target =
                    file.with_file_name(format!("{stem}.tlaku-mask-{}.png", specs[i].name));
                let target =
                    self.shared
                        .allowed
                        .resolve_write(&target.to_string_lossy(), &["png"], true)?;
                write_atomic(&target, &png)?;
                // El marco es el de la máscara entera (mide lo mismo que la región), no la caja de
                // los píxeles negros: el trazador limpia motas y su caja puede no coincidir.
                let trace = match (input.width_mm, bbox) {
                    (Some(w), Some(_)) => Some(TraceHint {
                        image_frame_mm: FrameHint {
                            x: r3(at[0]),
                            y: r3(at[1]),
                            width: r3(w),
                        },
                    }),
                    _ => None,
                };
                if bbox.is_none() {
                    warnings.push(format!("Mask '{}' came out empty.", specs[i].name));
                }
                masks_out.push(MaskOut {
                    name: specs[i].name.clone(),
                    path: target.to_string_lossy().into_owned(),
                    clusters: (1..=groups.len() as u32)
                        .filter(|&c| black[c as usize - 1])
                        .collect(),
                    black_pct: r1(count as f64 * 100.0 / (rwu * rhu) as f64),
                    bbox_px: bbox,
                    trace,
                });
            }
        }

        // Vista previa.
        let want_preview = input.preview.unwrap_or(specs.is_empty());
        let mut preview_path = None;
        let mut preview_png = None;
        if want_preview {
            let img = preview::render(&labels, ww, wh, &groups);
            let png = png_bytes(image::DynamicImage::ImageRgb8(img))?;
            let target = file.with_file_name(format!("{stem}.tlaku-segments.png"));
            let target =
                self.shared
                    .allowed
                    .resolve_write(&target.to_string_lossy(), &["png"], true)?;
            write_atomic(&target, &png)?;
            preview_path = Some(target);
            preview_png = Some(png);
        }

        let out = SegmentOutput {
            source: name.clone(),
            size_px: [rw, rh],
            analysis_px: ((ww, wh) != (rwu, rhu)).then_some([ww as u32, wh as u32]),
            groups: group_out,
            preview_png_path: preview_path.as_ref().map(|p| p.display().to_string()),
            masks: (!masks_out.is_empty()).then_some(masks_out),
            reused_settings,
            warnings,
        };
        let mut text = format!(
            "{name} ({rw} x {rh} px): {} group(s), top of the image first.",
            out.groups.len()
        );
        for g in &out.groups {
            text.push_str(&format!(
                " {}: {} {}% height {}%;",
                g.id, g.color, g.area_pct, g.mean_height_pct
            ));
        }
        if let Some(r) = &out.reused_settings {
            text.push_str(&format!(
                " Settings reused from the last segmentation of this image: {r}."
            ));
        }
        if let Some(m) = &out.masks {
            text.push_str(&format!(
                " Wrote {} mask(s) (black = shape, {rw} x {rh} px): {}.",
                m.len(),
                m.iter()
                    .map(|k| format!(
                        "{} = groups {}",
                        k.name,
                        k.clusters
                            .iter()
                            .map(u32::to_string)
                            .collect::<Vec<_>>()
                            .join("+")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        if !out.warnings.is_empty() {
            text.push_str(&format!(" Warnings: {}", out.warnings.join(" ")));
        }
        let mut result = reply(text, &out)?;
        if let (Some(png), Some(p)) = (preview_png, preview_path) {
            result.content.push(ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(&png),
                "image/png",
            ));
            result.content.push(ContentBlock::resource_link(
                Resource::new(
                    file_uri(&p),
                    p.file_name().map_or_else(
                        || "segments.png".to_string(),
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
