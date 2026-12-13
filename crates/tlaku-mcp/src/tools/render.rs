//! `tlaku_render_view`: una imagen pequeña del diseño, más su ruta en disco y las métricas.

use super::{file_uri, finish, next_counter, prune, reply};
use crate::describe::{BBox, bbox_of, r3};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::project::write_atomic;
use crate::render::{RenderRequest, render};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use base64::Engine as _;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Resource};
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Con qué se pinta cada objeto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColorBy {
    /// El color de su capa (por omisión).
    Layer,
    /// Un color propio por objeto, de una paleta fija.
    Object,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderInput {
    pub doc_id: String,
    /// Show only these object or group ids (the view fits them). Default: everything visible.
    pub ids: Option<Vec<String>>,
    /// Show only these layers, by name or `#rrggbb` color; the view fits
    /// them. Default: all layers.
    pub layers: Option<Vec<String>>,
    /// Zoom into this region `[x_min, y_min, x_max, y_max]` in mm. Default: fit the content
    /// (or the selected ids) with a small margin.
    pub region_mm: Option<[f64; 4]>,
    /// Longest side of the image in pixels (default and maximum 1024 unless the server was
    /// started with a higher --max-image-px).
    pub max_px: Option<u32>,
    /// Draw a light grid; its spacing is reported in grid_mm. Default true.
    pub grid: Option<bool>,
    /// Draw the outline of the bed (from the origin to bed_mm). Default false.
    pub show_bed: Option<bool>,
    /// Draw image layers as the laser would engrave them (the layer's dithering, interval and
    /// adjustments) instead of smooth gray. Default true. If the PNG cannot resolve the real dot
    /// grid a warning says so: zoom in with region_mm to see the real dots.
    pub dither_preview: Option<bool>,
    /// `layer` (default): every object in the color of its layer. `object`: every object with its
    /// own color from a fixed palette (light fill and outline), to tell the pieces of a puzzle or
    /// a nesting apart; the reply lists the color of each object in object_colors. Images are
    /// unchanged.
    pub color_by: Option<ColorBy>,
    /// Write a number on every drawn object (1, 2, 3... in document order, at a point well inside
    /// it) and list which id each number is in `labels`, to tell apart pieces whose ids say
    /// nothing (an SVG without names gives `svg_1`, `svg_2`...) before renaming them. Up to 300
    /// objects. Combine with color_by `object` for a puzzle. Default false.
    pub label_objects: Option<bool>,
    /// Also save the PNG to this path inside an allowed folder. Default: a temporary folder.
    pub save_to: Option<String>,
    /// Replace save_to if it exists. Default false.
    pub overwrite: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct RenderedLayer {
    pub name: String,
    /// `#rrggbb`, the color the layer is drawn with.
    pub color: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ObjectColor {
    pub id: String,
    /// `#rrggbb`.
    pub color: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ObjectLabel {
    /// The number written on the object in the image.
    pub n: usize,
    pub id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct RenderOutput {
    pub doc_id: String,
    pub revision: u64,
    /// Where the PNG was saved.
    pub png_path: String,
    pub width_px: u32,
    pub height_px: u32,
    pub bytes: usize,
    /// What the image shows, `[x_min, y_min, x_max, y_max]` in mm. A pixel (px, py) from the
    /// top-left is at x = x_min + px / px_per_mm, y = y_max - py / px_per_mm.
    pub view_mm: [f64; 4],
    pub px_per_mm: f64,
    /// Grid spacing in mm, if drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_mm: Option<f64>,
    /// Objects drawn.
    pub objects_visible: usize,
    pub objects_total: usize,
    /// Bounding box of the whole document in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_bbox_mm: Option<BBox>,
    /// Layers present in the view with the colors they are drawn in.
    pub layers: Vec<RenderedLayer>,
    /// With color_by `object`: the color each object is drawn in, `{id, color}` (first 60).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_colors: Option<Vec<ObjectColor>>,
    /// With color_by `object`: drawn objects beyond the 60 listed in object_colors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_colors_more: Option<usize>,
    /// With label_objects: `{n, id}` for every number drawn on the image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<ObjectLabel>>,
    /// With label_objects: drawn objects left without a number (beyond 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels_more: Option<usize>,
    /// Raster images drawn (image layers with their dithering unless dither_preview is false).
    pub images_drawn: usize,
    pub warnings: Vec<String>,
}

fn view_of(b: tlaku_core::Bounds) -> [f64; 4] {
    let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let margin = (w.max(h) * 0.05).max(2.0);
    let mut v = [
        b.min.x - margin,
        b.min.y - margin,
        b.max.x + margin,
        b.max.y + margin,
    ];
    // Un contenido plano (una línea) todavía necesita área para dibujarse.
    if v[2] - v[0] < 1.0 {
        v[0] -= 0.5;
        v[2] += 0.5;
    }
    if v[3] - v[1] < 1.0 {
        v[1] -= 0.5;
        v[3] += 0.5;
    }
    v
}

#[tool_router(router = render_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_render_view",
        description = "Look at the design: returns a small PNG image (default at most 1024 px on the long side) of \
the whole document, a region in mm, or some object ids, with each layer in its own color (fill layers tinted) and \
an optional grid; raster images are drawn too, dithered as engraved (`layers` shows only some layers). Also saves the PNG to disk (path in the reply) and reports metrics: the area shown, pixels per mm, \
grid spacing, number of visible objects and the document box. color_by `object` paints every object with its own color (light fill and outline) and lists the colors, to tell pieces apart in a puzzle or a layout. Use it after edits to check the result; to measure how close it is to a reference image use tlaku_compare_with_reference.",
        input_schema = schema_of::<RenderInput>(),
        output_schema = schema_of::<RenderOutput>(),
        annotations(
            title = "Render a view",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn render_view(
        &self,
        Parameters(input): Parameters<RenderInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.render_view_impl(&input))
    }
}

impl TlakuServer {
    fn render_view_impl(&self, input: &RenderInput) -> ToolResult<CallToolResult> {
        let ceiling = self.shared.max_render_px;
        let max_px = input.max_px.unwrap_or(ceiling.min(1024));
        if !(32..=ceiling).contains(&max_px) {
            fail!("max_px must be between 32 and {ceiling} (got {max_px}).");
        }
        let save_to = match &input.save_to {
            Some(p) => Some(self.shared.allowed.resolve_write(
                p,
                &["png"],
                input.overwrite.unwrap_or(false),
            )?),
            None => None,
        };
        self.with_doc(&input.doc_id, |d| {
            let only: Option<HashSet<usize>> = match &input.ids {
                Some(ids) => Some(super::select(&d.doc, ids)?.into_iter().collect()),
                None => None,
            };
            let layer_filter: Option<Vec<tlaku_core::Rgb>> = match &input.layers {
                Some(names) => {
                    let mut colors = Vec::new();
                    for n in names {
                        let want = n.trim();
                        let found = d.doc.layers.iter().find(|l| {
                            l.name.eq_ignore_ascii_case(want)
                                || l.color.to_string().eq_ignore_ascii_case(want)
                        });
                        match found {
                            Some(l) => colors.push(l.color),
                            None => fail!(
                                "Unknown layer '{want}'. Layers: {}.",
                                d.doc
                                    .layers
                                    .iter()
                                    .map(|l| format!("{} ({})", l.name, l.color))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        }
                    }
                    Some(colors)
                }
                None => None,
            };
            let content_box = if only.is_some() || layer_filter.is_some() {
                d.doc
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(i, o)| {
                        only.as_ref().is_none_or(|set| set.contains(i))
                            && layer_filter.as_ref().is_none_or(|ls| ls.contains(&o.layer))
                    })
                    .filter_map(|(_, o)| o.bounds())
                    .reduce(tlaku_doc::union)
            } else {
                d.doc.bounds()
            };
            let view = match input.region_mm {
                Some(r) => {
                    if r.iter().any(|v| !v.is_finite()) || r[2] <= r[0] || r[3] <= r[1] {
                        fail!("region_mm must be [x_min, y_min, x_max, y_max] with max above min.");
                    }
                    r
                }
                None => match content_box {
                    Some(b) => view_of(b),
                    None => [0.0, 0.0, d.bed_mm[0], d.bed_mm[1]],
                },
            };
            let by_object = input.color_by == Some(ColorBy::Object);
            let labeled = input.label_objects.unwrap_or(false);
            let rendered = render(&RenderRequest {
                doc: &d.doc,
                only: only.as_ref(),
                view,
                max_px,
                grid: input.grid.unwrap_or(true),
                bed_mm: input.show_bed.unwrap_or(false).then_some(d.bed_mm),
                load_image: Some(&|p: &str| self.read_picture(p)),
                layers: layer_filter.as_deref(),
                dither: input.dither_preview.unwrap_or(true),
                by_object,
                labels: labeled,
            })?;
            // Dónde queda el PNG.
            let path = match save_to {
                Some(p) => p,
                None => {
                    std::fs::create_dir_all(&self.shared.render_dir).map_err(|e| {
                        ToolError::new(format!("Cannot create the temporary render folder: {e}"))
                    })?;
                    let n = next_counter();
                    let p = self
                        .shared
                        .render_dir
                        .join(format!("render-{}-r{}-{n}.png", d.id, d.revision));
                    prune(&self.shared.render_dir);
                    p
                }
            };
            write_atomic(&path, &rendered.png)?;
            let out = RenderOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                png_path: path.display().to_string(),
                width_px: rendered.width_px,
                height_px: rendered.height_px,
                bytes: rendered.png.len(),
                view_mm: [r3(view[0]), r3(view[1]), r3(view[2]), r3(view[3])],
                px_per_mm: rendered.px_per_mm,
                grid_mm: rendered.grid_mm,
                objects_visible: rendered.visible,
                objects_total: d.doc.objects.len(),
                doc_bbox_mm: d.doc.bounds().map(|b| bbox_of(&b)),
                layers: rendered
                    .layers
                    .iter()
                    .map(|(name, color)| RenderedLayer {
                        name: name.clone(),
                        color: color.clone(),
                    })
                    .collect(),
                object_colors: by_object.then(|| {
                    rendered
                        .object_colors
                        .iter()
                        .map(|(id, color)| ObjectColor {
                            id: id.clone(),
                            color: color.clone(),
                        })
                        .collect()
                }),
                object_colors_more: (by_object && rendered.object_colors_more > 0)
                    .then_some(rendered.object_colors_more),
                labels: labeled.then(|| {
                    rendered
                        .labels
                        .iter()
                        .enumerate()
                        .map(|(i, id)| ObjectLabel { n: i + 1, id: id.clone() })
                        .collect()
                }),
                labels_more: (labeled && rendered.labels_more > 0).then_some(rendered.labels_more),
                images_drawn: rendered.images_drawn,
                warnings: rendered.warnings.clone(),
            };
            let text = format!(
                "Rendered {} rev {}: {}x{} px ({} px/mm) showing [{}, {}, {}, {}] mm; {} of {} object(s) visible; \
document box {}; grid {}; layers in view: {}. PNG saved at {}.",
                out.doc_id,
                out.revision,
                out.width_px,
                out.height_px,
                out.px_per_mm,
                out.view_mm[0],
                out.view_mm[1],
                out.view_mm[2],
                out.view_mm[3],
                out.objects_visible,
                out.objects_total,
                out.doc_bbox_mm
                    .map_or("empty".to_string(), |b| format!("[{}, {}, {}, {}] mm", b[0], b[1], b[2], b[3])),
                out.grid_mm.map_or("off".to_string(), |g| format!("every {g} mm")),
                if out.layers.is_empty() {
                    "none".to_string()
                } else {
                    out.layers
                        .iter()
                        .map(|l| format!("{} ({})", l.name, l.color))
                        .collect::<Vec<_>>()
                        .join(", ")
                },
                out.png_path
            );
            let mut text = text;
            if let Some(list) = &out.object_colors {
                text.push_str("\nColors by object: ");
                text.push_str(
                    &list
                        .iter()
                        .map(|o| format!("{} {}", o.id, o.color))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                if let Some(n) = out.object_colors_more {
                    text.push_str(&format!(" (+{n} more)"));
                }
                text.push('.');
            }
            if let Some(list) = &out.labels {
                text.push_str("\nNumbers on the image: ");
                text.push_str(
                    &list
                        .iter()
                        .map(|l| format!("{}={}", l.n, l.id))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                if let Some(n) = out.labels_more {
                    text.push_str(&format!(" (+{n} objects without a number)"));
                }
                text.push('.');
            }
            for w in &out.warnings {
                text.push_str(&format!("\nWarning: {w}"));
            }
            let mut result = reply(text, &out)?;
            result.content.push(ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(&rendered.png),
                "image/png",
            ));
            result.content.push(ContentBlock::resource_link(
                Resource::new(
                    file_uri(&path),
                    path.file_name()
                        .map_or_else(|| "render.png".to_string(), |n| n.to_string_lossy().into_owned()),
                )
                .with_mime_type("image/png")
                .with_size(rendered.png.len() as u64),
            ));
            Ok(result)
        })
    }
}

impl TlakuServer {
    /// Lee una imagen raster del documento para dibujarla en la vista. Solo de carpetas permitidas
    /// (un `.tlaku` ajeno puede apuntar a cualquier archivo) y con los límites de `decode_checked`.
    fn read_picture(&self, path: &str) -> Result<image::DynamicImage, String> {
        let file = self
            .shared
            .allowed
            .resolve_read(path, super::image::IMPORT_EXTS)
            .map_err(|e| e.message().to_string())?;
        let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let name = file
            .file_name()
            .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
        super::inspect::decode_checked(&bytes, &name)
            .map(|d| d.image)
            .map_err(|e| e.message().to_string())
    }
}
