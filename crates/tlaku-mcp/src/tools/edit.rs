//! Editar: lotes atómicos de operaciones y ajustes de capa.

use super::{finish, reply};
use crate::describe::{BBox, LayerInfo, doc_bbox, kind_name, layer_infos, layer_name, r3};
use crate::fail;
use crate::layers::{ImageArgs, LayerRef, ModeArg, find_layer, resolve_layer};
use crate::ops::{self, Batch, MAX_IDS, Op, compact_ids, id_range};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tlaku_doc::Document;

/// Objetos que se detallan en la respuesta de un lote (con `full_ids`, [`MAX_LISTED_FULL`]).
const MAX_LISTED: usize = MAX_IDS;
const MAX_LISTED_FULL: usize = 200;
/// Notas por operación que se muestran completas; el resto se resume en una línea.
const MAX_NOTES: usize = 8;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyInput {
    /// Document id from tlaku_open_document.
    pub doc_id: String,
    /// Operations, applied in order as ONE atomic batch: if any fails nothing changes. Later
    /// operations can use the ids created by earlier ones. At most 200 per batch.
    #[schemars(with = "Vec<Op>")]
    pub ops: Vec<Value>,
    /// Revision you based the batch on (from tlaku_doc_info or a previous reply). If the document
    /// moved on since then, the call fails with a conflict that lists what changed.
    pub base_revision: Option<u64>,
    /// Compute and report the result without changing the document. Default false.
    pub dry_run: Option<bool>,
    /// Short description of the batch (used by tlaku_undo and the change history).
    pub label: Option<String>,
    /// List every id. Default false: lists over 20 show the first 20 (rest counted in `more`).
    pub full_ids: Option<bool>,
}

/// Cuántos ids de cada lista no se listan (solo las listas largas).
#[derive(Debug, Default, Clone, Serialize, JsonSchema)]
pub struct MoreIds {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<usize>,
}

impl MoreIds {
    fn new(created: usize, changed: usize, deleted: usize) -> Option<Self> {
        let m = Self {
            created: (created > 0).then_some(created),
            changed: (changed > 0).then_some(changed),
            deleted: (deleted > 0).then_some(deleted),
        };
        (m.created.is_some() || m.changed.is_some() || m.deleted.is_some()).then_some(m)
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OpResult {
    /// Position of the operation in the batch (0-based).
    pub index: usize,
    pub op: String,
    pub created: Vec<String>,
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<MoreIds>,
    /// Warnings and useful details for this operation.
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TouchedObject {
    pub id: String,
    pub kind: String,
    pub layer: String,
    /// `[x_min, y_min, x_max, y_max]` in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ApplyOutput {
    pub doc_id: String,
    /// Revision of the document after the call (unchanged for dry_run or an empty batch).
    pub revision: u64,
    /// `true` if the document changed; `false` for dry_run or when nothing changed.
    pub applied: bool,
    pub dry_run: bool,
    pub label: String,
    pub results: Vec<OpResult>,
    /// Ids created by the whole batch.
    pub created: Vec<String>,
    /// Ids modified by the whole batch (that still exist).
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
    /// Ids not listed above (lists over 20 show only the first 20; see full_ids).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<MoreIds>,
    /// First .. last id and total of each long list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<String>,
    /// Boxes of the created and changed objects (first 20).
    pub objects: Vec<TouchedObject>,
    pub object_count: usize,
    /// Bounding box of the whole document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLayerInput {
    pub doc_id: String,
    /// Layer to change: name, `#rrggbb` color or index. If it does not exist it is created
    /// (unless create_if_missing is false).
    pub layer: LayerRef,
    /// Create the layer if it does not exist. Default true.
    pub create_if_missing: Option<bool>,
    /// New name for the layer.
    pub name: Option<String>,
    /// `line` follows contours, `fill` hatches closed shapes, `image` engraves rasters.
    pub mode: Option<ModeArg>,
    /// Speed in mm/min (1 to 1000000).
    pub speed_mm_min: Option<f64>,
    /// Power as a percentage of the laser's maximum, 0 to 100.
    pub power_pct: Option<f64>,
    /// Number of passes, 1 to 1000.
    pub passes: Option<u32>,
    /// Raster engraving settings (dither mode, brightness, contrast, gamma, ...). Used by `image` layers.
    pub image: Option<ImageArgs>,
    pub base_revision: Option<u64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SetLayerOutput {
    pub doc_id: String,
    pub revision: u64,
    pub layer: LayerInfo,
    /// The layer did not exist and was created.
    pub created: bool,
    /// Names of the settings that changed.
    pub changed: Vec<String>,
}

fn dedupe(v: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|s| seen.insert(s.clone()));
}

/// Los ids de una lista para el texto de la respuesta; `more` son los que el servidor ya dejó fuera.
fn list(v: &[String], more: Option<usize>) -> String {
    let more = more.unwrap_or(0);
    if v.is_empty() {
        "-".to_string()
    } else if v.len() > 12 || more > 0 {
        format!(
            "{} … (+{} more)",
            v[..v.len().min(12)].join(", "),
            v.len().saturating_sub(12) + more
        )
    } else {
        v.join(", ")
    }
}

pub(crate) fn touched(doc: &Document, ids: &[String]) -> Vec<TouchedObject> {
    touched_up_to(doc, ids, 40)
}

fn touched_up_to(doc: &Document, ids: &[String], max: usize) -> Vec<TouchedObject> {
    ids.iter()
        .filter_map(|id| doc.object(id))
        .take(max)
        .map(|o| TouchedObject {
            id: o.id.clone(),
            kind: kind_name(o).to_string(),
            layer: layer_name(doc, o.layer),
            bbox_mm: o.bounds().map(|b| crate::describe::bbox_of(&b)),
        })
        .collect()
}

#[tool_router(router = edit_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_apply_ops",
        description = "Edit a document with an ATOMIC batch of operations: all are applied or none (an invalid one \
leaves the document untouched and the error names the failing op by index). Operations (field `op`): add_shape \
(rect, rounded_rect, circle, ellipse, polygon, path from SVG path data), add_text, import_svg (SVG markup or an \
allowed file), transform (move, scale, rotate, mirror, fit_into), boolean (union, difference, intersection, xor), \
offset, morph, close, delete, duplicate, set_layer, rename, group, ungroup. Ids are readable names you choose or the server generates; later \
operations in the same batch can use them, a group id (or `prefix_*`) selects many objects. Pass base_revision to detect \
concurrent changes, dry_run to preview, label to name the batch for undo. The reply gives the new revision, ids \
created/changed and their bounding boxes in mm. Units mm, origin bottom-left, Y up, rotation counter-clockwise.",
        input_schema = schema_of::<ApplyInput>(),
        output_schema = schema_of::<ApplyOutput>(),
        annotations(
            title = "Apply a batch of edits",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn apply_ops(
        &self,
        Parameters(input): Parameters<ApplyInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(
            self.edit_doc(&input.doc_id, |d| {
                d.check_base(input.base_revision)?;
                let parsed = ops::parse_ops(&input.ops)?;
                let mut batch = Batch::new(d.doc.clone(), &self.shared.allowed);
                let run = batch.run(&parsed)?;
                let new_doc = batch.doc;

                let full = input.full_ids.unwrap_or(false);
                let mut results = Vec::new();
                let (mut created, mut changed, mut deleted, mut warnings) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for (i, (name, fx)) in run.into_iter().enumerate() {
                    created.extend(fx.created.iter().cloned());
                    changed.extend(fx.changed.iter().cloned());
                    deleted.extend(fx.deleted.iter().cloned());
                    let mut notes = fx.notes;
                    if !full && notes.len() > MAX_NOTES {
                        let extra = notes.len() - MAX_NOTES;
                        notes.truncate(MAX_NOTES);
                        notes.push(format!(
                            "... and {extra} more note(s) like these (full_ids: true shows all)."
                        ));
                    }
                    warnings.extend(notes.iter().map(|n| format!("ops[{i}]: {n}")));
                    let (created_l, created_m) = compact_ids(fx.created, full);
                    let (changed_l, changed_m) = compact_ids(fx.changed, full);
                    let (deleted_l, deleted_m) = compact_ids(fx.deleted, full);
                    results.push(OpResult {
                        index: i,
                        op: name.to_string(),
                        created: created_l,
                        changed: changed_l,
                        deleted: deleted_l,
                        more: MoreIds::new(created_m, changed_m, deleted_m),
                        notes,
                    });
                }
                dedupe(&mut created);
                dedupe(&mut changed);
                dedupe(&mut deleted);
                // Un objeto creado y borrado dentro del mismo lote no existe al final.
                created.retain(|id| new_doc.object(id).is_some());
                changed.retain(|id| !created.contains(id) && new_doc.object(id).is_some());
                let net_deleted: Vec<String> = deleted
                    .iter()
                    .filter(|id| new_doc.object(id).is_none() && d.doc.object(id).is_some())
                    .cloned()
                    .collect();
                let dry = input.dry_run.unwrap_or(false);
                let nothing = created.is_empty()
                    && changed.is_empty()
                    && net_deleted.is_empty()
                    && new_doc.layers.len() == d.doc.layers.len();
                let label = input.label.clone().unwrap_or_else(|| {
                    let names: Vec<&str> = parsed.iter().map(Op::name).collect();
                    let mut l = format!("Agent: {}", names.join(", "));
                    l.truncate(80);
                    l
                });
                let mut touched_ids = created.clone();
                touched_ids.extend(changed.iter().cloned());
                let out_objects = touched_up_to(
                    &new_doc,
                    &touched_ids,
                    if full { MAX_LISTED_FULL } else { MAX_LISTED },
                );
                let object_count = new_doc.objects.len();
                let bbox = doc_bbox(&new_doc);
                let applied = !dry && !nothing;
                if applied {
                    d.commit(new_doc, &label);
                }
                let mut ranges = Vec::new();
                if !full {
                    for (name, ids) in [
                        ("created", &created),
                        ("changed", &changed),
                        ("deleted", &net_deleted),
                    ] {
                        if let Some(r) = id_range(ids) {
                            ranges.push(format!("{name}: {r}"));
                        }
                    }
                }
                let (created, cm) = compact_ids(created, full);
                let (changed, chm) = compact_ids(changed, full);
                let (net_deleted, dm) = compact_ids(net_deleted, full);
                let out = ApplyOutput {
                    doc_id: d.id.clone(),
                    revision: d.revision,
                    applied,
                    dry_run: dry,
                    label: label.clone(),
                    results,
                    created,
                    changed,
                    deleted: net_deleted,
                    more: MoreIds::new(cm, chm, dm),
                    ranges,
                    objects: out_objects,
                    object_count,
                    bbox_mm: bbox,
                    warnings,
                };
                let head = if dry {
                    format!("Dry run on {} (rev {} unchanged)", out.doc_id, out.revision)
                } else if nothing {
                    format!("No changes to {} (rev {})", out.doc_id, out.revision)
                } else {
                    format!(
                        "Applied '{label}' to {}: now rev {}",
                        out.doc_id, out.revision
                    )
                };
                let mut text = format!(
                    "{head}. created: {}; changed: {}; deleted: {}; {} object(s) in total.",
                    list(&out.created, out.more.as_ref().and_then(|m| m.created)),
                    list(&out.changed, out.more.as_ref().and_then(|m| m.changed)),
                    list(&out.deleted, out.more.as_ref().and_then(|m| m.deleted)),
                    out.object_count
                );
                for r in &out.ranges {
                    text.push_str(&format!("\n{r}"));
                }
                for o in &out.objects {
                    if let Some(b) = o.bbox_mm {
                        text.push_str(&format!(
                            "\n- {} ({}, layer '{}'): [{}, {}, {}, {}] = {} x {} mm",
                            o.id,
                            o.kind,
                            o.layer,
                            b[0],
                            b[1],
                            b[2],
                            b[3],
                            r3(b[2] - b[0]),
                            r3(b[3] - b[1])
                        ));
                    }
                }
                if let Some(b) = out.bbox_mm {
                    text.push_str(&format!(
                        "\nDocument box: [{}, {}, {}, {}] mm.",
                        b[0], b[1], b[2], b[3]
                    ));
                }
                for w in &out.warnings {
                    text.push_str(&format!("\nWarning: {w}"));
                }
                reply(text, &out)
            })
            .await,
        )
    }

    #[tool(
        name = "tlaku_set_layer",
        description = "Create or change a layer: name, mode (line, fill, image), speed in mm/min and power in percent \
(0-100); `image` holds the raster engraving settings (dither mode, brightness, contrast, gamma, ...) for photos. \
These are design settings stored in the document; nothing is sent to any machine. Ranges are validated. \
With no setting given it just returns the layer. Undoable with tlaku_undo.",
        input_schema = schema_of::<SetLayerInput>(),
        output_schema = schema_of::<SetLayerOutput>(),
        annotations(
            title = "Set layer settings",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_layer(
        &self,
        Parameters(input): Parameters<SetLayerInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.edit_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            if let Some(p) = input.power_pct
                && (!p.is_finite() || !(0.0..=100.0).contains(&p))
            {
                fail!("power_pct must be between 0 and 100 (percent of the laser's maximum power); got {p}.");
            }
            if let Some(s) = input.speed_mm_min
                && (!s.is_finite() || !(1.0..=1_000_000.0).contains(&s))
            {
                fail!("speed_mm_min must be between 1 and 1000000 mm/min; got {s}.");
            }
            if let Some(n) = input.passes
                && !(1..=tlaku_pipeline::MAX_PASSES).contains(&n)
            {
                fail!("passes must be between 1 and {}; got {n}.", tlaku_pipeline::MAX_PASSES);
            }
            if let Some(img) = &input.image {
                img.validate()?;
            }
            let new_name = input.name.as_deref().map(str::trim);
            if let Some(n) = new_name
                && (n.is_empty() || n.chars().count() > 64)
            {
                fail!("name must be 1 to 64 characters.");
            }
            let create = input.create_if_missing.unwrap_or(true);
            let existed = find_layer(&d.doc, &input.layer).is_ok();
            let mut doc = d.doc.clone();
            let color = resolve_layer(&mut doc, &input.layer, create)?;
            if let Some(n) = new_name
                && doc
                    .layers
                    .iter()
                    .any(|l| l.color != color && l.name.trim().to_lowercase() == n.to_lowercase())
            {
                fail!("Another layer is already named '{n}'. Choose a different name.");
            }
            let mut changed = Vec::new();
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| l.color == color)
                .expect("la capa se acaba de resolver");
            if let Some(n) = new_name
                && layer.name != n
            {
                layer.name = n.to_string();
                changed.push("name".to_string());
            }
            if let Some(m) = input.mode {
                let m = m.into();
                if layer.mode != m {
                    layer.mode = m;
                    changed.push("mode".to_string());
                }
            }
            if let Some(s) = input.speed_mm_min
                && layer.speed != s
            {
                layer.speed = s;
                changed.push("speed_mm_min".to_string());
            }
            if let Some(p) = input.power_pct
                && layer.power != p
            {
                layer.power = p;
                changed.push("power_pct".to_string());
            }
            if let Some(n) = input.passes
                && layer.passes != n
            {
                layer.passes = n;
                changed.push("passes".to_string());
            }
            if let Some(img) = &input.image {
                let before = changed.len();
                img.apply(layer, &mut changed);
                if changed.len() > before {
                    // Red de seguridad: los mismos chequeos que usa la salida de la capa.
                    if let Err(e) = tlaku_pipeline::resolve_image(layer) {
                        fail!("The image settings are not valid: {e}");
                    }
                }
            }
            let created = !existed;
            if created || !changed.is_empty() {
                let label = format!(
                    "Agent: set_layer {}",
                    input.name.clone().unwrap_or_else(|| color.to_string())
                );
                d.commit(doc, &label);
            }
            let info = layer_infos(&d.doc)
                .into_iter()
                .find(|l| l.color == color.to_string())
                .expect("la capa existe");
            let out = SetLayerOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                layer: info,
                created,
                changed,
            };
            let l = &out.layer;
            reply(
                format!(
                    "Layer {} '{}' {} on {} rev {}: {} {} mm/min {}% x{}{}",
                    l.index,
                    l.name,
                    l.color,
                    out.doc_id,
                    out.revision,
                    l.mode,
                    l.speed_mm_min,
                    l.power_pct,
                    l.passes,
                    if out.created {
                        " (created)".to_string()
                    } else if out.changed.is_empty() {
                        " (unchanged)".to_string()
                    } else {
                        format!(" (changed: {})", out.changed.join(", "))
                    }
                ),
                &out,
            )
        }).await)
    }
}
