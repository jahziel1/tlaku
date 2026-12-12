//! Calidad: `tlaku_check_design` (¿se puede cortar?) y `tlaku_measure` (medidas y tiempo).

use super::{finish, reply, select};
use crate::describe::{BBox, bbox_of, layer_name, r3, size_of};
use crate::error::ToolError;
use crate::fail;
use crate::measure::{area_perimeter, min_distance};
use crate::quality::{CODES, CheckParams, FixOp, Issue, MAX_ISSUES, Severity, SheetLayout, check};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tlaku_core::{Point, Polyline};
use tlaku_doc::{DeviceProfile, Document, JobOptions, ObjectKind};

/// Un extremo de una distancia: su posición, sus trazos y el id si era un objeto.
type Endpoint = ([f64; 2], Vec<Polyline>, Option<String>);

/// Objetos que se detallan en una medición.
const MAX_MEASURED: usize = 50;

// ---------------------------------------------------------------------------------------------
// check_design
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    pub doc_id: String,
    /// Check only these object or group ids. Default: every visible object.
    pub ids: Option<Vec<String>>,
    /// Thickness of the material in mm. With it, pieces narrower than 1x the thickness and holes
    /// narrower than 1.5x are reported.
    pub material_thickness_mm: Option<f64>,
    /// Width of the cut in mm (typically 0.1 to 0.3); size checks account for it.
    pub kerf_mm: Option<f64>,
    /// Narrowest allowed part of a cut piece in mm (necks, thin strips, walls), measured on the
    /// real shape. Default: the material thickness, or twice the kerf; with none of them the
    /// check does not run.
    pub min_width_mm: Option<f64>,
    /// Issue codes you expect and want left out (for example `["shared_edge"]` for a puzzle whose
    /// pieces touch on purpose). They are counted in `limitations`, not reported.
    pub allow: Option<Vec<String>>,
    /// List every issue separately. Default false: three or more issues with the same code are
    /// merged into one entry with `count`, the first ids and, for shared edges, the total mm.
    pub expand: Option<bool>,
    /// `[width, height]` of the sheets laid out by tlaku_arrange, for a reopened document (while it
    /// stays open the layout is remembered). Sheet k is expected at x = k * (width + 20); each
    /// piece is checked against its sheet, not only the bed.
    pub sheet_mm: Option<[f64; 2]>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CheckOutput {
    pub doc_id: String,
    pub revision: u64,
    /// `true` when there are no errors (warnings and notes do not block).
    pub ok: bool,
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    pub objects_checked: usize,
    /// Layers whose geometry was checked.
    pub layers_checked: Vec<String>,
    /// Errors first, then warnings, then notes. At most 100. An entry with `count` merges that many
    /// issues of one code.
    pub issues: Vec<Issue>,
    /// `true` if there were more issues than the 100 returned.
    pub issues_truncated: bool,
    /// What this check cannot see or skipped.
    pub limitations: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// measure
// ---------------------------------------------------------------------------------------------

/// A point `[x, y]` in mm, or an object id (its box center).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Target {
    Point([f64; 2]),
    Object(String),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeasureInput {
    pub doc_id: String,
    /// Measure these object or group ids (each one and the whole set). Default, when `from` and
    /// `to` are not given: every visible object (at most 50 are listed).
    pub ids: Option<Vec<String>>,
    /// Start of a distance: a point `[x, y]` or an object id.
    pub from: Option<Target>,
    /// End of a distance: a point `[x, y]` or an object id.
    pub to: Option<Target>,
    /// Also estimate how long the whole document would take to run, using a generic machine
    /// profile (nothing is sent anywhere). Default true.
    pub estimate_time: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ObjectMeasure {
    pub id: String,
    pub kind: String,
    pub layer: String,
    /// `[x_min, y_min, x_max, y_max]` in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// `[width, height]` of the box in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[f64; 2]>,
    /// Center of the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_mm: Option<[f64; 2]>,
    /// Material area in mm2 (holes subtracted); absent if the object has no closed contour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    /// Total length of all its outlines in mm (the cut length).
    pub perimeter_mm: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TotalMeasure {
    pub objects: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[f64; 2]>,
    /// Material area of the whole set (holes of objects that sit inside others are subtracted).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    pub perimeter_mm: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DistanceMeasure {
    /// Where the distance starts and ends `[x, y]` mm (object ids use their box center).
    pub from_mm: [f64; 2],
    pub to_mm: [f64; 2],
    /// Straight distance between those two points.
    pub distance_mm: f64,
    pub dx_mm: f64,
    pub dy_mm: f64,
    /// Smallest gap between the outlines (0 if they touch or cross). Absent when neither end is an
    /// object, or the shapes are too complex to compare.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TimeEstimate {
    pub seconds: f64,
    /// For example `12 min 30 s`.
    pub text: String,
    /// What the estimate assumes.
    pub basis: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MeasureOutput {
    pub doc_id: String,
    pub revision: u64,
    pub objects: Vec<ObjectMeasure>,
    /// `true` if more than 50 objects matched and only the first 50 are listed.
    pub objects_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<TotalMeasure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<DistanceMeasure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<TimeEstimate>,
    /// Why something was left out, and caveats.
    pub notes: Vec<String>,
}

fn center_of(b: &BBox) -> [f64; 2] {
    [r3((b[0] + b[2]) / 2.0), r3((b[1] + b[3]) / 2.0)]
}

fn polys_of(doc: &Document, idx: &[usize]) -> Vec<Polyline> {
    idx.iter()
        .flat_map(|&i| doc.objects[i].polylines_with(0.02))
        .collect()
}

fn fmt_time(seconds: f64) -> String {
    let s = seconds.round().max(0.0) as u64;
    match (s / 3600, (s % 3600) / 60, s % 60) {
        (0, 0, sec) => format!("{sec} s"),
        (0, m, sec) => format!("{m} min {sec} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// Tiempo del documento entero con un perfil de máquina genérico. No toca ninguna máquina: solo
/// calcula la trayectoria. Se omiten las imágenes (leerían archivos) y los textos variables.
fn estimate(doc: &Document, bed: [f64; 2]) -> Result<TimeEstimate, String> {
    let mut d = doc.clone();
    let images = d
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Image(_)))
        .count();
    d.objects
        .retain(|o| !matches!(o.kind, ObjectKind::Image(_)));
    d.variable_text = Default::default();
    let device = DeviceProfile {
        bed,
        ..DeviceProfile::default()
    };
    let job = tlaku_pipeline::build(&d, &device, &JobOptions::default(), None)?;
    let seconds = job.preview.total_s;
    if !seconds.is_finite() {
        return Err("the estimate is not a finite number".to_string());
    }
    let mut basis = String::from(
        "Whole document, output layers only, on a generic diode-laser profile with default acceleration; \
real time depends on the machine and its settings",
    );
    if images > 0 {
        basis.push_str(&format!(
            "; {images} raster image(s) are not included in the estimate"
        ));
    }
    basis.push('.');
    Ok(TimeEstimate {
        seconds: r3(seconds),
        text: fmt_time(seconds),
        basis,
    })
}

#[tool_router(router = quality_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_check_design",
        description = "Can this design be cut? Reads the document (changes nothing) and reports issues with a severity \
(error, warning, info), the objects involved, where to look and how to fix it, often as a ready-to-send apply_ops \
operation in fix_op. Checks: open contours in cut layers (and whether `close` can seal them), duplicated or overlapping \
lines that would be cut twice, loose islands (the center of an 'O'), objects outside the bed, features smaller than \
the material allows (pass material_thickness_mm and kerf_mm), narrow necks and thin strips measured on the real shape \
(narrow_neck; the limit is min_width_mm, by default the material thickness) with where they are, tiny segments, and \
contours that cross themselves. Repeated issues of one code come merged (count, first ids); `allow` silences expected codes. `ok` is true when there are no errors. Run it before saving or exporting and fix errors \
until it is clean; the step after building or tracing a part, before tlaku_render_view and tlaku_compare_with_reference. \
See `limitations` in the reply for what it did not check.",
        input_schema = schema_of::<CheckInput>(),
        output_schema = schema_of::<CheckOutput>(),
        annotations(
            title = "Check that the design can be cut",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn check_design(
        &self,
        Parameters(input): Parameters<CheckInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            for (name, v) in [
                ("material_thickness_mm", input.material_thickness_mm),
                ("kerf_mm", input.kerf_mm),
                ("min_width_mm", input.min_width_mm),
            ] {
                if let Some(v) = v
                    && (!v.is_finite() || v <= 0.0 || v > 1000.0)
                {
                    fail!("{name} must be a number above 0 and at most 1000 mm (got {v}).");
                }
            }
            let only: Option<HashSet<usize>> = match &input.ids {
                Some(ids) => Some(select(&d.doc, ids)?.into_iter().collect()),
                None => None,
            };
            let allow = input.allow.clone().unwrap_or_default();
            if let Some(bad) = allow.iter().find(|a| !CODES.contains(&a.as_str())) {
                fail!(
                    "allow: unknown issue code '{bad}'. Known codes: {}.",
                    CODES.join(", ")
                );
            }
            let sheets = match input.sheet_mm {
                Some(s) => {
                    if !s
                        .iter()
                        .all(|v| v.is_finite() && *v > 0.0 && *v <= 100_000.0)
                    {
                        fail!("sheet_mm must be [width, height] in mm, both above 0 (got {s:?}).");
                    }
                    Some(SheetLayout {
                        size_mm: s,
                        count: d.sheets.filter(|l| l.size_mm == s).and_then(|l| l.count),
                    })
                }
                None => d.sheets,
            };
            let report = check(
                &d.doc,
                &CheckParams {
                    only: only.as_ref(),
                    bed_mm: d.bed_mm,
                    material_thickness_mm: input.material_thickness_mm,
                    kerf_mm: input.kerf_mm,
                    min_width_mm: input.min_width_mm,
                    sheets,
                    allow: &allow,
                    expand: input.expand.unwrap_or(false),
                },
            );
            // Un aviso agrupado cuenta por todos los que junta.
            let count = |s: Severity| {
                report
                    .issues
                    .iter()
                    .filter(|i| i.severity == s)
                    .map(|i| i.count.unwrap_or(1))
                    .sum::<usize>()
            };
            let (errors, warnings, infos) = (
                count(Severity::Error),
                count(Severity::Warning),
                count(Severity::Info),
            );
            let truncated = report.issues.len() > MAX_ISSUES;
            let mut issues = report.issues;
            issues.truncate(MAX_ISSUES);
            let out = CheckOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                ok: errors == 0,
                errors,
                warnings,
                infos,
                objects_checked: report.objects_checked,
                layers_checked: report.layers_checked,
                issues,
                issues_truncated: truncated,
                limitations: report.limitations,
            };
            let mut text = format!(
                "{} rev {}: {} — {} error(s), {} warning(s), {} note(s) over {} object(s).",
                out.doc_id,
                out.revision,
                if out.ok {
                    "OK to cut"
                } else {
                    "NOT ready to cut"
                },
                errors,
                warnings,
                infos,
                out.objects_checked
            );
            for i in &out.issues {
                text.push_str(&format!(
                    "\n- [{}] {}: {}",
                    match i.severity {
                        Severity::Error => "error",
                        Severity::Warning => "warning",
                        Severity::Info => "note",
                    },
                    i.code,
                    i.message
                ));
                if let Some(f) = &i.fix {
                    text.push_str(&format!(" Fix: {f}"));
                }
                if let Some(op) = &i.fix_op {
                    text.push_str(&format!(" Op: {}", fix_json(op)));
                }
            }
            if out.issues_truncated {
                text.push_str("\n(more issues than shown; fix these and run the check again)");
            }
            reply(text, &out)
        }))
    }

    #[tool(
        name = "tlaku_measure",
        description = "Measure the design (read only): for each object or group the bounding box, size, center, material \
area in mm2 (holes subtracted) and cut length in mm; totals for the whole set; and the distance between two points or \
objects (`from`, `to`: a point [x, y] or an object id) including the smallest gap between their outlines. Also estimates \
how long the document would take to run on a generic machine profile (estimate_time, default true); nothing is sent \
anywhere. Use it to verify real sizes, spacing between parts and whether pieces fit the material.",
        input_schema = schema_of::<MeasureInput>(),
        output_schema = schema_of::<MeasureOutput>(),
        annotations(
            title = "Measure sizes, areas and distances",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn measure(
        &self,
        Parameters(input): Parameters<MeasureInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            let doc = &d.doc;
            let mut notes: Vec<String> = Vec::new();
            let want_distance = input.from.is_some() || input.to.is_some();
            if input.from.is_some() != input.to.is_some() {
                fail!("Give both `from` and `to` to measure a distance.");
            }

            // Qué objetos se miden.
            let chosen: Vec<usize> = match &input.ids {
                Some(ids) => select(doc, ids)?,
                None if want_distance => Vec::new(),
                None => doc
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| !o.hidden)
                    .map(|(i, _)| i)
                    .collect(),
            };
            let truncated = chosen.len() > MAX_MEASURED;
            let measures: Vec<ObjectMeasure> = chosen
                .iter()
                .take(MAX_MEASURED)
                .map(|&i| {
                    let o = &doc.objects[i];
                    let polys = o.polylines_with(0.02);
                    let (perimeter, area) = area_perimeter(&polys);
                    let bbox = o.bounds().map(|b| bbox_of(&b));
                    ObjectMeasure {
                        id: o.id.clone(),
                        kind: crate::describe::kind_name(o).to_string(),
                        layer: layer_name(doc, o.layer),
                        bbox_mm: bbox,
                        size_mm: bbox.map(|b| size_of(&b)),
                        center_mm: bbox.map(|b| center_of(&b)),
                        area_mm2: area.map(r3),
                        perimeter_mm: r3(perimeter),
                    }
                })
                .collect();
            let total = if chosen.is_empty() {
                None
            } else {
                let polys = polys_of(doc, &chosen);
                let (perimeter, area) = area_perimeter(&polys);
                let bbox = chosen
                    .iter()
                    .filter_map(|&i| doc.objects[i].bounds())
                    .reduce(tlaku_doc::union)
                    .map(|b| bbox_of(&b));
                Some(TotalMeasure {
                    objects: chosen.len(),
                    bbox_mm: bbox,
                    size_mm: bbox.map(|b| size_of(&b)),
                    area_mm2: area.map(r3),
                    perimeter_mm: r3(perimeter),
                })
            };

            // Distancia entre dos puntos u objetos.
            let distance = match (&input.from, &input.to) {
                (Some(a), Some(b)) => {
                    let end = |t: &Target| -> Result<Endpoint, ToolError> {
                        match t {
                            Target::Point(p) => {
                                if !p[0].is_finite() || !p[1].is_finite() {
                                    fail!("A point must be two finite numbers [x, y] in mm.");
                                }
                                Ok((
                                    *p,
                                    vec![Polyline {
                                        points: vec![Point::new(p[0], p[1])],
                                        closed: false,
                                    }],
                                    None,
                                ))
                            }
                            Target::Object(id) => {
                                let idx = select(doc, std::slice::from_ref(id))?;
                                let bb = idx
                                    .iter()
                                    .filter_map(|&i| doc.objects[i].bounds())
                                    .reduce(tlaku_doc::union)
                                    .map(|b| bbox_of(&b));
                                let Some(bb) = bb else {
                                    fail!("Object '{id}' draws nothing, so it has no position to measure.");
                                };
                                Ok((center_of(&bb), polys_of(doc, &idx), Some(id.clone())))
                            }
                        }
                    };
                    let (pa, sa, ia) = end(a)?;
                    let (pb, sb, ib) = end(b)?;
                    let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
                    let gap = if ia.is_some() || ib.is_some() {
                        let g = min_distance(&sa, &sb);
                        if g.is_none() {
                            notes.push(
                                "gap_mm was not computed: the shapes have too many segments to compare."
                                    .into(),
                            );
                        }
                        g.map(r3)
                    } else {
                        None
                    };
                    Some(DistanceMeasure {
                        from_mm: [r3(pa[0]), r3(pa[1])],
                        to_mm: [r3(pb[0]), r3(pb[1])],
                        distance_mm: r3(dx.hypot(dy)),
                        dx_mm: r3(dx),
                        dy_mm: r3(dy),
                        gap_mm: gap,
                    })
                }
                _ => None,
            };

            // Tiempo estimado (sin tocar nada fuera).
            let time = if input.estimate_time.unwrap_or(true) && !doc.objects.is_empty() {
                match estimate(doc, d.bed_mm) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        notes.push(format!("No time estimate: {e}"));
                        None
                    }
                }
            } else {
                None
            };

            let out = MeasureOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                objects: measures,
                objects_truncated: truncated,
                total,
                distance,
                time,
                notes,
            };
            let mut text = format!("Measured {} rev {}.", out.doc_id, out.revision);
            for m in &out.objects {
                text.push_str(&format!(
                    "\n- {} ({}, layer '{}'): {}{}{}; cut length {} mm",
                    m.id,
                    m.kind,
                    m.layer,
                    m.bbox_mm.map_or("no geometry".to_string(), |b| format!(
                        "box [{}, {}, {}, {}] = {} x {} mm",
                        b[0],
                        b[1],
                        b[2],
                        b[3],
                        r3(b[2] - b[0]),
                        r3(b[3] - b[1])
                    )),
                    m.center_mm
                        .map_or(String::new(), |c| format!(", center [{}, {}]", c[0], c[1])),
                    m.area_mm2
                        .map_or(String::new(), |a| format!(", area {a} mm2")),
                    m.perimeter_mm
                ));
            }
            if out.objects_truncated {
                text.push_str("\n(only the first 50 objects are listed)");
            }
            if let Some(t) = &out.total {
                text.push_str(&format!(
                    "\nTotal over {} object(s): {}; {}cut length {} mm.",
                    t.objects,
                    t.size_mm
                        .map_or("no geometry".to_string(), |s| format!("{} x {} mm", s[0], s[1])),
                    t.area_mm2
                        .map_or(String::new(), |a| format!("area {a} mm2; ")),
                    t.perimeter_mm
                ));
            }
            if let Some(x) = &out.distance {
                text.push_str(&format!(
                    "\nDistance from [{}, {}] to [{}, {}]: {} mm (dx {}, dy {}){}.",
                    x.from_mm[0],
                    x.from_mm[1],
                    x.to_mm[0],
                    x.to_mm[1],
                    x.distance_mm,
                    x.dx_mm,
                    x.dy_mm,
                    x.gap_mm
                        .map_or(String::new(), |g| format!("; smallest gap between outlines {g} mm"))
                ));
            }
            if let Some(t) = &out.time {
                text.push_str(&format!("\nEstimated run time: {} ({}).", t.text, t.basis));
            }
            for n in &out.notes {
                text.push_str(&format!("\nNote: {n}"));
            }
            reply(text, &out)
        }))
    }
}

fn fix_json(op: &FixOp) -> String {
    serde_json::to_string(op).unwrap_or_default()
}
