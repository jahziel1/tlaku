//! Leer los objetos del documento: lista paginada y ficha de uno.

use super::{Detail, finish, reply};
use crate::describe::{BBox, ObjectInfo, fmt_bbox, object_info, r3};
use crate::error::ToolResult;
use crate::fail;
use crate::layers::{LayerRef, find_layer};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tlaku_doc::{Document, ObjectKind};

const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KindFilter {
    Vector,
    Text,
    Image,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListObjectsInput {
    pub doc_id: String,
    /// Skip this many matching objects (default 0).
    pub offset: Option<usize>,
    /// How many to return (default 50, maximum 200).
    pub limit: Option<usize>,
    /// Only objects in this layer (name, `#rrggbb` or index).
    pub layer: Option<LayerRef>,
    /// Only objects of this kind.
    pub kind: Option<KindFilter>,
    /// Only objects whose bounding box touches this region `[x_min, y_min, x_max, y_max]` mm.
    pub region_mm: Option<[f64; 4]>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListObjectsOutput {
    pub doc_id: String,
    pub revision: u64,
    /// Objects that match the filters (all pages).
    pub total: usize,
    pub offset: usize,
    pub objects: Vec<ObjectInfo>,
    /// Pass this as offset to get the next page; absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetObjectInput {
    pub doc_id: String,
    /// Object id.
    pub id: String,
    /// `concise` (default): box, contours, nodes. `full` adds the simplified geometry.
    pub detail: Option<Detail>,
    /// With detail full: maximum deviation in mm of the simplified polylines (default 0.1,
    /// range 0.01 to 5).
    pub tolerance_mm: Option<f64>,
    /// With detail full: maximum number of points returned (default 400, maximum 2000).
    pub max_points: Option<usize>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GeometryPath {
    pub closed: bool,
    /// Points `[x, y]` in mm (document coordinates, transform applied).
    pub points: Vec<[f64; 2]>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GetObjectOutput {
    pub doc_id: String,
    pub revision: u64,
    pub object: ObjectInfo,
    /// Simplified polylines; only with detail full.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Vec<GeometryPath>>,
    /// `true` if geometry was cut at max_points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

fn brief(o: &ObjectInfo) -> String {
    format!(
        "{} {} layer '{}' {} {}{}",
        o.id,
        o.kind,
        o.layer,
        o.bbox_mm
            .map_or_else(|| "no geometry".to_string(), |b| fmt_bbox(&b)),
        match o.closed {
            Some(true) => "closed",
            Some(false) => "OPEN",
            None => "",
        },
        o.text
            .as_ref()
            .map_or(String::new(), |t| format!(" text \"{t}\""))
    )
}

fn overlaps(b: &BBox, r: &[f64; 4]) -> bool {
    b[2] >= r[0] && b[0] <= r[2] && b[3] >= r[1] && b[1] <= r[3]
}

fn filter_objects(doc: &Document, input: &ListObjectsInput) -> ToolResult<Vec<usize>> {
    let layer = match &input.layer {
        Some(l) => Some(find_layer(doc, l)?),
        None => None,
    };
    if let Some(r) = &input.region_mm
        && (r.iter().any(|v| !v.is_finite()) || r[2] < r[0] || r[3] < r[1])
    {
        fail!("region_mm must be [x_min, y_min, x_max, y_max] with max above min.");
    }
    Ok(doc
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| layer.is_none_or(|c| o.layer == c))
        .filter(|(_, o)| {
            input.kind.is_none_or(|k| {
                matches!(
                    (&o.kind, k),
                    (ObjectKind::Vector(_), KindFilter::Vector)
                        | (ObjectKind::Text(_), KindFilter::Text)
                        | (ObjectKind::Image(_), KindFilter::Image)
                )
            })
        })
        .filter(|(_, o)| match (&input.region_mm, o.bounds()) {
            (None, _) => true,
            (Some(r), Some(b)) => overlaps(&crate::describe::bbox_of(&b), r),
            (Some(_), None) => false,
        })
        .map(|(i, _)| i)
        .collect())
}

#[tool_router(router = objects_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_list_objects",
        description = "List the objects of a document, paginated (offset, limit up to 200), with id, kind, layer, \
bounding box in mm, whether the contours are closed, and node counts. Filter by layer, kind (vector, text, image) \
or a region in mm.",
        input_schema = schema_of::<ListObjectsInput>(),
        output_schema = schema_of::<ListObjectsOutput>(),
        annotations(
            title = "List objects",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_objects(
        &self,
        Parameters(input): Parameters<ListObjectsInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            let limit = input.limit.unwrap_or(DEFAULT_LIMIT);
            if limit == 0 || limit > MAX_LIMIT {
                fail!("limit must be between 1 and {MAX_LIMIT} (got {limit}).");
            }
            let offset = input.offset.unwrap_or(0);
            let matches = filter_objects(&d.doc, &input)?;
            let total = matches.len();
            let page: Vec<ObjectInfo> = matches
                .iter()
                .skip(offset)
                .take(limit)
                .map(|i| object_info(&d.doc, &d.doc.objects[*i]))
                .collect();
            let next = (offset + page.len() < total).then_some(offset + page.len());
            let out = ListObjectsOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                total,
                offset,
                objects: page,
                next_offset: next,
            };
            let mut text = format!(
                "{} rev {}: {} matching object(s), showing {} from offset {}.",
                out.doc_id,
                out.revision,
                total,
                out.objects.len(),
                offset
            );
            for o in &out.objects {
                text.push_str("\n- ");
                text.push_str(&brief(o));
            }
            if let Some(n) = next {
                text.push_str(&format!("\nMore: call again with offset {n}."));
            }
            reply(text, &out)
        }))
    }

    #[tool(
        name = "tlaku_get_object",
        description = "Details of one object: bounding box in mm, closed or open contours, contour and node counts, \
group, text. With detail \"full\" it also returns the geometry as simplified polylines in document coordinates \
(tolerance_mm and max_points control the size).",
        input_schema = schema_of::<GetObjectInput>(),
        output_schema = schema_of::<GetObjectOutput>(),
        annotations(
            title = "Get one object",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_object(
        &self,
        Parameters(input): Parameters<GetObjectInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            let Some(obj) = d.doc.object(&input.id) else {
                let sample: Vec<&str> = d
                    .doc
                    .objects
                    .iter()
                    .take(12)
                    .map(|o| o.id.as_str())
                    .collect();
                fail!(
                    "No object with id '{}'. {}",
                    input.id,
                    if sample.is_empty() {
                        "The document has no objects.".to_string()
                    } else {
                        format!(
                            "Existing ids (first 12): {}. Use tlaku_list_objects for all.",
                            sample.join(", ")
                        )
                    }
                );
            };
            let info = object_info(&d.doc, obj);
            let full = input.detail.unwrap_or_default() == Detail::Full;
            let (geometry, truncated) = if full {
                let tol = input.tolerance_mm.unwrap_or(0.1);
                if !tol.is_finite() || !(0.01..=5.0).contains(&tol) {
                    fail!("tolerance_mm must be between 0.01 and 5 (got {tol}).");
                }
                let max = input.max_points.unwrap_or(400);
                if max == 0 || max > 2000 {
                    fail!("max_points must be between 1 and 2000 (got {max}).");
                }
                let mut budget = max;
                let mut out = Vec::new();
                let mut cut = false;
                for p in obj.polylines_with(tol) {
                    if budget == 0 {
                        cut = true;
                        break;
                    }
                    let take = p.points.len().min(budget);
                    if take < p.points.len() {
                        cut = true;
                    }
                    budget -= take;
                    out.push(GeometryPath {
                        closed: p.closed && take == p.points.len(),
                        points: p
                            .points
                            .iter()
                            .take(take)
                            .map(|q| [r3(q.x), r3(q.y)])
                            .collect(),
                    });
                }
                (Some(out), Some(cut))
            } else {
                (None, None)
            };
            let out = GetObjectOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                object: info,
                geometry,
                truncated,
            };
            let mut text = format!(
                "{} rev {}: {}",
                out.doc_id,
                out.revision,
                brief(&out.object)
            );
            text.push_str(&format!(
                "; {} contour(s), {} node(s){}",
                out.object.contours,
                out.object.nodes,
                out.object
                    .group
                    .as_ref()
                    .map_or(String::new(), |g| format!(", group '{g}'"))
            ));
            if let Some(g) = &out.geometry {
                let pts: usize = g.iter().map(|p| p.points.len()).sum();
                text.push_str(&format!(
                    ". Geometry: {} polyline(s), {pts} point(s){}: {}",
                    g.len(),
                    if out.truncated == Some(true) {
                        " (truncated)"
                    } else {
                        ""
                    },
                    serde_json::to_string(g).unwrap_or_default()
                ));
            }
            reply(text, &out)
        }))
    }
}
