//! Generadores de piezas (`tlaku-parts`): cajas, bandejas, bisagras, engranajes, uniones.

use super::{Detail, finish, reply};
use crate::describe::{BBox, bbox_of, doc_bbox, r3};
use crate::error::ToolError;
use crate::fail;
use crate::layers::{LayerRef, resolve_layer};
use crate::ops::new_object;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tlaku_core::bezpath::BezPath;
use tlaku_core::{Point, Polyline};
use tlaku_doc::{GeneratorRecord, ObjectKind, VectorObject};
use tlaku_parts::registry::{ParamKind, ParamSpec};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListGeneratorsInput {
    /// Only this generator (for example `box`). Default: all.
    pub generator: Option<String>,
    /// `concise` (default): ids with parameter names and default values. `full`: every parameter
    /// with its type, unit, range, options and when it applies. A single generator is always
    /// described in full.
    pub detail: Option<Detail>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ParamDoc {
    pub key: String,
    /// `length` (mm), `number`, `int`, `bool`, `text` or `choice`.
    pub kind: String,
    /// `mm` for lengths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Allowed values for `choice`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    /// Form section the parameter belongs to.
    pub section: String,
    /// The parameter only applies when another one has one of these values, e.g. `joint in [fingers]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_when: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GeneratorDoc {
    pub id: String,
    /// Default value of every parameter (missing parameters in generate_part take these).
    #[schemars(with = "Map<String, Value>")]
    pub defaults: Value,
    /// Parameter names, in form order.
    pub param_keys: Vec<String>,
    /// Detailed parameter list (single generator or detail full).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Vec<ParamDoc>>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListGeneratorsOutput {
    pub generators: Vec<GeneratorDoc>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeneratePartInput {
    pub doc_id: String,
    /// Generator id from tlaku_list_part_generators (`box`, `tray`, `hinge`, `gears`, ...).
    pub generator: String,
    /// Parameters as listed by tlaku_list_part_generators; omitted ones take their defaults and
    /// unknown names are rejected. Lengths are mm.
    #[schemars(with = "Option<Map<String, Value>>")]
    pub params: Option<Value>,
    /// Id of the group that holds the generated objects (default `<generator>_1`...). The objects
    /// are called `<id>-<part>` and `<id>-<part>-label`.
    pub id: Option<String>,
    /// Bottom-left corner `[x, y]` mm of the whole set. Default: the origin in an empty document,
    /// otherwise just above everything that is already there.
    pub at: Option<[f64; 2]>,
    /// Layer for the cut outlines (name, `#rrggbb`, index; created if missing). Default: first layer.
    pub cut_layer: Option<LayerRef>,
    /// Layer for the engraved labels. Default: the second layer if the document has one; otherwise
    /// the labels are left out.
    pub engrave_layer: Option<LayerRef>,
    /// Wrap the parts into rows no wider than this many mm. Default: one row per generator's own layout.
    pub max_width_mm: Option<f64>,
    /// Gap between parts in mm (default 5).
    pub gap_mm: Option<f64>,
    pub base_revision: Option<u64>,
    /// Short description for tlaku_undo.
    pub label: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PartSummary {
    pub key: String,
    pub name: String,
    /// `[x_min, y_min, x_max, y_max]` mm in the document.
    pub bbox_mm: BBox,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GeneratePartOutput {
    pub doc_id: String,
    pub revision: u64,
    pub generator: String,
    /// Group id of the generated objects.
    pub group: String,
    pub created: Vec<String>,
    pub parts: Vec<PartSummary>,
    /// Box of the whole set, mm.
    pub bbox_mm: BBox,
    /// Parameters actually used (defaults included).
    #[schemars(with = "Map<String, Value>")]
    pub params: Value,
    pub warnings: Vec<String>,
}

fn param_doc(p: &ParamSpec) -> ParamDoc {
    let mut d = ParamDoc {
        key: p.key.clone(),
        kind: String::new(),
        unit: None,
        min: None,
        max: None,
        options: None,
        section: p.section.clone(),
        only_when: p
            .when
            .as_ref()
            .map(|w| format!("{} in [{}]", w.key, w.any_of.join(", "))),
    };
    match &p.kind {
        ParamKind::Length { min, max, .. } => {
            d.kind = "length".into();
            d.unit = Some("mm".into());
            d.min = Some(*min);
            d.max = Some(*max);
        }
        ParamKind::Number { min, max, .. } => {
            d.kind = "number".into();
            d.min = Some(*min);
            d.max = Some(*max);
        }
        ParamKind::Int { min, max, .. } => {
            d.kind = "int".into();
            d.min = Some(f64::from(*min));
            d.max = Some(f64::from(*max));
        }
        ParamKind::Bool { .. } => d.kind = "bool".into(),
        ParamKind::Text { .. } => d.kind = "text".into(),
        ParamKind::Choice { options, .. } => {
            d.kind = "choice".into();
            d.options = Some(options.clone());
        }
    }
    d
}

fn param_line(p: &ParamDoc, defaults: &Value) -> String {
    let default = defaults
        .get(&p.key)
        .map_or(String::new(), |v| format!(" = {v}"));
    let range = match (p.min, p.max) {
        (Some(a), Some(b)) => format!(" [{a}..{b}]"),
        _ => String::new(),
    };
    let opts = p
        .options
        .as_ref()
        .map_or(String::new(), |o| format!(" one of {}", o.join("|")));
    let when = p
        .only_when
        .as_ref()
        .map_or(String::new(), |w| format!(" (when {w})"));
    format!(
        "{}{default}: {}{}{range}{opts}{when}",
        p.key,
        p.kind,
        p.unit.as_ref().map_or(String::new(), |u| format!(" {u}"))
    )
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn ids_taken(doc: &tlaku_doc::Document, id: &str) -> bool {
    doc.objects
        .iter()
        .any(|o| o.id == id || o.group.as_deref() == Some(id))
}

#[tool_router(router = parts_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_list_part_generators",
        description = "List the parametric part generators (finger-jointed boxes, trays, flexible hinges, gears, \
joints, fit tests) with their parameter names, types, ranges (mm) and defaults. Ask for one generator to get \
every parameter in detail. Use the names in tlaku_generate_part.",
        input_schema = schema_of::<ListGeneratorsInput>(),
        output_schema = schema_of::<ListGeneratorsOutput>(),
        annotations(
            title = "List part generators",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_part_generators(
        &self,
        Parameters(input): Parameters<ListGeneratorsInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish((|| {
            let all = tlaku_parts::list();
            let selected: Vec<_> = match &input.generator {
                Some(g) => {
                    let found: Vec<_> = all.iter().filter(|i| i.id == *g).collect();
                    if found.is_empty() {
                        fail!(
                            "Unknown generator '{g}'. Available: {}.",
                            all.iter()
                                .map(|i| i.id.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                    found
                }
                None => all.iter().collect(),
            };
            let full =
                input.generator.is_some() || input.detail.unwrap_or_default() == Detail::Full;
            let generators: Vec<GeneratorDoc> = selected
                .iter()
                .map(|i| GeneratorDoc {
                    id: i.id.clone(),
                    defaults: i.defaults.clone(),
                    param_keys: i.params.iter().map(|p| p.key.clone()).collect(),
                    params: full.then(|| i.params.iter().map(param_doc).collect()),
                })
                .collect();
            let mut text = format!("{} generator(s):", generators.len());
            for g in &generators {
                match &g.params {
                    Some(ps) => {
                        text.push_str(&format!("\n{}:", g.id));
                        for p in ps {
                            text.push_str(&format!("\n  - {}", param_line(p, &g.defaults)));
                        }
                    }
                    None => {
                        text.push_str(&format!("\n- {}: {}", g.id, g.param_keys.join(", ")));
                    }
                }
            }
            if !full {
                text.push_str("\nAsk for one generator to see types, ranges and defaults.");
            }
            reply(text, &ListGeneratorsOutput { generators })
        })())
    }

    #[tool(
        name = "tlaku_generate_part",
        description = "Generate a set of parts (for example a finger-jointed box with its panels) and insert them \
in the document as one group: cut outlines in the cut layer and part labels in the engrave layer. One undoable \
batch; the reply lists the parts with their boxes in mm. Parameters not given take their defaults; invalid ones are \
rejected with the parameter name and the allowed range. Use tlaku_list_part_generators first.",
        input_schema = schema_of::<GeneratePartInput>(),
        output_schema = schema_of::<GeneratePartOutput>(),
        annotations(
            title = "Generate parametric parts",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn generate_part(
        &self,
        Parameters(input): Parameters<GeneratePartInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.edit_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            let all = tlaku_parts::list();
            let Some(info) = all.iter().find(|i| i.id == input.generator) else {
                fail!(
                    "Unknown generator '{}'. Available: {}.",
                    input.generator,
                    all.iter().map(|i| i.id.as_str()).collect::<Vec<_>>().join(", ")
                );
            };
            // Parámetros: los de fábrica con los del agente encima.
            let mut params = info.defaults.clone();
            match &input.params {
                None | Some(Value::Null) => {}
                Some(Value::Object(given)) => {
                    let valid: Vec<&str> = info.params.iter().map(|p| p.key.as_str()).collect();
                    let unknown: Vec<&str> = given
                        .keys()
                        .map(String::as_str)
                        .filter(|k| !valid.contains(k))
                        .collect();
                    if !unknown.is_empty() {
                        fail!(
                            "Unknown parameter(s) for '{}': {}. Valid parameters: {}.",
                            input.generator,
                            unknown.join(", "),
                            valid.join(", ")
                        );
                    }
                    if let Some(map) = params.as_object_mut() {
                        for (k, v) in given {
                            map.insert(k.clone(), v.clone());
                        }
                    }
                }
                Some(_) => fail!("params must be an object like {{\"width_mm\": 100}}."),
            }
            if let Some(w) = input.max_width_mm
                && (!w.is_finite() || w <= 0.0)
            {
                fail!("max_width_mm must be above 0.");
            }
            let gap = input.gap_mm.unwrap_or(5.0);
            let result = tlaku_parts::generate(&input.generator, &params, input.max_width_mm, gap)?;
            if let Some(e) = result.error {
                return Err(ToolError::new(match e.field {
                    Some(f) => format!(
                        "Invalid parameter '{f}': {}. See tlaku_list_part_generators for its range.",
                        e.message
                    ),
                    None => format!("{} See tlaku_list_part_generators for the parameters.", e.message),
                }));
            }

            let mut doc = d.doc.clone();
            let cut_color = match &input.cut_layer {
                Some(l) => resolve_layer(&mut doc, l, true)?,
                None => crate::layers::default_layer(&mut doc),
            };
            let engrave_color = match &input.engrave_layer {
                Some(l) => Some(resolve_layer(&mut doc, l, true)?),
                None => doc.layers.get(1).map(|l| l.color),
            };
            let at = match input.at {
                Some(a) if a.iter().all(|v| v.is_finite()) => a,
                Some(_) => fail!("at must be two finite numbers [x, y] in mm."),
                None => match doc.bounds() {
                    Some(b) => [b.min.x, b.max.y + 10.0],
                    None => [0.0, 0.0],
                },
            };
            let group = match &input.id {
                Some(id) => {
                    crate::ops::check_id(id)?;
                    if ids_taken(&doc, id) {
                        fail!("The id '{id}' is already used by an object or group. Choose another or omit id.");
                    }
                    id.clone()
                }
                None => {
                    let mut n = 1;
                    loop {
                        let g = format!("{}_{n}", input.generator);
                        if !ids_taken(&doc, &g) {
                            break g;
                        }
                        n += 1;
                    }
                }
            };

            let to_path = |paths: &[tlaku_parts::registry::PathDto]| -> Vec<BezPath> {
                paths
                    .iter()
                    .map(|p| {
                        BezPath::from(&Polyline {
                            points: p
                                .points
                                .iter()
                                .map(|q| Point::new(q[0] + at[0], q[1] + at[1]))
                                .collect(),
                            closed: p.closed,
                        })
                    })
                    .collect()
            };
            let mut created = Vec::new();
            let mut parts = Vec::new();
            let mut warnings = result.warnings.clone();
            let mut skipped_labels = false;
            for part in &result.parts {
                let key = sanitize(&part.key);
                let mut part_box: Option<tlaku_core::Bounds> = None;
                let mut add = |doc: &mut tlaku_doc::Document,
                               id: String,
                               color: tlaku_core::Rgb,
                               paths: Vec<BezPath>| {
                    let mut obj = new_object(
                        id.clone(),
                        color,
                        ObjectKind::Vector(VectorObject::new(paths)),
                    );
                    obj.group = Some(group.clone());
                    if let Some(b) = obj.bounds() {
                        part_box = Some(part_box.map_or(b, |a| tlaku_doc::union(a, b)));
                    }
                    doc.objects.push(obj);
                    id
                };
                if !part.cuts.is_empty() {
                    created.push(add(&mut doc, format!("{group}-{key}"), cut_color, to_path(&part.cuts)));
                }
                if !part.engraves.is_empty() {
                    match engrave_color {
                        Some(c) => created.push(add(
                            &mut doc,
                            format!("{group}-{key}-label"),
                            c,
                            to_path(&part.engraves),
                        )),
                        None => skipped_labels = true,
                    }
                }
                if let Some(b) = part_box {
                    parts.push(PartSummary {
                        key: part.key.clone(),
                        name: part.name.clone(),
                        bbox_mm: bbox_of(&b),
                    });
                }
            }
            if skipped_labels {
                warnings.push(
                    "Part labels were left out because the document has no second layer; pass engrave_layer to include them."
                        .to_string(),
                );
            }
            if created.is_empty() {
                fail!("The generator produced no geometry with these parameters.");
            }
            doc.generators.push(GeneratorRecord {
                group: group.clone(),
                generator: input.generator.clone(),
                params: params.clone(),
                cut_layer: cut_color.to_string(),
                engrave_layer: engrave_color.map(|c| c.to_string()),
            });
            let bbox = doc
                .objects
                .iter()
                .filter(|o| o.group.as_deref() == Some(group.as_str()))
                .filter_map(|o| o.bounds())
                .reduce(tlaku_doc::union)
                .map(|b| bbox_of(&b))
                .unwrap_or([0.0; 4]);
            let label = input
                .label
                .clone()
                .unwrap_or_else(|| format!("Agent: generate {} {group}", input.generator));
            d.commit(doc, &label);
            let out = GeneratePartOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                generator: input.generator.clone(),
                group: group.clone(),
                created,
                parts,
                bbox_mm: bbox,
                params,
                warnings,
            };
            let mut text = format!(
                "Generated '{}' as group '{group}' on {} (now rev {}): {} object(s), box [{}, {}, {}, {}] = {} x {} mm. Document box: {}.",
                out.generator,
                out.doc_id,
                out.revision,
                out.created.len(),
                bbox[0],
                bbox[1],
                bbox[2],
                bbox[3],
                r3(bbox[2] - bbox[0]),
                r3(bbox[3] - bbox[1]),
                doc_bbox(&d.doc).map_or("empty".to_string(), |b| format!("{b:?}"))
            );
            for p in &out.parts {
                text.push_str(&format!(
                    "\n- {} ({}): [{}, {}, {}, {}]",
                    p.key, p.name, p.bbox_mm[0], p.bbox_mm[1], p.bbox_mm[2], p.bbox_mm[3]
                ));
            }
            for w in &out.warnings {
                text.push_str(&format!("\nWarning: {w}"));
            }
            reply(text, &out)
        }).await)
    }
}
