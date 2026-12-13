//! Acomodar: `tlaku_arrange` reparte las piezas en la hoja con el motor de `tlaku-nest`.
//!
//! El motor (`nest_sheets`) hace todo el cálculo; aquí solo se arma su entrada desde el documento
//! (cada objeto suelto o grupo completo es una pieza, como en la app), se corre fuera del bloqueo
//! del espacio de trabajo y se aplica el resultado como **un** lote de cambios (un solo paso de
//! deshacer, con revisión y conflictos como `tlaku_apply_ops`; en modo en vivo pasa por
//! `edit_doc`). La transformación de cada copia se compone por encima de la que ya tenía el objeto;
//! la copia 0 es la pieza original y las demás son objetos nuevos.

use super::edit::{TouchedObject, touched};
use super::{finish, reply};
use crate::describe::{BBox, bbox_of, doc_bbox, r3};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::quality::{SHEET_GAP_MM, SheetLayout};
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tlaku_core::Polyline;
use tlaku_doc::affine::{self, Transform};
use tlaku_doc::{DesignObject, Document, ObjectKind};
use tlaku_nest::{
    Gravity, MAX_INSTANCES, NestContainer, NestError, NestOptions, NestPiece, PieceRotation,
    Rotations, SheetsInput, SheetsOutcome, nest_sheets,
};

/// Error máximo (mm) al aplanar las curvas de las piezas (el mismo que usa la app).
const TOLERANCE_MM: f64 = 0.01;
/// Tope de hojas nuevas (el de la app).
const MAX_SHEETS: u32 = 50;
/// Espera máxima por omisión y límites del cálculo (s).
const DEFAULT_TIME_S: f64 = 10.0;
const MAX_TIME_S: f64 = 120.0;
/// Separación por omisión entre piezas (mm), la de la app.
const DEFAULT_SPACING_MM: f64 = 1.0;

/// Giros que se permiten a las piezas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RotationArg {
    /// Pieces keep their orientation.
    None,
    /// 0, 90, 180 and 270 degrees (default).
    Quarter,
    /// Only 0 and 180 degrees: keeps a wood grain horizontal.
    Grain,
    /// Every `rotation_step_deg` degrees (default 15).
    Step,
    /// Fine steps of 5 degrees (slower).
    Free,
}

/// Reparto por hoja.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PerSheetArg {
    /// Nest freely (default).
    Nest,
    /// One sheet per top-level group (or loose object): one layer per sheet for stacked layers.
    Group,
    /// One sheet per document layer (colour layer): every piece of a layer goes on the same sheet,
    /// one sheet per layer, all moved as one block (stacked layers kept in register). A group that
    /// spans several layers goes with the layer of its first object.
    Layer,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangeInput {
    /// Document id from tlaku_open_document.
    pub doc_id: String,
    /// Objects or groups to arrange. A group (or any object of it) moves as one piece. Default: every
    /// visible, unlocked object of the document.
    pub ids: Option<Vec<String>>,
    /// Sheet size `[width, height]` in mm, from the origin (0, 0). Default: the document's bed.
    pub sheet_mm: Option<[f64; 2]>,
    /// Minimum gap between pieces in mm. Default 1.
    pub spacing_mm: Option<f64>,
    /// Minimum gap between pieces and the sheet edge in mm. Default 0.
    pub margin_mm: Option<f64>,
    /// Rotations the pieces may use: none, quarter (default), grain, step or free. Quarter may turn
    /// any piece; use none to keep every piece's orientation (stacked layers).
    pub allow_rotation: Option<RotationArg>,
    /// One layer per sheet, for stacked layers (a landscape cut in layers, laminated or registered
    /// sheets). `group`: one sheet per top-level group (or loose object); `layer`: one sheet per
    /// document layer (colour layer). The whole set moves as ONE block, so every layer keeps the
    /// same position and rotation on its sheet (registration). Sheets used = groups or layers;
    /// copies, spacing and time_limit_s do not apply. Default `nest` (free nesting: layers can end
    /// up together on one sheet).
    pub per_sheet: Option<PerSheetArg>,
    /// Angle step in degrees (1 to 180) for allow_rotation `step`. Default 15.
    pub rotation_step_deg: Option<f64>,
    /// Copies of EACH piece to place (1 to 2000 in total, original included). Default 1.
    pub copies: Option<u32>,
    /// Sheets that may be used when the pieces do not fit in one (1 to 50). Extra sheets are laid out
    /// to the right of the first with a 20 mm gap (check_design checks each piece against its sheet). Default 1.
    pub max_sheets: Option<u32>,
    /// Longest the search runs, in seconds (1 to 120). It stops earlier when it stops improving.
    /// Default 10.
    pub time_limit_s: Option<f64>,
    /// Revision you based the call on (from tlaku_doc_info or a previous reply). If the document moved
    /// on, the call fails with a conflict that lists what changed.
    pub base_revision: Option<u64>,
    /// Compute and report the result without changing the document. Default false.
    pub dry_run: Option<bool>,
    /// Short description (used by tlaku_undo and the change history). Default "Agent: arrange".
    pub label: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UnplacedPiece {
    /// Id of the piece (its object, or the first object of its group).
    pub id: String,
    /// 0 is the original piece; 1 and up are extra copies that were requested.
    pub copy: u32,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetOut {
    /// Position among the sheets used (0 is the first).
    pub index: usize,
    /// `[x_min, y_min, x_max, y_max]` of the sheet in mm, where its pieces ended up.
    pub bbox_mm: BBox,
    pub placed: usize,
    /// Percent of the sheet covered by pieces.
    pub utilization_pct: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SkippedObject {
    pub id: String,
    /// `locked` or `hidden`.
    pub reason: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ArrangeOutput {
    pub doc_id: String,
    /// Revision after the call (unchanged for dry_run or when nothing was placed).
    pub revision: u64,
    /// `true` if the document changed.
    pub applied: bool,
    pub dry_run: bool,
    pub label: String,
    /// Pieces arranged (each object or group is one piece).
    pub pieces: usize,
    /// Copies asked for in total (pieces x copies).
    pub requested: usize,
    /// How many fit.
    pub placed: usize,
    /// How many did not fit.
    pub unplaced: usize,
    /// Which ones did not fit. Their originals stay where they were.
    pub unplaced_ids: Vec<UnplacedPiece>,
    pub sheets_used: usize,
    pub sheets: Vec<SheetOut>,
    /// Percent of the area of the sheets used that the pieces cover.
    pub utilization_pct: f64,
    /// Ids of the new objects (copies beyond the first).
    pub created: Vec<String>,
    /// Ids of the original objects that moved.
    pub changed: Vec<String>,
    /// Boxes of the created and changed objects (at most 40).
    pub objects: Vec<TouchedObject>,
    /// Box of everything that was arranged, `[x_min, y_min, x_max, y_max]` in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Box of the whole document after the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_bbox_mm: Option<BBox>,
    /// Objects left out because they are locked or hidden.
    pub skipped: Vec<SkippedObject>,
    pub warnings: Vec<String>,
}

/// Una pieza: sus objetos (índices en `doc.objects`) y el id que la nombra.
struct Piece {
    id: String,
    members: Vec<usize>,
}

/// Grupo de más afuera de un objeto (los grupos anidados van como `a/b`).
fn top_group(group: &Option<String>) -> Option<&str> {
    group
        .as_deref()
        .and_then(|g| g.split('/').find(|s| !s.is_empty()))
}

/// Cambia el grupo de más afuera de `group` por `new_top`.
fn rename_top(group: &str, new_top: &str) -> String {
    match group.split_once('/') {
        Some((_, rest)) => format!("{new_top}/{rest}"),
        None => new_top.to_string(),
    }
}

fn quoted_list(ids: &[&str]) -> String {
    ids.iter()
        .map(|i| format!("'{i}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Piezas del documento: las que nombran `ids` (o todas) y los objetos que se dejan fuera.
fn collect_pieces(
    doc: &Document,
    ids: Option<&[String]>,
) -> ToolResult<(Vec<Piece>, Vec<SkippedObject>)> {
    let wanted: Vec<usize> = match ids {
        Some(ids) => super::select(doc, ids)?,
        None => (0..doc.objects.len()).collect(),
    };
    let mut pieces: Vec<Piece> = Vec::new();
    let mut skipped = Vec::new();
    let mut seen = HashSet::new();
    for &i in &wanted {
        if seen.contains(&i) {
            continue;
        }
        let o = &doc.objects[i];
        // La pieza es el grupo de más afuera completo, o el objeto suelto.
        let members: Vec<usize> = match top_group(&o.group) {
            Some(top) => (0..doc.objects.len())
                .filter(|&j| top_group(&doc.objects[j].group) == Some(top))
                .collect(),
            None => vec![i],
        };
        seen.extend(members.iter().copied());
        let blocked = members.iter().find_map(|&j| {
            let m = &doc.objects[j];
            if m.locked {
                Some("locked")
            } else if m.hidden {
                Some("hidden")
            } else {
                None
            }
        });
        if let Some(reason) = blocked {
            skipped.extend(members.iter().map(|&j| SkippedObject {
                id: doc.objects[j].id.clone(),
                reason: reason.to_string(),
            }));
            continue;
        }
        pieces.push(Piece {
            id: doc.objects[members[0]].id.clone(),
            members,
        });
    }
    if pieces.is_empty() {
        if skipped.is_empty() {
            fail!(
                "There is nothing to arrange: the document has no objects. Add shapes with tlaku_apply_ops first."
            );
        }
        let ids: Vec<&str> = skipped.iter().map(|s| s.id.as_str()).collect();
        fail!(
            "Nothing to arrange: {} are locked or hidden. Ask the user to unlock or show them in Tlaku.",
            quoted_list(&ids)
        );
    }
    Ok((pieces, skipped))
}

/// Contornos cerrados de una pieza en coordenadas de documento; los errores nombran el problema.
fn closed_paths(doc: &Document, piece: &Piece) -> ToolResult<Vec<Polyline>> {
    let (mut images, mut open, mut empty) = (Vec::new(), Vec::new(), Vec::new());
    let mut out = Vec::new();
    for &j in &piece.members {
        let o = &doc.objects[j];
        if matches!(o.kind, ObjectKind::Image(_)) {
            images.push(o.id.as_str());
            continue;
        }
        let paths = o.polylines_with(TOLERANCE_MM);
        if paths.is_empty() {
            empty.push(o.id.as_str());
        } else if paths.iter().any(|p| !p.closed) {
            open.push(o.id.as_str());
        } else {
            out.extend(paths);
        }
    }
    if !images.is_empty() {
        fail!(
            "Cannot arrange image objects ({}): they have no outline. Leave them out of ids, or trace them first with tlaku_trace_image.",
            quoted_list(&images)
        );
    }
    if !open.is_empty() {
        fail!(
            "Cannot arrange open shapes ({}): close them first with the `close` operation of tlaku_apply_ops, or leave them out of ids.",
            quoted_list(&open)
        );
    }
    if !empty.is_empty() {
        fail!(
            "Objects {} have no outline to arrange. Leave them out of ids.",
            quoted_list(&empty)
        );
    }
    Ok(out)
}

fn nest_error(e: &NestError, pieces: &[Piece]) -> ToolError {
    ToolError::new(match e {
        NestError::NoPieces => "There is nothing to arrange.".to_string(),
        NestError::TooMany(n) => format!(
            "Too many copies: {n} in total, the most is {MAX_INSTANCES}. Lower copies or arrange fewer pieces."
        ),
        NestError::EmptyPiece(i) => format!(
            "Piece '{}' has no area (empty or degenerate outline). Leave it out of ids.",
            pieces.get(*i).map_or("?", |p| p.id.as_str())
        ),
        NestError::InvalidContainer => {
            "The sheet is not valid: sheet_mm needs a positive width and height.".to_string()
        }
        NestError::InvalidOption(_) => {
            "Invalid arrange option: check spacing_mm, margin_mm and rotation_step_deg.".to_string()
        }
    })
}

/// Argumentos ya revisados.
struct Plan {
    sheet: [f64; 2],
    spacing: f64,
    margin: f64,
    rotations: Rotations,
    grain: bool,
    copies: u32,
    max_sheets: u32,
    time: Duration,
    per_sheet: PerSheetArg,
    /// `max_sheets` lo pidió el agente (no es el valor por omisión).
    max_sheets_given: bool,
    /// Giros que puede probar el bloque entero con `per_sheet: group` (grados).
    block_angles: &'static [f64],
}

fn plan_of(input: &ArrangeInput, bed: [f64; 2]) -> ToolResult<Plan> {
    let sheet = input.sheet_mm.unwrap_or(bed);
    if !sheet.iter().all(|v| v.is_finite() && *v > 0.0) {
        fail!("sheet_mm must be [width, height] in mm, both greater than 0; got {sheet:?}.");
    }
    let spacing = input.spacing_mm.unwrap_or(DEFAULT_SPACING_MM);
    if !(spacing.is_finite() && spacing >= 0.0) {
        fail!("spacing_mm must be 0 or more; got {spacing}.");
    }
    let margin = input.margin_mm.unwrap_or(0.0);
    if !(margin.is_finite() && margin >= 0.0) {
        fail!("margin_mm must be 0 or more; got {margin}.");
    }
    let copies = input.copies.unwrap_or(1);
    if !(1..=MAX_INSTANCES as u32).contains(&copies) {
        fail!("copies must be between 1 and {MAX_INSTANCES}; got {copies}.");
    }
    let max_sheets = input.max_sheets.unwrap_or(1);
    if !(1..=MAX_SHEETS).contains(&max_sheets) {
        fail!("max_sheets must be between 1 and {MAX_SHEETS}; got {max_sheets}.");
    }
    let time_s = input.time_limit_s.unwrap_or(DEFAULT_TIME_S);
    if !(time_s.is_finite() && (1.0..=MAX_TIME_S).contains(&time_s)) {
        fail!("time_limit_s must be between 1 and {MAX_TIME_S}; got {time_s}.");
    }
    let step = input.rotation_step_deg.unwrap_or(15.0);
    let mode = input.allow_rotation.unwrap_or(RotationArg::Quarter);
    if mode == RotationArg::Step && !(step.is_finite() && (1.0..=180.0).contains(&step)) {
        fail!("rotation_step_deg must be between 1 and 180; got {step}.");
    }
    let (rotations, grain) = match mode {
        RotationArg::None => (Rotations::Fixed, false),
        RotationArg::Quarter => (Rotations::Quarter, false),
        RotationArg::Grain => (Rotations::Fixed, true),
        RotationArg::Step => (Rotations::Step(step), false),
        RotationArg::Free => (Rotations::Free, false),
    };
    let per_sheet = input.per_sheet.unwrap_or(PerSheetArg::Nest);
    if per_sheet != PerSheetArg::Nest && copies != 1 {
        fail!(
            "copies does not apply with per_sheet group or layer (each group or layer already gets its own sheet)."
        );
    }
    let block_angles: &'static [f64] = match mode {
        RotationArg::None => &[0.0],
        RotationArg::Grain => &[0.0, 180.0],
        _ => &[0.0, 90.0, 180.0, 270.0],
    };
    Ok(Plan {
        sheet,
        spacing,
        margin,
        rotations,
        grain,
        copies,
        max_sheets,
        time: Duration::from_secs_f64(time_s),
        per_sheet,
        max_sheets_given: input.max_sheets.is_some(),
        block_angles,
    })
}

/// Una colocación lista para aplicar: pieza, copia y la afín (con el traslado de su hoja).
struct Spot {
    /// Hoja (0 = la primera) en la que cae.
    sheet: usize,
    piece: usize,
    copy: u32,
    transform: Transform,
}

/// Lo que se calculó: las colocaciones y las estadísticas, sin haber tocado el documento.
struct Solution {
    spots: Vec<Spot>,
    unplaced: Vec<(usize, u32)>,
    sheets: Vec<SheetOut>,
    utilization: f64,
}

fn solve(plan: &Plan, doc: &Document, pieces: &[Piece]) -> ToolResult<Solution> {
    let mut nest_pieces = Vec::with_capacity(pieces.len());
    for p in pieces {
        nest_pieces.push(NestPiece {
            region: closed_paths(doc, p)?,
            copies: plan.copies,
            rotation: if plan.grain {
                PieceRotation::grain()
            } else {
                PieceRotation::Inherit
            },
            // `tlaku_arrange` todavía no agrupa por capa: un solo grupo, como antes.
            group: 0,
        });
    }
    let input = SheetsInput {
        pieces: nest_pieces,
        sheets: Vec::new(),
        refill: Some(NestContainer::Rect {
            width: plan.sheet[0],
            height: plan.sheet[1],
        }),
        max_sheets: plan.max_sheets as usize,
        options: NestOptions {
            spacing: plan.spacing,
            margin: plan.margin,
            rotations: plan.rotations,
            allow_mirror: false,
            use_holes: false,
            gravity: Gravity::Gravity,
            time_limit: plan.time,
            seed: 1,
            max_evaluations: None,
        },
    };
    let stop = AtomicBool::new(false);
    let outcome: SheetsOutcome =
        nest_sheets(&input, &stop, &mut |_| {}).map_err(|e| nest_error(&e, pieces))?;

    // Las hojas van en fila hacia la derecha, alineadas por abajo (como en la app).
    let [w, h] = plan.sheet;
    let mut spots = Vec::new();
    let mut sheets = Vec::new();
    for (k, s) in outcome.sheets.iter().enumerate() {
        let dx = k as f64 * (w + SHEET_GAP_MM);
        sheets.push(SheetOut {
            index: k,
            bbox_mm: [r3(dx), 0.0, r3(dx + w), r3(h)],
            placed: s.placements.len(),
            utilization_pct: r3(s.utilization),
        });
        for p in &s.placements {
            let mut t = p.transform;
            t[4] += dx;
            spots.push(Spot {
                sheet: k,
                piece: p.piece,
                copy: p.copy,
                transform: t,
            });
        }
    }
    Ok(Solution {
        spots,
        unplaced: outcome.unplaced,
        sheets,
        utilization: outcome.utilization,
    })
}

/// `per_sheet: group` o `layer`: una hoja por grupo (pieza) o por capa del documento, con todo el
/// conjunto movido como UN bloque. La caja de todas las piezas juntas se lleva a la esquina (margen,
/// margen) de cada hoja con el mismo giro, así cada pieza queda en la misma posición relativa de su
/// hoja y las hojas cortadas coinciden al apilarse.
fn solve_per_group(plan: &Plan, doc: &Document, pieces: &[Piece]) -> ToolResult<Solution> {
    // Hoja de cada pieza: la suya (grupo) o la de la capa de su primer objeto, en el orden en que
    // aparecen las capas.
    let mut layers: Vec<tlaku_core::Rgb> = Vec::new();
    let sheet_of: Vec<usize> = if plan.per_sheet == PerSheetArg::Layer {
        pieces
            .iter()
            .map(|p| {
                let l = doc.objects[p.members[0]].layer;
                layers.iter().position(|x| *x == l).unwrap_or_else(|| {
                    layers.push(l);
                    layers.len() - 1
                })
            })
            .collect()
    } else {
        (0..pieces.len()).collect()
    };
    let n = sheet_of.iter().copied().max().map_or(0, |m| m + 1);
    let unit = if plan.per_sheet == PerSheetArg::Layer {
        "layer"
    } else {
        "group or object"
    };
    if plan.max_sheets_given && n > plan.max_sheets as usize {
        fail!(
            "per_sheet {} needs {n} sheets (one per {unit}) but max_sheets is {}. Raise max_sheets or arrange fewer groups with ids.",
            if plan.per_sheet == PerSheetArg::Layer {
                "layer"
            } else {
                "group"
            },
            plan.max_sheets
        );
    }
    if n > MAX_SHEETS as usize {
        fail!(
            "per_sheet needs {n} sheets (one per {unit}), the most is {MAX_SHEETS}. Arrange fewer groups with ids."
        );
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in pieces {
        for &j in &p.members {
            let o = &doc.objects[j];
            let Some(b) = o.bounds() else {
                fail!(
                    "Object '{}' has no outline to place (empty). Leave it out of ids.",
                    o.id
                );
            };
            lo = [lo[0].min(b.min.x), lo[1].min(b.min.y)];
            hi = [hi[0].max(b.max.x), hi[1].max(b.max.y)];
        }
    }
    let [w, h] = plan.sheet;
    let (free_w, free_h) = (w - 2.0 * plan.margin, h - 2.0 * plan.margin);
    let center = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let corners = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    let mut chosen: Option<(Transform, [f64; 2])> = None;
    for &deg in plan.block_angles {
        let rot = affine::compose(
            &affine::rotate(deg.to_radians()),
            &affine::translate(-center[0], -center[1]),
        );
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for c in corners {
            let q = affine::apply(&rot, c);
            min = [min[0].min(q[0]), min[1].min(q[1])];
            max = [max[0].max(q[0]), max[1].max(q[1])];
        }
        if max[0] - min[0] <= free_w + 1e-6 && max[1] - min[1] <= free_h + 1e-6 {
            let t = affine::compose(
                &affine::translate(plan.margin - min[0], plan.margin - min[1]),
                &rot,
            );
            chosen = Some((t, [max[0] - min[0], max[1] - min[1]]));
            break;
        }
    }
    let Some((base, size)) = chosen else {
        fail!(
            "The {n} groups together measure {} x {} mm (they move as one block so they stay registered) and do not fit a {w} x {h} mm sheet with a {} mm margin{}. Enlarge sheet_mm, lower margin_mm, or move the groups over each other first if they are meant to stack.",
            r3(hi[0] - lo[0]),
            r3(hi[1] - lo[1]),
            plan.margin,
            if plan.block_angles.len() > 1 {
                " (also tried rotated)"
            } else {
                ""
            }
        );
    };
    let mut spots = Vec::with_capacity(pieces.len());
    let mut sheets = Vec::with_capacity(n);
    for (piece, &k) in sheet_of.iter().enumerate() {
        let mut t = base;
        t[4] += k as f64 * (w + SHEET_GAP_MM);
        spots.push(Spot {
            sheet: k,
            piece,
            copy: 0,
            transform: t,
        });
    }
    for k in 0..n {
        let dx = k as f64 * (w + SHEET_GAP_MM);
        sheets.push(SheetOut {
            index: k,
            bbox_mm: [r3(dx), 0.0, r3(dx + w), r3(h)],
            placed: sheet_of.iter().filter(|&&s| s == k).count(),
            // Del recuadro del bloque, no del área real de la pieza.
            utilization_pct: r3(size[0] * size[1] / (w * h) * 100.0),
        });
    }
    let utilization = sheets.iter().map(|s| s.utilization_pct).sum::<f64>() / n as f64;
    Ok(Solution {
        spots,
        unplaced: Vec::new(),
        sheets,
        utilization,
    })
}

/// Documento nuevo con las colocaciones aplicadas. Devuelve también los ids creados y movidos.
fn apply(doc: &Document, pieces: &[Piece], sol: &Solution) -> (Document, Vec<String>, Vec<String>) {
    let mut new_doc = doc.clone();
    let mut ids: HashSet<String> = doc.objects.iter().map(|o| o.id.clone()).collect();
    let mut groups: HashSet<String> = doc
        .objects
        .iter()
        .filter_map(|o| top_group(&o.group).map(str::to_string))
        .collect();
    let (mut created, mut changed) = (Vec::new(), Vec::new());
    let mut clones: Vec<DesignObject> = Vec::new();
    for spot in &sol.spots {
        let piece = &pieces[spot.piece];
        if spot.copy == 0 {
            for &j in &piece.members {
                let o = &mut new_doc.objects[j];
                o.transform = affine::compose(&spot.transform, &doc.objects[j].transform);
                changed.push(o.id.clone());
            }
            continue;
        }
        let mut renamed: Option<(String, String)> = None;
        for &j in &piece.members {
            let src = &doc.objects[j];
            let mut o = src.clone();
            let mut n = 1;
            o.id = loop {
                let id = format!("{}_copy_{n}", src.id);
                if ids.insert(id.clone()) {
                    break id;
                }
                n += 1;
            };
            o.transform = affine::compose(&spot.transform, &src.transform);
            o.locked = false;
            if let (Some(g), Some(top)) = (&src.group, top_group(&src.group)) {
                let new_top = match &renamed {
                    Some((_, new)) => new.clone(),
                    None => {
                        let mut k = 1;
                        let name = loop {
                            let name = format!("{top}_copy{k}");
                            if groups.insert(name.clone()) {
                                break name;
                            }
                            k += 1;
                        };
                        renamed = Some((top.to_string(), name.clone()));
                        name
                    }
                };
                o.group = Some(rename_top(g, &new_top));
            }
            created.push(o.id.clone());
            clones.push(o);
        }
    }
    new_doc.objects.extend(clones);
    (new_doc, created, changed)
}

fn union_box(doc: &Document, ids: &[String]) -> Option<BBox> {
    ids.iter()
        .filter_map(|id| doc.object(id))
        .filter_map(DesignObject::bounds)
        .reduce(tlaku_doc::union)
        .map(|b| bbox_of(&b))
}

/// Aviso para la IA que quería «una capa por hoja» y dejó que `nest` las mezclara: el documento
/// tiene al menos 2 capas con cajas de tamaño parecido o una encima de otra (lo típico de capas
/// apiladas) y alguna hoja recibió piezas de varias capas.
fn mixed_layers_note(doc: &Document, pieces: &[Piece], sol: &Solution) -> Option<String> {
    let layer_of = |p: &Piece| doc.objects[p.members[0]].layer;
    let mut layers: Vec<(tlaku_core::Rgb, Option<tlaku_core::Bounds>)> = Vec::new();
    for p in pieces {
        let l = layer_of(p);
        let b = p
            .members
            .iter()
            .filter_map(|&j| doc.objects[j].bounds())
            .reduce(tlaku_doc::union);
        match layers.iter_mut().find(|(x, _)| *x == l) {
            Some((_, acc)) => *acc = [*acc, b].into_iter().flatten().reduce(tlaku_doc::union),
            None => layers.push((l, b)),
        }
    }
    if layers.len() < 2 {
        return None;
    }
    let boxes: Vec<tlaku_core::Bounds> = layers.iter().filter_map(|(_, b)| *b).collect();
    let (mut w_lo, mut w_hi, mut h_lo, mut h_hi) = (f64::MAX, 0.0f64, f64::MAX, 0.0f64);
    for b in &boxes {
        let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
        (w_lo, w_hi, h_lo, h_hi) = (w_lo.min(w), w_hi.max(w), h_lo.min(h), h_hi.max(h));
    }
    let similar = w_hi > 0.0 && h_hi > 0.0 && w_lo / w_hi >= 0.6 && h_lo / h_hi >= 0.6;
    if !similar && !stacked(&boxes) {
        return None;
    }
    // ¿Alguna hoja con piezas de dos capas distintas?
    let mut per_sheet: Vec<Vec<tlaku_core::Rgb>> = vec![Vec::new(); sol.sheets.len()];
    for sp in &sol.spots {
        let l = layer_of(&pieces[sp.piece]);
        if let Some(v) = per_sheet.get_mut(sp.sheet)
            && !v.contains(&l)
        {
            v.push(l);
        }
    }
    let mixed = per_sheet.iter().filter(|v| v.len() > 1).count();
    if mixed == 0 {
        return None;
    }
    let names: Vec<String> = layers
        .iter()
        .take(6)
        .map(|(l, _)| crate::describe::layer_name(doc, *l))
        .collect();
    Some(format!(
        "The document has {} layers ({}{}) that look stacked (similar size or one over another), and {mixed} sheet(s) got pieces of more than one layer. If these are stacked layers that must be cut one per sheet (kept in register), run it again with per_sheet \"layer\" (one sheet per document layer) or per_sheet \"group\" (one sheet per top-level group or object).",
        layers.len(),
        names.join(", "),
        if layers.len() > 6 { ", ..." } else { "" }
    ))
}

/// ¿Hay dos capas una encima de otra? Sus cajas originales se solapan en al menos la mitad del área
/// de la menor (por ejemplo, el primer plano de un paisaje dentro del marco del cielo), aunque sus
/// tamaños sean muy distintos.
fn stacked(boxes: &[tlaku_core::Bounds]) -> bool {
    let area = |b: &tlaku_core::Bounds| (b.max.x - b.min.x).max(0.0) * (b.max.y - b.min.y).max(0.0);
    boxes.iter().enumerate().any(|(i, a)| {
        boxes[i + 1..].iter().any(|b| {
            let w = a.max.x.min(b.max.x) - a.min.x.max(b.min.x);
            let h = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
            let small = area(a).min(area(b));
            w > 0.0 && h > 0.0 && small > 0.0 && w * h >= 0.5 * small
        })
    })
}

fn list(v: &[String]) -> String {
    if v.is_empty() {
        "-".to_string()
    } else if v.len() > 12 {
        format!("{} … (+{} more)", v[..12].join(", "), v.len() - 12)
    } else {
        v.join(", ")
    }
}

#[tool_router(router = arrange_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_arrange",
        description = "Nest pieces on a sheet so they fit with little waste, using the same engine as the app's Arrange tool. \
Each object, or each whole group, is one piece; it may be rotated (allow_rotation: none, quarter, grain, step, free) and is kept \
spacing_mm apart from the others. Closed shapes only. Pieces that do not fit stay where they were and are listed in unplaced_ids: \
raise max_sheets, enlarge sheet_mm or shrink them. copies places N copies of every piece (new objects). Other objects of the \
document are not avoided, so pass ids or arrange everything. The reply gives how many fit, sheets used, utilization in percent \
and the new box in mm. For STACKED LAYERS (one layer per sheet, kept in register) pass per_sheet \"layer\" (one sheet per document \
layer) or \"group\" (one sheet per top-level group or object); the default \"nest\" mixes layers on the same sheet. ONE undo step (tlaku_undo); pass base_revision to detect concurrent changes and dry_run to preview. \
Units mm, origin bottom-left, Y up.",
        input_schema = schema_of::<ArrangeInput>(),
        output_schema = schema_of::<ArrangeOutput>(),
        annotations(
            title = "Arrange pieces on a sheet",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn arrange(
        &self,
        Parameters(input): Parameters<ArrangeInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.arrange_impl(input).await)
    }
}

impl TlakuServer {
    async fn arrange_impl(&self, input: ArrangeInput) -> ToolResult<CallToolResult> {
        // 1. Foto del documento: el cálculo puede tardar y no debe tener tomado el bloqueo.
        let (doc, base, bed) = self.with_doc(&input.doc_id, |d| {
            d.check_base(input.base_revision)?;
            Ok((d.doc.clone(), d.revision, d.bed_mm))
        })?;
        let plan = plan_of(&input, bed)?;
        let (pieces, skipped) = collect_pieces(&doc, input.ids.as_deref())?;
        let requested = pieces.len() * plan.copies as usize;
        if requested > MAX_INSTANCES {
            fail!(
                "Too many copies: {} pieces x {} copies = {requested}, the most is {MAX_INSTANCES}.",
                pieces.len(),
                plan.copies
            );
        }

        // 2. Cálculo (CPU) en un hilo aparte.
        let multi_sheet = plan.max_sheets > 1;
        let sheet_size = plan.sheet;
        let (per_sheet, copies) = (plan.per_sheet, plan.copies);
        let (sol, pieces) = {
            let doc = doc.clone();
            tokio::task::spawn_blocking(move || {
                let sol = if plan.per_sheet != PerSheetArg::Nest {
                    solve_per_group(&plan, &doc, &pieces)?
                } else {
                    solve(&plan, &doc, &pieces)?
                };
                Ok::<_, ToolError>((sol, pieces))
            })
            .await
            .map_err(|e| ToolError::new(format!("The arrange calculation failed: {e}")))??
        };
        let (new_doc, created, changed) = apply(&doc, &pieces, &sol);

        let placed = sol.spots.len();
        let unplaced_ids: Vec<UnplacedPiece> = sol
            .unplaced
            .iter()
            .map(|&(p, copy)| UnplacedPiece {
                id: pieces[p].id.clone(),
                copy,
            })
            .collect();
        let mut warnings = Vec::new();
        if !unplaced_ids.is_empty() {
            let kept: Vec<String> = unplaced_ids
                .iter()
                .filter(|u| u.copy == 0)
                .map(|u| u.id.clone())
                .collect();
            let mut w = format!(
                "{} of {requested} did not fit on the sheet{}.",
                unplaced_ids.len(),
                if multi_sheet {
                    " (even with the sheets allowed: enlarge sheet_mm or shrink them)"
                } else {
                    " (try max_sheets, a larger sheet_mm or smaller pieces)"
                }
            );
            if !kept.is_empty() {
                w.push_str(&format!(
                    " The originals {} stay where they were and may overlap arranged pieces.",
                    list(&kept)
                ));
            }
            warnings.push(w);
        }
        if per_sheet == PerSheetArg::Nest && copies == 1 {
            warnings.extend(mixed_layers_note(&doc, &pieces, &sol));
        }
        if !skipped.is_empty() {
            let ids: Vec<String> = skipped.iter().map(|s| s.id.clone()).collect();
            warnings.push(format!(
                "Left out because they are locked or hidden: {}.",
                list(&ids)
            ));
        }

        let dry = input.dry_run.unwrap_or(false);
        let mut label = input
            .label
            .clone()
            .unwrap_or_else(|| "Agent: arrange".to_string());
        label.truncate(80);
        let applied = !dry && placed > 0;
        let mut touched_ids = created.clone();
        touched_ids.extend(changed.iter().cloned());
        let out_objects = touched(&new_doc, &touched_ids);
        let bbox = union_box(&new_doc, &touched_ids);
        let document_bbox = doc_bbox(if applied { &new_doc } else { &doc });

        // 3. Aplicar como un solo paso; si el documento cambió mientras tanto, es un conflicto.
        // Con varias hojas se anota cuáles son, para que `tlaku_check_design` revise cada pieza
        // contra su hoja y no contra la cama.
        let sheets_used = sol.sheets.len();
        let (doc_id, revision) = if applied {
            self.edit_doc(&input.doc_id, |d| {
                d.check_base(Some(base))?;
                let rev = d.commit(new_doc, &label);
                d.sheets = (sheets_used > 1).then_some(SheetLayout {
                    size_mm: sheet_size,
                    count: Some(sheets_used),
                });
                Ok((d.id.clone(), rev))
            })
            .await?
        } else {
            (input.doc_id.clone(), base)
        };

        let out = ArrangeOutput {
            doc_id,
            revision,
            applied,
            dry_run: dry,
            label,
            pieces: pieces.len(),
            requested,
            placed,
            unplaced: unplaced_ids.len(),
            unplaced_ids,
            sheets_used: sol.sheets.len(),
            sheets: sol.sheets,
            utilization_pct: r3(sol.utilization),
            created,
            changed,
            objects: out_objects,
            bbox_mm: bbox,
            document_bbox_mm: document_bbox,
            skipped,
            warnings,
        };
        let head = if dry {
            format!("Dry run on {} (rev {} unchanged)", out.doc_id, out.revision)
        } else if applied {
            format!(
                "Arranged '{}' on {}: now rev {}",
                out.label, out.doc_id, out.revision
            )
        } else {
            format!(
                "Nothing was placed on {} (rev {})",
                out.doc_id, out.revision
            )
        };
        let mut text = format!(
            "{head}. {} of {} fit on {} sheet(s), {}% of the sheet area covered. created: {}; moved: {}.",
            out.placed,
            out.requested,
            out.sheets_used,
            out.utilization_pct,
            list(&out.created),
            list(&out.changed)
        );
        if let Some(b) = out.bbox_mm {
            text.push_str(&format!(
                "\nArranged box: [{}, {}, {}, {}] mm = {} x {} mm.",
                b[0],
                b[1],
                b[2],
                b[3],
                r3(b[2] - b[0]),
                r3(b[3] - b[1])
            ));
        }
        for u in &out.unplaced_ids {
            text.push_str(&format!("\nDid not fit: {} (copy {}).", u.id, u.copy));
        }
        for w in &out.warnings {
            text.push_str(&format!("\nWarning: {w}"));
        }
        reply(text, &out)
    }
}
