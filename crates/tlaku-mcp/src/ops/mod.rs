//! El "lenguaje" del agente: lotes de operaciones de `tlaku_apply_ops` (plan 1.5).
//!
//! Un lote se aplica **completo o no se aplica**: se ejecuta sobre una copia del documento y solo
//! si todas las operaciones salen bien el llamador (`tools/edit.rs`) la convierte en el documento
//! nuevo. Las operaciones se escriben como objetos JSON con un campo `op`:
//!
//! | `op`        | Qué hace                                                        | Archivo       |
//! |-------------|-----------------------------------------------------------------|---------------|
//! | `add_shape` | rectángulo, redondeado, círculo, elipse, polígono, `path` SVG   | `shapes.rs`   |
//! | `add_text`  | texto a contornos con `tlaku-text`                              | `text.rs`     |
//! | `import_svg`| texto SVG o archivo permitido                                   | `svg.rs`      |
//! | `transform` | mover, escalar, rotar, espejo, `fit_into`                       | `modify.rs`   |
//! | `boolean`   | unión, diferencia, intersección, xor (`tlaku-geom`)             | `modify.rs`   |
//! | `offset`    | contorno paralelo hacia afuera o adentro (`each`: objeto por objeto) | `modify.rs` |
//! | `morph`     | apertura o cierre morfológico de cada objeto, en su sitio       | `morph.rs`    |
//! | `flatten`   | orden de pintado: cada objeto menos lo que otro pinta encima    | `flatten.rs`  |
//! | `close`     | cierra contornos casi cerrados                                  | `modify.rs`   |
//! | `delete`, `duplicate`, `set_layer`                                              | `modify.rs`   |
//! | `simplify`  | menos nodos dentro de una tolerancia (`tlaku-geom`)             | `clean.rs`    |
//! | `remove_small` | quita huecos e islas más chicos que un límite                | `clean.rs`    |
//! | `bridges`   | puentes de plantilla: une las islas sueltas con tiras           | `bridges.rs`  |
//! | `split`     | separa un objeto en una pieza por región cerrada (con sus huecos)| `split.rs`    |
//! | `fill_holes`| quita los huecos y deja la silueta exterior                      | `clean.rs`    |
//! | `polar_array`| copias reales alrededor de un centro (matriz circular)         | `polar.rs`    |
//! | `rename`    | cambia el id de objetos o el nombre de grupos (mapa viejo→nuevo)| `rename.rs`   |
//! | `group`, `ungroup` | agrupa objetos sueltos / quita el grupo de primer nivel   | `group.rs`    |
//!
//! **Agregar una operación:** una variante en [`Op`] con su struct de parámetros (documentado con
//! `///`, es lo que lee el agente), su función `fn(&mut Batch, &Struct) -> ToolResult<Effects>` en
//! el archivo que corresponda y una línea en [`Batch::run`]. La captura de `tools/list` de las
//! pruebas (`tests/golden/tools.json`) cambia y se actualiza a propósito.

mod bridges;
mod clean;
mod flatten;
mod geom;
mod group;
mod modify;
mod morph;
mod polar;
mod rename;
mod shapes;
mod split;
pub mod stencil;
mod svg;
mod text;

pub use svg::{PieceStats, filter_by_names, fit_box, piece_stats};
pub use text::{MeasureText, measure_text};

use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::paths::AllowedDirs;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use tlaku_doc::affine::IDENTITY;
use tlaku_doc::{DesignObject, Document, ObjectKind};

/// Operaciones por lote y objetos por documento (tope contra un agente desbocado).
pub const MAX_OPS: usize = 200;
pub const MAX_OBJECTS: usize = 20_000;

/// Tolerancia (mm) con que se aplanan las curvas para las operaciones de geometría.
pub const FLATTEN_MM: f64 = 0.01;

// Los `///` de las variantes y de los structs de parámetros son lo que lee el agente: van en inglés.
/// One edit operation; the `op` field picks which one.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Add a primitive shape (rect, rounded_rect, circle, ellipse, polygon) or a path from SVG
    /// path data.
    AddShape(shapes::AddShape),
    /// Add text converted to outlines.
    AddText(text::AddText),
    /// Import SVG markup or an SVG file from an allowed folder. Any shape can be drawn this way.
    ImportSvg(svg::ImportSvg),
    /// Move, scale, rotate, mirror or fit existing objects (or groups) as one block.
    Transform(modify::TransformOp),
    /// Boolean operation between two sets of closed shapes; creates a new object.
    Boolean(modify::BooleanOp),
    /// Grow (positive distance) or shrink (negative) closed shapes; creates a new object.
    Offset(modify::OffsetOp),
    /// Open (drop thin parts) or close (fill thin gaps) each object separately, in place.
    Morph(morph::MorphOp),
    /// Resolve overlaps from a painting order (stacked map states, layered SVG): each object keeps
    /// only what no later one covers, in place, without merging. Drops what ends up empty.
    Flatten(flatten::FlattenOp),
    /// Close open contours whose end points are within a tolerance.
    Close(modify::CloseOp),
    /// Delete objects (or whole groups).
    Delete(modify::DeleteOp),
    /// Copy objects, optionally displaced (use count for a row of copies).
    Duplicate(modify::DuplicateOp),
    /// Move objects to another layer (created if it does not exist).
    SetLayer(modify::SetLayerOp),
    /// Reduce the nodes of vector objects without straying more than a tolerance (default 0.05
    /// mm). Cures tiny_segments from a trace.
    Simplify(clean::SimplifyOp),
    /// Remove holes and/or islands (closed contours) smaller than a given area or size.
    RemoveSmall(clean::RemoveSmallOp),
    /// Stencil bridges: join every loose island of material (the centre of an "O") to the
    /// material around it with strips of material, by the shortest path across the cut.
    Bridges(bridges::BridgesOp),
    /// Split an object that holds many regions (an imported map, a trace) into one object per
    /// closed region, keeping each one's holes. Ids `<id>_1`..`<id>_N`, group `<id>`.
    Split(split::SplitOp),
    /// Remove the holes of vector objects and keep only their outer silhouette (all holes, or only
    /// those under max_area_mm2) and drop tiny sliver pieces. An open outer outline must be closed
    /// first.
    FillHoles(clean::FillHolesOp),
    /// Repeat objects around a center (circular array): count pieces in total over angle_deg,
    /// each one a real copy, all in one group.
    PolarArray(polar::PolarArrayOp),
    /// Rename objects or groups without touching their geometry (`{"map": {"raw_3": "sonora"}}`).
    Rename(rename::RenameOp),
    /// Put loose objects in one top-level group so they move and arrange as one piece (no boolean
    /// union needed).
    Group(group::GroupOp),
    /// Take objects out of their top-level group (a group id frees all its members).
    Ungroup(group::UngroupOp),
}

impl Op {
    pub fn name(&self) -> &'static str {
        match self {
            Op::AddShape(_) => "add_shape",
            Op::AddText(_) => "add_text",
            Op::ImportSvg(_) => "import_svg",
            Op::Transform(_) => "transform",
            Op::Boolean(_) => "boolean",
            Op::Offset(_) => "offset",
            Op::Morph(_) => "morph",
            Op::Flatten(_) => "flatten",
            Op::Close(_) => "close",
            Op::Delete(_) => "delete",
            Op::Duplicate(_) => "duplicate",
            Op::SetLayer(_) => "set_layer",
            Op::Simplify(_) => "simplify",
            Op::RemoveSmall(_) => "remove_small",
            Op::Bridges(_) => "bridges",
            Op::Split(_) => "split",
            Op::FillHoles(_) => "fill_holes",
            Op::PolarArray(_) => "polar_array",
            Op::Rename(_) => "rename",
            Op::Group(_) => "group",
            Op::Ungroup(_) => "ungroup",
        }
    }
}

/// Ids que una respuesta lista completos; con más se resume (los primeros y cuántos faltan).
pub const MAX_IDS: usize = 20;

/// Los primeros [`MAX_IDS`] ids y cuántos se quedaron fuera (0 con `full` o si caben).
pub fn compact_ids(mut ids: Vec<String>, full: bool) -> (Vec<String>, usize) {
    if full || ids.len() <= MAX_IDS {
        return (ids, 0);
    }
    let more = ids.len() - MAX_IDS;
    ids.truncate(MAX_IDS);
    (ids, more)
}

/// `a_1 .. a_250 (250 ids)` para una lista larga; `None` si es corta.
pub fn id_range(ids: &[String]) -> Option<String> {
    (ids.len() > MAX_IDS)
        .then(|| format!("{} .. {} ({} ids)", ids[0], ids[ids.len() - 1], ids.len()))
}

/// Object or group ids; a trailing `*` is a prefix: `"state_*"`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum IdList {
    One(String),
    Many(Vec<String>),
}

impl IdList {
    pub fn to_vec(&self) -> Vec<String> {
        match self {
            IdList::One(s) => vec![s.clone()],
            IdList::Many(v) => v.clone(),
        }
    }
}

/// Campos que cada operación declara en su esquema (para rechazar los que el agente se inventa).
fn known_fields() -> &'static HashMap<String, HashSet<String>> {
    static FIELDS: OnceLock<HashMap<String, HashSet<String>>> = OnceLock::new();
    FIELDS.get_or_init(|| {
        let schema = Value::Object((*crate::schema::schema_of::<Op>()).clone());
        let mut map = HashMap::new();
        let branches = schema
            .get("oneOf")
            .or_else(|| schema.get("anyOf"))
            .and_then(Value::as_array);
        for b in branches.into_iter().flatten() {
            let Some(props) = b.get("properties").and_then(Value::as_object) else {
                continue;
            };
            let name = props.get("op").and_then(|o| {
                o.get("const")
                    .and_then(Value::as_str)
                    .or_else(|| o.pointer("/enum/0").and_then(Value::as_str))
            });
            if let Some(name) = name {
                map.insert(name.to_string(), props.keys().cloned().collect());
            }
        }
        map
    })
}

/// Lee los `ops` crudos del JSON. Los errores dicen el índice de la operación y qué corregir.
pub fn parse_ops(values: &[Value]) -> ToolResult<Vec<Op>> {
    parse_ops_limit(values, MAX_OPS)
}

/// Como [`parse_ops`] con otro tope de operaciones por lote (los scripts usan uno mayor).
pub fn parse_ops_limit(values: &[Value], max_ops: usize) -> ToolResult<Vec<Op>> {
    if values.is_empty() {
        fail!("ops is empty: send at least one operation.");
    }
    if values.len() > max_ops {
        fail!(
            "Too many operations ({}): the limit is {max_ops} per batch. Split the batch.",
            values.len()
        );
    }
    values
        .iter()
        .enumerate()
        .map(|(i, v)| parse_op(i, v))
        .collect()
}

/// Nombres (`op`) de todas las operaciones del lenguaje, en orden alfabético.
pub fn op_names() -> Vec<String> {
    let mut v: Vec<String> = known_fields().keys().cloned().collect();
    v.sort();
    v
}

/// Lee una sola operación cruda; `i` es su posición en el lote (solo para el mensaje).
pub fn parse_op(i: usize, v: &Value) -> ToolResult<Op> {
    let Some(obj) = v.as_object() else {
        fail!("ops[{i}] must be an object like {{\"op\": \"add_shape\", ...}}.");
    };
    let name = obj.get("op").and_then(Value::as_str).unwrap_or("");
    if let Some(allowed) = known_fields().get(name) {
        let mut unknown: Vec<&str> = obj
            .keys()
            .map(String::as_str)
            .filter(|k| !allowed.contains(*k))
            .collect();
        unknown.sort_unstable();
        if !unknown.is_empty() {
            let mut valid: Vec<&str> = allowed.iter().map(String::as_str).collect();
            valid.sort_unstable();
            fail!(
                "ops[{i}] ({name}): unknown field(s) {}. Valid fields: {}.",
                unknown.join(", "),
                valid.join(", ")
            );
        }
    }
    match serde_json::from_value::<Op>(v.clone()) {
        Ok(op) => Ok(op),
        Err(e) => {
            let hint = if name.is_empty() || !known_fields().contains_key(name) {
                format!(" Valid ops: {}.", op_names().join(", "))
            } else {
                String::new()
            };
            fail!(
                "ops[{i}] ({}): {e}.{hint}",
                if name.is_empty() { "?" } else { name }
            );
        }
    }
}

/// Lo que una operación creó, cambió o borró.
#[derive(Debug, Default, Clone)]
pub struct Effects {
    pub created: Vec<String>,
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
    /// Avisos y datos útiles (hueco de un contorno que no se pudo cerrar, avisos del importador).
    pub notes: Vec<String>,
}

/// La operación que hizo fallar un lote (`index` cuenta desde 0) y por qué.
#[derive(Debug, Clone)]
pub struct BatchFailure {
    pub index: usize,
    pub op: &'static str,
    pub message: String,
}

/// Lote en ejecución sobre una copia del documento.
pub struct Batch<'a> {
    pub doc: Document,
    pub allowed: &'a AllowedDirs,
    ids: HashSet<String>,
}

impl<'a> Batch<'a> {
    pub fn new(doc: Document, allowed: &'a AllowedDirs) -> Self {
        let ids = doc.objects.iter().map(|o| o.id.clone()).collect();
        Self { doc, allowed, ids }
    }

    /// Ejecuta las operaciones en orden; la primera que falla aborta todo el lote.
    pub fn run(&mut self, ops: &[Op]) -> ToolResult<Vec<(&'static str, Effects)>> {
        self.run_steps(ops, |_| Ok(())).map_err(|f| {
            ToolError::new(format!(
                "ops[{}] ({}): {} No changes were applied.",
                f.index, f.op, f.message
            ))
        })
    }

    /// Como [`Batch::run`], pero llama a `before(i)` antes de cada operación (un `Err` aborta el
    /// lote: los scripts lo usan para el tope de tiempo) y dice **cuál** operación falló.
    pub fn run_steps(
        &mut self,
        ops: &[Op],
        mut before: impl FnMut(usize) -> Result<(), String>,
    ) -> Result<Vec<(&'static str, Effects)>, BatchFailure> {
        let mut out = Vec::with_capacity(ops.len());
        for (i, op) in ops.iter().enumerate() {
            let fail_at = |message: String| BatchFailure {
                index: i,
                op: op.name(),
                message,
            };
            before(i).map_err(fail_at)?;
            let effects = match op {
                Op::AddShape(p) => shapes::add_shape(self, p),
                Op::AddText(p) => text::add_text(self, p),
                Op::ImportSvg(p) => svg::import_svg(self, p),
                Op::Transform(p) => modify::transform(self, p),
                Op::Boolean(p) => modify::boolean(self, p),
                Op::Offset(p) => modify::offset(self, p),
                Op::Morph(p) => morph::morph(self, p),
                Op::Flatten(p) => flatten::flatten(self, p),
                Op::Close(p) => modify::close(self, p),
                Op::Delete(p) => modify::delete(self, p),
                Op::Duplicate(p) => modify::duplicate(self, p),
                Op::SetLayer(p) => modify::set_layer(self, p),
                Op::Simplify(p) => clean::simplify(self, p),
                Op::RemoveSmall(p) => clean::remove_small(self, p),
                Op::Bridges(p) => bridges::bridges(self, p),
                Op::Split(p) => split::split(self, p),
                Op::FillHoles(p) => clean::fill_holes(self, p),
                Op::PolarArray(p) => polar::polar_array(self, p),
                Op::Rename(p) => rename::rename(self, p),
                Op::Group(p) => group::group(self, p),
                Op::Ungroup(p) => group::ungroup(self, p),
            }
            .map_err(|e| fail_at(e.message().to_string()))?;
            if self.doc.objects.len() > MAX_OBJECTS {
                return Err(fail_at(format!(
                    "the document would exceed {MAX_OBJECTS} objects."
                )));
            }
            out.push((op.name(), effects));
        }
        Ok(out)
    }

    // --- ids -----------------------------------------------------------------------------

    /// Reserva el id que pide el agente o inventa uno legible (`base_1`, `base_2`...).
    pub fn claim_id(&mut self, wanted: Option<&str>, base: &str) -> ToolResult<String> {
        match wanted {
            Some(id) => {
                check_id(id)?;
                if self.ids.contains(id) {
                    fail!(
                        "The id '{id}' already exists. Pick another id, or omit id to let the server choose one."
                    );
                }
                self.ids.insert(id.to_string());
                Ok(id.to_string())
            }
            None => Ok(self.fresh_id(base)),
        }
    }

    pub fn fresh_id(&mut self, base: &str) -> String {
        let mut n = 1;
        loop {
            let id = format!("{base}_{n}");
            if !self.ids.contains(&id) {
                self.ids.insert(id.clone());
                return id;
            }
            n += 1;
        }
    }

    pub fn release_id(&mut self, id: &str) {
        self.ids.remove(id);
    }

    /// Índices (en `doc.objects`) de los objetos que nombran las referencias: un id de objeto, un
    /// id de grupo o un prefijo con `*`.
    pub fn targets(&self, refs: &[String]) -> ToolResult<Vec<usize>> {
        resolve_refs(&self.doc, refs, |r| {
            let sample: Vec<&str> = self
                .doc
                .objects
                .iter()
                .take(12)
                .map(|o| o.id.as_str())
                .collect();
            format!(
                "No object or group with id '{r}'. {}",
                if sample.is_empty() {
                    "The document has no objects.".to_string()
                } else {
                    format!(
                        "Existing ids{}: {}. Use tlaku_list_objects to see them all.",
                        if self.doc.objects.len() > sample.len() {
                            " (first 12)"
                        } else {
                            ""
                        },
                        sample.join(", ")
                    )
                }
            )
        })
    }

    pub fn push(&mut self, obj: DesignObject) {
        // Un objeto nuevo no hereda el relleno de origen de otro que tuvo el mismo id.
        self.doc.source_fills.remove(&obj.id);
        self.doc.objects.push(obj);
    }
}

/// Resuelve una lista de referencias (id de objeto, id de grupo o prefijo `"abc_*"`) a índices de
/// `doc.objects`, sin repetir. Es la resolución común de `apply_ops` y de las demás herramientas;
/// `missing` arma el mensaje cuando una referencia no existe.
pub fn resolve_refs(
    doc: &Document,
    refs: &[String],
    missing: impl Fn(&str) -> String,
) -> ToolResult<Vec<usize>> {
    if refs.is_empty() {
        fail!("The list of ids is empty.");
    }
    let mut out: Vec<usize> = Vec::new();
    let add = |i: usize, out: &mut Vec<usize>| {
        if !out.contains(&i) {
            out.push(i);
        }
    };
    for r in refs {
        let mut found = false;
        if let Some(prefix) = r.strip_suffix('*') {
            if prefix.is_empty() {
                fail!("Give a prefix before '*' (for example \"state_*\"), not just '*'.");
            }
            for (i, o) in doc.objects.iter().enumerate() {
                let hit = o.id.starts_with(prefix)
                    || o.group.as_deref().is_some_and(|g| g.starts_with(prefix));
                if hit {
                    found = true;
                    add(i, &mut out);
                }
            }
        } else if let Some(i) = doc.objects.iter().position(|o| o.id == *r) {
            found = true;
            add(i, &mut out);
        } else {
            for (i, o) in doc.objects.iter().enumerate() {
                if o.group.as_deref() == Some(r.as_str()) {
                    found = true;
                    add(i, &mut out);
                }
            }
        }
        if !found {
            return Err(ToolError::new(missing(r)));
        }
    }
    Ok(out)
}

pub fn check_id(id: &str) -> ToolResult<()> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if ok {
        Ok(())
    } else {
        Err(ToolError::new(format!(
            "Invalid id '{id}': use 1-64 characters from letters, digits, '_', '-' and '.'."
        )))
    }
}

/// Objeto nuevo con los valores por omisión del contrato.
pub fn new_object(id: String, layer: tlaku_core::Rgb, kind: ObjectKind) -> DesignObject {
    DesignObject {
        id,
        layer,
        transform: IDENTITY,
        kind,
        locked: false,
        hidden: false,
        group: None,
        priority: None,
        power_scale: None,
        shape: None,
        start: None,
        manual_tabs: Vec::new(),
        array: None,
    }
}

pub fn positive(name: &str, v: Option<f64>, hint: &str) -> ToolResult<f64> {
    match v {
        Some(v) if v.is_finite() && v > 0.0 && v <= 100_000.0 => Ok(v),
        Some(v) => Err(ToolError::new(format!(
            "{name} must be a number greater than 0 and at most 100000 mm (got {v})."
        ))),
        None => Err(ToolError::new(format!("{name} is required {hint}"))),
    }
}
