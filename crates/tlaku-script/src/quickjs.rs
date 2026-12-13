//! El motor con QuickJS (`rquickjs`). Todo lo que toca el motor está en este archivo.
//!
//! Cada corrida crea un `Runtime` y un contexto **nuevos** en un hilo propio (si el motor entrara
//! en pánico, solo cae ese hilo) y los tira al terminar: no se conserva nada entre corridas.
//!
//! Qué hay dentro del contexto (lista blanca; `globals_are_exactly_this` en las pruebas):
//! los objetos base de JavaScript (`Object`, `Array`, `String`, `Number`, `Math`, `Symbol`, errores,
//! `Reflect`...), `RegExp`, `JSON`, `Map`/`Set` y arreglos tipados. **No** se cargan `Date`,
//! `Proxy`, `Promise`, `WeakRef`, `DOMException` ni `Performance`, ni hay cargador de módulos.
//!
//! **`Eval` sí se carga** (hallazgo de S1-0): QuickJS evalúa el archivo del usuario con la misma
//! pieza que el `eval` de JavaScript, y sin ella `JS_Eval` falla con «eval is not supported». Por eso
//! el preludio (`prelude.js`) cierra por dentro todos los caminos que un script tendría para
//! llegar a `eval` y a los constructores de `Function`, y una prueba los recorre.

use crate::engine::{EngineInput, EngineOutput, RegisteredOp, ScriptEngine, ScriptMeta};
use crate::error::{ErrorKind, ScriptError};
use crate::limits::Limits;
use crate::params::{self, ParamDecl};
use rquickjs::context::{EvalOptions, intrinsic};
use rquickjs::{Context, Ctx, Exception, Function, Object, Runtime, Value};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tlaku_mcp::design_ops::{MeasureText, measure_text, parse_op};

const PRELUDE: &str = include_str!("prelude.js");
/// Nombre con el que el motor conoce el código del usuario (sale en las pilas de error).
const SCRIPT_FILE: &str = "script.js";
const PRELUDE_FILE: &str = "tlaku-prelude.js";
/// Pila nativa del hilo del motor (la del motor, `Limits::stack_bytes`, es mucho menor).
const THREAD_STACK: usize = 8 * 1024 * 1024;
/// Llamadas a `tlaku.measure.text` por corrida y largo del texto que se mide.
const MAX_MEASURES: usize = 500;
const MAX_MEASURE_CHARS: usize = 2000;
/// `tlaku.doc.outline`: puntos que puede devolver una llamada y todas las de una corrida.
pub const MAX_OUTLINE_POINTS_CALL: usize = 100_000;
pub const MAX_OUTLINE_POINTS_RUN: usize = 200_000;
/// Tolerancia de aplanado de `outline` (mm; por omisión 0,1, ver el preludio): mínimo y máximo que se aceptan.
pub const OUTLINE_TOL_MIN_MM: f64 = 0.01;
pub const OUTLINE_TOL_MAX_MM: f64 = 10.0;

/// QuickJS detrás del trait [`ScriptEngine`].
#[derive(Debug, Default, Clone, Copy)]
pub struct QuickJsEngine;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Inspect,
    Run,
}

impl ScriptEngine for QuickJsEngine {
    fn inspect(&self, source: &str, limits: &Limits) -> Result<ScriptMeta, ScriptError> {
        let input = EngineInput {
            doc_json: json!({"layers": [], "objects": [], "selection": [], "bounds_mm": null})
                .to_string(),
            object_ids: HashSet::new(),
            group_ids: HashSet::new(),
            values: serde_json::Map::new(),
            document: None,
            bed_mm: None,
        };
        execute(Mode::Inspect, source, &input, limits).map(|o| o.meta)
    }

    fn run(
        &self,
        source: &str,
        input: &EngineInput,
        limits: &Limits,
    ) -> Result<EngineOutput, ScriptError> {
        execute(Mode::Run, source, input, limits)
    }
}

fn internal(msg: impl std::fmt::Display) -> ScriptError {
    ScriptError::new(ErrorKind::Internal, msg.to_string())
}

fn execute(
    mode: Mode,
    source: &str,
    input: &EngineInput,
    limits: &Limits,
) -> Result<EngineOutput, ScriptError> {
    if source.len() > limits.max_source_bytes {
        return Err(ScriptError::new(
            ErrorKind::TooBig {
                what: "script",
                max_bytes: limits.max_source_bytes,
            },
            format!(
                "The script is larger than {} KiB.",
                limits.max_source_bytes / 1024
            ),
        ));
    }
    std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .name("tlaku-script".into())
            .stack_size(THREAD_STACK)
            .spawn_scoped(scope, || in_thread(mode, source, input, limits))
            .map_err(internal)?;
        handle
            .join()
            .unwrap_or_else(|_| Err(internal("the script engine stopped unexpectedly")))
    })
}

/// Lo que comparten las funciones nativas de una corrida.
struct State {
    ops: Vec<RegisteredOp>,
    /// Ids ya usados: los del diseño y los que el script ha pedido o recibido.
    used: HashSet<String>,
    groups: HashSet<String>,
    next_id: usize,
    bytes: usize,
    max_ops: usize,
    max_bytes: usize,
    /// Los `params` que el script declaró (los valida `params::parse_decls` al llamar a `tlaku.script`).
    params: Option<Vec<ParamDecl>>,
    measures: usize,
    /// El diseño (solo lectura) para `tlaku.doc.outline`; `None` al inspeccionar.
    document: Option<Arc<tlaku_doc::Document>>,
    /// Puntos que `outline` ya entregó en esta corrida.
    outline_points: usize,
    /// Cama de la máquina activa, ya revisada (`tlaku.doc.bed_mm`).
    bed_mm: Option<[f64; 2]>,
}

impl State {
    fn fresh(&mut self) -> String {
        loop {
            self.next_id += 1;
            let id = format!("s_{}", self.next_id);
            if self.used.insert(id.clone()) {
                return id;
            }
        }
    }

    /// Asigna el id de lo que la operación crea (el script lo necesita **antes** de que Rust aplique
    /// el lote) y devuelve lo que `tlaku.ops.*` le devuelve al script (JSON).
    fn assign_ids(&mut self, name: &str, v: &mut Json) -> Json {
        let Some(obj) = v.as_object_mut() else {
            return Json::Null;
        };
        let own = |obj: &mut serde_json::Map<String, Json>, field: &str, st: &mut State| -> Json {
            match obj.get(field) {
                None | Some(Json::Null) => {
                    let id = st.fresh();
                    obj.insert(field.to_string(), json!(id));
                    json!(id)
                }
                Some(Json::String(s)) => {
                    st.used.insert(s.clone());
                    json!(s)
                }
                // Un tipo equivocado: lo dirá `parse_op` con su mensaje.
                Some(_) => Json::Null,
            }
        };
        match name {
            "add_shape" | "add_text" | "import_svg" => own(obj, "id", self),
            "boolean" | "offset" => own(obj, "result", self),
            "duplicate" => self.assign_duplicate(obj),
            // Los ids nuevos quedan reservados para que `fresh` no los repita.
            "rename" => {
                if let Some(Json::Object(map)) = obj.get("map") {
                    for s in map.values().filter_map(Json::as_str) {
                        self.used.insert(s.to_string());
                    }
                }
                Json::Null
            }
            _ => Json::Null,
        }
    }

    /// `duplicate` con `count` 1 sobre objetos sueltos que el script ya conoce: se le dan ids propios
    /// para poder encadenar. Con `count` mayor, o con ids de grupo o desconocidos, devuelve `null`.
    fn assign_duplicate(&mut self, obj: &mut serde_json::Map<String, Json>) -> Json {
        let count = obj.get("count").and_then(Json::as_u64).unwrap_or(1);
        if count != 1 {
            return Json::Null;
        }
        if let Some(given) = obj.get("new_ids") {
            return match given {
                Json::String(s) => {
                    self.used.insert(s.clone());
                    json!(s)
                }
                Json::Array(a) => {
                    for s in a.iter().filter_map(Json::as_str) {
                        self.used.insert(s.to_string());
                    }
                    given.clone()
                }
                _ => Json::Null,
            };
        }
        let (single, ids): (bool, Vec<String>) = match obj.get("ids") {
            Some(Json::String(s)) => (true, vec![s.clone()]),
            Some(Json::Array(a)) => (
                false,
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect(),
            ),
            _ => return Json::Null,
        };
        // Solo ids de objetos sueltos (no de grupo) y que existan o los haya creado el script.
        if ids.is_empty()
            || !ids
                .iter()
                .all(|i| self.used.contains(i) && !self.groups.contains(i))
        {
            return Json::Null;
        }
        let fresh: Vec<String> = ids.iter().map(|_| self.fresh()).collect();
        obj.insert("new_ids".into(), json!(fresh));
        if single {
            json!(fresh[0])
        } else {
            json!(fresh)
        }
    }
}

/// Lanza un error de JavaScript con un código que la app traduce.
fn throw_coded<'js>(
    ctx: &Ctx<'js>,
    code: &str,
    message: &str,
    data: Option<Json>,
) -> rquickjs::Error {
    let make = || -> rquickjs::Result<rquickjs::Error> {
        let ex = Exception::from_message(ctx.clone(), message)?;
        ex.as_object().set("code", code)?;
        if let Some(d) = data {
            ex.as_object().set("data", ctx.json_parse(d.to_string())?)?;
        }
        Ok(ex.throw())
    };
    make().unwrap_or_else(|e| e)
}

fn in_thread(
    mode: Mode,
    source: &str,
    input: &EngineInput,
    limits: &Limits,
) -> Result<EngineOutput, ScriptError> {
    let started = Instant::now();
    let budget = match mode {
        Mode::Inspect => limits.inspect_time,
        Mode::Run => limits.run_time,
    };
    let deadline = started + budget;
    let timed_out = Arc::new(AtomicBool::new(false));

    let rt = Runtime::new().map_err(internal)?;
    rt.set_memory_limit(limits.memory_bytes);
    rt.set_max_stack_size(limits.stack_bytes);
    {
        let flag = timed_out.clone();
        let cancel = limits.cancel.clone();
        rt.set_interrupt_handler(Some(Box::new(move || {
            if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
                flag.store(true, Ordering::Relaxed);
                true
            } else {
                false
            }
        })));
    }
    let ctx = Context::builder()
        .with::<intrinsic::Eval>()
        .with::<intrinsic::RegExpCompiler>()
        .with::<intrinsic::RegExp>()
        .with::<intrinsic::Json>()
        .with::<intrinsic::MapSet>()
        .with::<intrinsic::TypedArrays>()
        // Solo para que la sintaxis `async` no deje objetos sin liberar (QuickJS lo exige); el preludio
        // borra la global `Promise` y nunca se ejecutan trabajos pendientes, así que nada es asíncrono.
        .with::<intrinsic::Promise>()
        .build(&rt)
        .map_err(internal)?;

    let state = Rc::new(RefCell::new(State {
        ops: Vec::new(),
        used: input.object_ids.clone(),
        groups: input.group_ids.clone(),
        next_id: 0,
        bytes: 0,
        max_ops: limits.max_ops,
        max_bytes: limits.max_ops_bytes,
        params: None,
        measures: 0,
        document: input.document.clone(),
        outline_points: 0,
        bed_mm: input.bed_mm.and_then(crate::engine::sane_bed),
    }));

    let meta = ctx.with(|ctx| {
        drive(&ctx, mode, source, input, &state)
            .map_err(|e| to_script_error(&ctx, e, &timed_out, budget, limits))
    })?;
    // Las funciones nativas guardaban el estado; ya no hay nada de JavaScript vivo que lo use.
    let ops = std::mem::take(&mut state.borrow_mut().ops);
    Ok(EngineOutput {
        meta,
        ops,
        elapsed: started.elapsed(),
    })
}

fn drive<'js>(
    ctx: &Ctx<'js>,
    mode: Mode,
    source: &str,
    input: &EngineInput,
    state: &Rc<RefCell<State>>,
) -> Result<ScriptMeta, Failure> {
    let native = Object::new(ctx.clone())?;
    {
        let st = state.clone();
        native.set(
            "op",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>, name: String, json: String, stack: String| {
                    register_op(&ctx, &st, &name, &json, &stack)
                },
            )?,
        )?;
        let doc_json = input.doc_json.clone();
        native.set("doc", Function::new(ctx.clone(), move || doc_json.clone())?)?;
        let st = state.clone();
        native.set(
            "params",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, json: String| {
                register_params(&ctx, &st, &json)
            })?,
        )?;
        let st = state.clone();
        native.set(
            "outline",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>, id: String, tol_mm: f64| outline(&ctx, &st, &id, tol_mm),
            )?,
        )?;
        let st = state.clone();
        native.set(
            "bed",
            Function::new(ctx.clone(), move || json!(st.borrow().bed_mm).to_string())?,
        )?;
        let st = state.clone();
        native.set(
            "measure",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, json: String| {
                measure(&ctx, &st, &json)
            })?,
        )?;
    }

    let mut opts = EvalOptions::default();
    opts.global = true;
    opts.strict = true;
    opts.filename = Some(PRELUDE_FILE.to_string());
    let factory: Function = ctx.eval_with_options(PRELUDE, opts)?;
    let internals: Object = factory.call((native,))?;

    let mut opts = EvalOptions::default();
    opts.global = true;
    opts.strict = true;
    opts.filename = Some(SCRIPT_FILE.to_string());
    let _: Value = ctx.eval_with_options(source, opts)?;

    let def: Option<String> = internals.get::<_, Function>("def")?.call(())?;
    let Some(def) = def else {
        return Err(Failure::Script(ScriptError::new(
            ErrorKind::NoScript,
            "The file does not call tlaku.script({ ... }).",
        )));
    };
    let raw: RawDef = serde_json::from_str(&def).map_err(|e| Failure::Script(internal(e)))?;
    let meta = ScriptMeta {
        api: raw.api,
        name: raw.name,
        description: raw.description,
        name_en: raw.name_en,
        description_en: raw.description_en,
        params: state.borrow_mut().params.take().unwrap_or_default(),
    };
    if mode == Mode::Run {
        // Rust valida y acota los valores del formulario: `run` nunca ve algo fuera de lo declarado.
        let values =
            params::resolve_values(&meta.params, &input.values).map_err(Failure::Script)?;
        let json = Json::Object(values).to_string();
        internals
            .get::<_, Function>("run")?
            .call::<_, ()>((json,))?;
    }
    Ok(meta)
}

/// Lo que el preludio devuelve de `def()` (los `params` los guarda `register_params`).
#[derive(serde::Deserialize)]
struct RawDef {
    api: u64,
    name: String,
    description: String,
    #[serde(default)]
    name_en: Option<String>,
    #[serde(default)]
    description_en: Option<String>,
}

/// `native.params(json)`: valida la declaración de `params` al llamar a `tlaku.script` (el error sale en
/// la línea de esa llamada) y la guarda para armar el formulario y acotar los valores.
fn register_params<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<RefCell<State>>,
    json: &str,
) -> rquickjs::Result<()> {
    let value: Json = serde_json::from_str(json).map_err(|e| {
        throw_coded(
            ctx,
            "bad_script",
            &format!("`params` is not valid: {e}."),
            None,
        )
    })?;
    let decls = params::parse_decls(&value)
        .map_err(|e| throw_coded(ctx, "bad_script", &e.message, None))?;
    state.borrow_mut().params = Some(decls);
    Ok(())
}

/// `native.measure(json)`: `tlaku.measure.text`. Solo lee: mide con el mismo motor de texto que `add_text`.
fn measure<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<RefCell<State>>,
    json: &str,
) -> rquickjs::Result<String> {
    let mut st = state.borrow_mut();
    st.measures += 1;
    if st.measures > MAX_MEASURES {
        return Err(throw_coded(
            ctx,
            "measure",
            &format!("tlaku.measure.text was called more than {MAX_MEASURES} times."),
            None,
        ));
    }
    drop(st);
    let v: Json = serde_json::from_str(json)
        .map_err(|e| throw_coded(ctx, "measure", &format!("tlaku.measure.text: {e}."), None))?;
    let text = v.get("text").and_then(Json::as_str).unwrap_or_default();
    if text.chars().count() > MAX_MEASURE_CHARS {
        return Err(throw_coded(
            ctx,
            "measure",
            &format!("tlaku.measure.text: the text is longer than {MAX_MEASURE_CHARS} characters."),
            None,
        ));
    }
    let num = |k: &str| v.get(k).and_then(Json::as_f64);
    let mut m = MeasureText {
        text: text.to_string(),
        font: v.get("font").and_then(Json::as_str).map(String::from),
        size_mm: num("size_mm").unwrap_or(f64::NAN),
        bold: v.get("bold").and_then(Json::as_bool).unwrap_or(false),
        italic: v.get("italic").and_then(Json::as_bool).unwrap_or(false),
        letter_spacing_mm: num("letter_spacing_mm").unwrap_or(0.0),
        ..MeasureText::default()
    };
    m.set_text_options(v.get("direction"), v.get("kerning"))
        .map_err(|e| {
            throw_coded(
                ctx,
                "measure",
                &format!("tlaku.measure.text: {}", e.message()),
                None,
            )
        })?;
    let (w, h) = measure_text(&m).map_err(|e| {
        throw_coded(
            ctx,
            "measure",
            &format!("tlaku.measure.text: {}", e.message()),
            None,
        )
    })?;
    Ok(json!({ "w_mm": w, "h_mm": h }).to_string())
}

/// `native.outline(id, tol_mm)`: `tlaku.doc.outline`. Solo lee: aplana los contornos del objeto (o de
/// todos los de un grupo) con la tolerancia, en mm y con Y hacia arriba, y los devuelve como JSON
/// `[{ "closed": bool, "points": [[x, y], ...] }, ...]`; `null` si el id no existe.
fn outline<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<RefCell<State>>,
    id: &str,
    tol_mm: f64,
) -> rquickjs::Result<String> {
    let fail = |msg: String| throw_coded(ctx, "outline", &msg, None);
    if !tol_mm.is_finite() || tol_mm <= 0.0 {
        return Err(fail(
            "tlaku.doc.outline: `tol_mm` must be a number greater than 0.".into(),
        ));
    }
    let tol = tol_mm.clamp(OUTLINE_TOL_MIN_MM, OUTLINE_TOL_MAX_MM);
    let (doc, used) = {
        let st = state.borrow();
        (st.document.clone(), st.outline_points)
    };
    let Some(doc) = doc else {
        return Ok("null".into());
    };
    // Un id de objeto, o un id de grupo (todos sus objetos).
    let mut objects: Vec<&tlaku_doc::DesignObject> =
        doc.objects.iter().filter(|o| o.id == id).collect();
    if objects.is_empty() {
        objects = doc
            .objects
            .iter()
            .filter(|o| o.group.as_deref() == Some(id))
            .collect();
    }
    if objects.is_empty() {
        return Ok("null".into());
    }
    let round = |v: f64| (v * 10_000.0).round() / 10_000.0;
    let mut contours = Vec::new();
    let mut points = 0usize;
    for obj in objects {
        for curve in obj.curves() {
            for pl in curve.flatten(tol) {
                points += pl.points.len();
                if points > MAX_OUTLINE_POINTS_CALL {
                    return Err(fail(format!(
                        "tlaku.doc.outline: the outline of '{id}' has more than {MAX_OUTLINE_POINTS_CALL} points; raise `tol_mm`."
                    )));
                }
                if used + points > MAX_OUTLINE_POINTS_RUN {
                    return Err(fail(format!(
                        "tlaku.doc.outline: more than {MAX_OUTLINE_POINTS_RUN} points in one run; raise `tol_mm` or ask for fewer outlines."
                    )));
                }
                contours.push(json!({
                    "closed": pl.closed,
                    "points": pl.points.iter().map(|p| [round(p.x), round(p.y)]).collect::<Vec<_>>(),
                }));
            }
        }
    }
    state.borrow_mut().outline_points += points;
    Ok(Json::Array(contours).to_string())
}

/// `native.op(name, json, stack)`: registra una operación del script (ver `State::assign_ids`).
fn register_op<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<RefCell<State>>,
    name: &str,
    json: &str,
    stack: &str,
) -> rquickjs::Result<String> {
    let mut st = state.borrow_mut();
    if st.ops.len() >= st.max_ops {
        let msg = format!("More than {} operations: split the work.", st.max_ops);
        return Err(throw_coded(
            ctx,
            "ops_limit",
            &msg,
            Some(json!({"max": st.max_ops})),
        ));
    }
    st.bytes += json.len();
    if st.bytes > st.max_bytes {
        let msg = format!(
            "The operations are larger than {} MiB.",
            st.max_bytes / (1024 * 1024)
        );
        return Err(throw_coded(
            ctx,
            "ops_bytes",
            &msg,
            Some(json!({"max_bytes": st.max_bytes})),
        ));
    }
    let mut value: Json = serde_json::from_str(json).map_err(|e| {
        throw_coded(
            ctx,
            "bad_op",
            &format!("The operation is not valid JSON: {e}."),
            None,
        )
    })?;
    if name == "import_svg" {
        // Un script no toca el disco: solo importa SVG que lleva dentro como texto.
        if value.get("path").is_some_and(|p| !p.is_null()) {
            return Err(throw_coded(
                ctx,
                "bad_op",
                "tlaku.ops.importSvg: `path` is not allowed in a script (scripts do not read files); give the markup in `svg`.",
                None,
            ));
        }
        if !value.get("svg").is_some_and(Json::is_string) {
            return Err(throw_coded(
                ctx,
                "bad_op",
                "tlaku.ops.importSvg: give the SVG markup as a text in `svg`.",
                None,
            ));
        }
    }
    let returned = st.assign_ids(name, &mut value);
    let index = st.ops.len();
    let op = parse_op(index, &value).map_err(|e| throw_coded(ctx, "bad_op", e.message(), None))?;
    let (line, column) = frame_position(stack, SCRIPT_FILE);
    st.ops.push(RegisteredOp { op, line, column });
    Ok(returned.to_string())
}

/// Línea y columna del primer cuadro de la pila que está en el código del usuario.
pub(crate) fn frame_position(stack: &str, file: &str) -> (Option<u32>, Option<u32>) {
    let needle = format!("{file}:");
    for frame in stack.lines() {
        let Some(at) = frame.find(&needle) else {
            continue;
        };
        let rest = &frame[at + needle.len()..];
        let mut nums = rest.split(|c: char| !c.is_ascii_digit());
        let line = nums.next().and_then(|s| s.parse::<u32>().ok());
        if line.is_none() {
            continue;
        }
        let column = nums.next().and_then(|s| s.parse::<u32>().ok());
        return (line, column);
    }
    (None, None)
}

/// Por qué falló una corrida antes de convertirlo en [`ScriptError`].
enum Failure {
    Engine(rquickjs::Error),
    Script(ScriptError),
}

impl From<rquickjs::Error> for Failure {
    fn from(e: rquickjs::Error) -> Self {
        Failure::Engine(e)
    }
}

fn to_script_error<'js>(
    ctx: &Ctx<'js>,
    failure: Failure,
    timed_out: &AtomicBool,
    budget: std::time::Duration,
    limits: &Limits,
) -> ScriptError {
    let err = match failure {
        Failure::Script(e) => return e,
        Failure::Engine(e) => e,
    };
    let limit_ms = u64::try_from(budget.as_millis()).unwrap_or(u64::MAX);
    let thrown = matches!(err, rquickjs::Error::Exception).then(|| ctx.catch());
    let caught = thrown.map(|v| Caught::read(&v)).unwrap_or_default();
    let (line, column) = caught
        .stack
        .as_deref()
        .map(|s| frame_position(s, SCRIPT_FILE))
        .unwrap_or((None, None));
    if timed_out.load(Ordering::Relaxed) {
        return ScriptError::new(
            ErrorKind::Timeout { limit_ms },
            format!(
                "The script took more than {} s and was stopped.",
                limit_ms as f64 / 1000.0
            ),
        )
        .at(line, column);
    }
    if matches!(err, rquickjs::Error::Allocation) || caught.nothing {
        return memory_error(limits, line, column);
    }
    if !matches!(err, rquickjs::Error::Exception) {
        return internal(err);
    }
    let message = caught
        .message
        .clone()
        .unwrap_or_else(|| "unknown error".into());
    let kind = match caught.code.as_deref() {
        Some("script_twice") => ErrorKind::ScriptTwice,
        Some("bad_script") => ErrorKind::BadScript,
        Some("bad_op") => ErrorKind::BadOp,
        Some("ops_limit") => ErrorKind::TooManyOps {
            max: limits.max_ops,
        },
        Some("ops_bytes") => ErrorKind::TooBig {
            what: "operations",
            max_bytes: limits.max_ops_bytes,
        },
        Some("api_too_new") => ErrorKind::ApiTooNew {
            api: caught.api.unwrap_or(0),
            max: caught.api_max.unwrap_or(1),
        },
        _ if message.contains("out of memory") => return memory_error(limits, line, column),
        _ if message.contains("call stack size") || message.contains("stack overflow") => {
            ErrorKind::Stack
        }
        _ if caught.name.as_deref() == Some("SyntaxError") => ErrorKind::Syntax,
        _ => ErrorKind::Runtime,
    };
    let message = match &caught.name {
        Some(n) if matches!(kind, ErrorKind::Runtime | ErrorKind::Syntax) && n != "Error" => {
            format!("{n}: {message}")
        }
        _ => message,
    };
    ScriptError::new(kind, message).at(line, column)
}

fn memory_error(limits: &Limits, line: Option<u32>, column: Option<u32>) -> ScriptError {
    let limit_mib = (limits.memory_bytes / (1024 * 1024)) as u64;
    ScriptError::new(
        ErrorKind::Memory { limit_mib },
        format!("The script used more than {limit_mib} MiB of memory and was stopped."),
    )
    .at(line, column)
}

/// Lo que se lee de un valor lanzado.
#[derive(Default)]
struct Caught {
    name: Option<String>,
    message: Option<String>,
    stack: Option<String>,
    code: Option<String>,
    api: Option<u64>,
    api_max: Option<u64>,
    /// No se lanzó ningún valor: así falla QuickJS cuando ni siquiera puede crear el error (memoria).
    nothing: bool,
}

impl Caught {
    fn read(v: &Value<'_>) -> Self {
        let Some(obj) = v.as_object() else {
            // `throw "texto"`: se muestra tal cual.
            let message = v.as_string().and_then(|s| s.to_string().ok());
            return Self {
                message,
                nothing: v.is_undefined() || v.is_null(),
                ..Self::default()
            };
        };
        let get = |k: &str| obj.get::<_, Option<String>>(k).ok().flatten();
        let data = obj.get::<_, Option<Object>>("data").ok().flatten();
        Self {
            name: get("name"),
            message: get("message"),
            stack: get("stack"),
            code: get("code"),
            api: data
                .as_ref()
                .and_then(|d| d.get::<_, Option<u64>>("api").ok().flatten()),
            api_max: data
                .as_ref()
                .and_then(|d| d.get::<_, Option<u64>>("max").ok().flatten()),
            nothing: false,
        }
    }
}
