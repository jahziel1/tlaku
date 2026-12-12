//! `params` de un script: la declaración (siete tipos), su validación y el acotado de los valores.
//!
//! El script declara sus parámetros con `tlaku.script({ params: {...} })`; la interfaz arma el formulario con
//! esa declaración (`script_inspect`) y manda los valores (`script_run`). **Rust valida y acota** esos
//! valores contra la declaración antes de llamar a `run`: el script nunca ve un valor fuera de lo declarado
//! (sección 3.4 de `docs/diseno-scripts.md`).
//!
//! Reglas de acotado:
//! - `number`: finito y recortado a `min..=max`. `integer`: redondeado y recortado.
//! - `text`: se corta a `max_length` caracteres. `list`: arreglo (o texto con una línea por elemento); sin
//!   elementos vacíos; se corta a `max_items` y cada elemento a `max_length`.
//! - `bool`: tal cual. `choice`: debe ser un `value` de `options`, si no es un error.
//! - `layer`: nombre sin espacios sobrantes; vacío vale como el `default`.
//! - Un tipo equivocado (un texto donde va un número) es un error. Una clave que el script no declara se
//!   ignora (la interfaz recuerda valores de versiones anteriores del mismo script).
//! - Un valor que falta toma su `default`.

use crate::error::{ErrorKind, ScriptError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Parámetros por script.
pub const MAX_PARAMS: usize = 24;
const MAX_KEY: usize = 64;
const MAX_LABEL: usize = 120;
const MAX_OPTIONS: usize = 100;
/// Longitud por omisión de un `text` y de cada elemento de un `list`.
const DEFAULT_TEXT: usize = 200;
const MAX_TEXT: usize = 2000;
const DEFAULT_ITEMS: usize = 100;
const MAX_ITEMS: usize = 1000;
/// Nombre de capa más largo que se acepta.
const MAX_LAYER: usize = 100;

/// Una opción de un parámetro `choice`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
}

/// Lo propio de cada tipo de parámetro.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamSpec {
    Number {
        default: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        /// Solo una etiqueta (`mm`, `grados`).
        #[serde(skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
    Integer {
        default: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        min: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<i64>,
    },
    Text {
        default: String,
        max_length: usize,
    },
    List {
        default: Vec<String>,
        max_items: usize,
        max_length: usize,
    },
    Bool {
        default: bool,
    },
    Choice {
        default: String,
        options: Vec<ChoiceOption>,
    },
    Layer {
        default: String,
    },
}

/// Un parámetro declarado: su clave en `p`, su rótulo y su tipo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamDecl {
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    #[serde(flatten)]
    pub spec: ParamSpec,
}

fn bad(msg: impl Into<String>) -> ScriptError {
    ScriptError::new(ErrorKind::BadScript, msg)
}

/// Lee la declaración: `entries` es un arreglo de `{ key, type, label, ... }` (lo arma el preludio a partir de
/// `params`, respetando el orden en que el script los escribió).
pub fn parse_decls(entries: &Value) -> Result<Vec<ParamDecl>, ScriptError> {
    let Some(list) = entries.as_array() else {
        return Err(bad(
            "`params` must be an object: { name: { type, label, default } }.",
        ));
    };
    if list.len() > MAX_PARAMS {
        return Err(bad(format!(
            "A script declares at most {MAX_PARAMS} parameters ({} given).",
            list.len()
        )));
    }
    let mut out: Vec<ParamDecl> = Vec::with_capacity(list.len());
    for entry in list {
        let decl = parse_decl(entry)?;
        if out.iter().any(|d| d.key == decl.key) {
            return Err(bad(format!("Parameter `{}` is declared twice.", decl.key)));
        }
        out.push(decl);
    }
    Ok(out)
}

fn parse_decl(entry: &Value) -> Result<ParamDecl, ScriptError> {
    let obj = entry
        .as_object()
        .ok_or_else(|| bad("Each parameter must be an object: { type, label, default }."))?;
    let key = obj.get("key").and_then(Value::as_str).unwrap_or_default();
    if key.is_empty() || key.chars().count() > MAX_KEY {
        return Err(bad(format!(
            "A parameter name must have 1 to {MAX_KEY} characters."
        )));
    }
    let at = |msg: &str| bad(format!("Parameter `{key}`: {msg}"));
    let ty = obj.get("type").and_then(Value::as_str).ok_or_else(|| {
        at("`type` is required (number, integer, text, list, bool, choice or layer).")
    })?;
    let allowed: &[&str] = match ty {
        "number" => &["default", "min", "max", "step", "unit"],
        "integer" => &["default", "min", "max"],
        "text" => &["default", "max_length"],
        "list" => &["default", "max_items", "max_length"],
        "bool" => &["default"],
        "choice" => &["default", "options"],
        "layer" => &["default"],
        other => {
            return Err(at(&format!(
                "unknown type `{other}` (use number, integer, text, list, bool, choice or layer)."
            )));
        }
    };
    for field in obj.keys() {
        if !matches!(field.as_str(), "key" | "type" | "label" | "label_en")
            && !allowed.contains(&field.as_str())
        {
            return Err(at(&format!("unknown field `{field}` for type `{ty}`.")));
        }
    }
    let label = match obj.get("label") {
        None | Some(Value::Null) => key.to_string(),
        Some(Value::String(s)) if !s.trim().is_empty() && s.chars().count() <= MAX_LABEL => {
            s.clone()
        }
        Some(_) => {
            return Err(at(&format!(
                "`label` must be a text of 1 to {MAX_LABEL} characters."
            )));
        }
    };
    let label_en = opt_label(obj.get("label_en")).map_err(|m| at(&m))?;
    let spec = parse_spec(ty, obj).map_err(|m| at(&m))?;
    Ok(ParamDecl {
        key: key.to_string(),
        label,
        label_en,
        spec,
    })
}

fn opt_label(v: Option<&Value>) -> Result<Option<String>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() && s.chars().count() <= MAX_LABEL => {
            Ok(Some(s.clone()))
        }
        Some(_) => Err(format!(
            "`label_en` must be a text of 1 to {MAX_LABEL} characters."
        )),
    }
}

fn finite(obj: &Map<String, Value>, field: &str) -> Result<Option<f64>, String> {
    match obj.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("`{field}` must be a finite number.")),
    }
}

fn whole(obj: &Map<String, Value>, field: &str) -> Result<Option<i64>, String> {
    match finite(obj, field)? {
        None => Ok(None),
        Some(n) if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 => Ok(Some(n as i64)),
        Some(_) => Err(format!("`{field}` must be a whole number.")),
    }
}

fn size(
    obj: &Map<String, Value>,
    field: &str,
    default: usize,
    max: usize,
) -> Result<usize, String> {
    match whole(obj, field)? {
        None => Ok(default),
        Some(n) if (1..=max as i64).contains(&n) => Ok(n as usize),
        Some(_) => Err(format!("`{field}` must be between 1 and {max}.")),
    }
}

fn parse_spec(ty: &str, obj: &Map<String, Value>) -> Result<ParamSpec, String> {
    match ty {
        "number" => {
            let (min, max, step) = (
                finite(obj, "min")?,
                finite(obj, "max")?,
                finite(obj, "step")?,
            );
            if let (Some(a), Some(b)) = (min, max)
                && a > b
            {
                return Err("`min` is greater than `max`.".into());
            }
            if step.is_some_and(|s| s <= 0.0) {
                return Err("`step` must be greater than 0.".into());
            }
            let unit = match obj.get("unit") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if s.chars().count() <= 20 => Some(s.clone()),
                Some(_) => return Err("`unit` must be a text of up to 20 characters.".into()),
            };
            let default = match finite(obj, "default")? {
                Some(d) => d,
                None => 0.0_f64.max(min.unwrap_or(0.0)).min(max.unwrap_or(f64::MAX)),
            };
            if min.is_some_and(|m| default < m) || max.is_some_and(|m| default > m) {
                return Err("`default` is outside `min`..`max`.".into());
            }
            Ok(ParamSpec::Number {
                default,
                min,
                max,
                step,
                unit,
            })
        }
        "integer" => {
            let (min, max) = (whole(obj, "min")?, whole(obj, "max")?);
            if let (Some(a), Some(b)) = (min, max)
                && a > b
            {
                return Err("`min` is greater than `max`.".into());
            }
            let default = match whole(obj, "default")? {
                Some(d) => d,
                None => 0_i64.max(min.unwrap_or(0)).min(max.unwrap_or(i64::MAX)),
            };
            if min.is_some_and(|m| default < m) || max.is_some_and(|m| default > m) {
                return Err("`default` is outside `min`..`max`.".into());
            }
            Ok(ParamSpec::Integer { default, min, max })
        }
        "text" => {
            let max_length = size(obj, "max_length", DEFAULT_TEXT, MAX_TEXT)?;
            let default = match obj.get("default") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s.clone(),
                Some(_) => return Err("`default` must be a text.".into()),
            };
            if default.chars().count() > max_length {
                return Err(format!(
                    "`default` is longer than `max_length` ({max_length})."
                ));
            }
            Ok(ParamSpec::Text {
                default,
                max_length,
            })
        }
        "list" => {
            let max_items = size(obj, "max_items", DEFAULT_ITEMS, MAX_ITEMS)?;
            let max_length = size(obj, "max_length", DEFAULT_TEXT, MAX_TEXT)?;
            let default = match obj.get("default") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(a)) => {
                    let mut items = Vec::with_capacity(a.len());
                    for v in a {
                        items.push(
                            v.as_str()
                                .ok_or("`default` must be a list of texts.")?
                                .to_string(),
                        );
                    }
                    items
                }
                Some(_) => return Err("`default` must be a list of texts.".into()),
            };
            let cleaned = clean_list(default.clone(), usize::MAX, usize::MAX);
            if cleaned.len() > max_items {
                return Err(format!(
                    "`default` has more than `max_items` ({max_items}) elements."
                ));
            }
            if cleaned.iter().any(|s| s.chars().count() > max_length) {
                return Err(format!(
                    "An element of `default` is longer than `max_length` ({max_length})."
                ));
            }
            Ok(ParamSpec::List {
                default: cleaned,
                max_items,
                max_length,
            })
        }
        "bool" => match obj.get("default") {
            None | Some(Value::Null) => Ok(ParamSpec::Bool { default: false }),
            Some(Value::Bool(b)) => Ok(ParamSpec::Bool { default: *b }),
            Some(_) => Err("`default` must be true or false.".into()),
        },
        "choice" => {
            let raw = obj
                .get("options")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty() && a.len() <= MAX_OPTIONS)
                .ok_or_else(|| format!("`options` must be a list of 1 to {MAX_OPTIONS} items: [{{ value, label }}]."))?;
            let mut options: Vec<ChoiceOption> = Vec::with_capacity(raw.len());
            for o in raw {
                let o = o
                    .as_object()
                    .ok_or("Each option must be an object: { value, label }.")?;
                if let Some(extra) = o
                    .keys()
                    .find(|k| !matches!(k.as_str(), "value" | "label" | "label_en"))
                {
                    return Err(format!("unknown field `{extra}` in an option."));
                }
                let value = o
                    .get("value")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && s.chars().count() <= MAX_TEXT)
                    .ok_or("An option needs a `value` (non-empty text).")?
                    .to_string();
                if options.iter().any(|x| x.value == value) {
                    return Err(format!("The option `{value}` is repeated."));
                }
                let label = match o.get("label") {
                    None | Some(Value::Null) => value.clone(),
                    Some(Value::String(s))
                        if !s.trim().is_empty() && s.chars().count() <= MAX_LABEL =>
                    {
                        s.clone()
                    }
                    Some(_) => {
                        return Err(format!(
                            "The `label` of an option must be a text of 1 to {MAX_LABEL} characters."
                        ));
                    }
                };
                options.push(ChoiceOption {
                    value,
                    label,
                    label_en: opt_label(o.get("label_en"))?,
                });
            }
            let default = match obj.get("default") {
                None | Some(Value::Null) => options[0].value.clone(),
                Some(Value::String(s)) if options.iter().any(|o| &o.value == s) => s.clone(),
                Some(_) => return Err("`default` must be one of the option values.".into()),
            };
            Ok(ParamSpec::Choice { default, options })
        }
        "layer" => {
            let default = match obj.get("default") {
                Some(Value::String(s))
                    if !s.trim().is_empty() && s.trim().chars().count() <= MAX_LAYER =>
                {
                    s.trim().to_string()
                }
                _ => {
                    return Err(format!(
                        "`default` is required: the layer name (1 to {MAX_LAYER} characters)."
                    ));
                }
            };
            Ok(ParamSpec::Layer { default })
        }
        _ => unreachable!("el tipo se comprobó antes"),
    }
}

/// Quita espacios sobrantes y elementos vacíos, y corta a `max_items` elementos de `max_length` caracteres.
fn clean_list(items: Vec<String>, max_items: usize, max_length: usize) -> Vec<String> {
    items
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| truncate(&s, max_length))
        .take(max_items)
        .collect()
}

fn truncate(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((at, _)) => s[..at].to_string(),
        None => s.to_string(),
    }
}

impl ParamDecl {
    /// El valor por omisión, como lo recibe `run`.
    pub fn default_value(&self) -> Value {
        match &self.spec {
            ParamSpec::Number { default, .. } => json!(default),
            ParamSpec::Integer { default, .. } => json!(default),
            ParamSpec::Text { default, .. }
            | ParamSpec::Choice { default, .. }
            | ParamSpec::Layer { default } => json!(default),
            ParamSpec::List { default, .. } => json!(default),
            ParamSpec::Bool { default } => json!(default),
        }
    }

    /// Valida y acota `given` contra esta declaración.
    fn resolve(&self, given: &Value) -> Result<Value, String> {
        match &self.spec {
            ParamSpec::Number { min, max, .. } => {
                let n = given
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("expected a finite number.")?;
                Ok(json!(clamp(n, *min, *max)))
            }
            ParamSpec::Integer { min, max, .. } => {
                let n = given
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("expected a whole number.")?
                    .round();
                // Dentro del rango exacto de los enteros de JavaScript.
                let n = n.clamp(-9_007_199_254_740_991.0, 9_007_199_254_740_991.0) as i64;
                Ok(json!(
                    n.max(min.unwrap_or(i64::MIN)).min(max.unwrap_or(i64::MAX))
                ))
            }
            ParamSpec::Text { max_length, .. } => {
                let s = given.as_str().ok_or("expected a text.")?;
                Ok(json!(truncate(s, *max_length)))
            }
            ParamSpec::List {
                max_items,
                max_length,
                ..
            } => {
                let items: Vec<String> = match given {
                    Value::String(s) => s.lines().map(String::from).collect(),
                    Value::Array(a) => a
                        .iter()
                        .map(|v| {
                            v.as_str()
                                .map(String::from)
                                .ok_or("expected a list of texts.")
                        })
                        .collect::<Result<_, _>>()?,
                    _ => return Err("expected a list of texts.".into()),
                };
                Ok(json!(clean_list(items, *max_items, *max_length)))
            }
            ParamSpec::Bool { .. } => given
                .as_bool()
                .map(|b| json!(b))
                .ok_or_else(|| "expected true or false.".into()),
            ParamSpec::Choice { options, .. } => {
                let s = given.as_str().ok_or("expected one of the options.")?;
                if options.iter().any(|o| o.value == s) {
                    Ok(json!(s))
                } else {
                    let list: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
                    Err(format!(
                        "`{s}` is not one of the options ({}).",
                        list.join(", ")
                    ))
                }
            }
            ParamSpec::Layer { default } => {
                let s = given.as_str().ok_or("expected a layer name.")?.trim();
                Ok(json!(if s.is_empty() {
                    default.clone()
                } else {
                    truncate(s, MAX_LAYER)
                }))
            }
        }
    }
}

fn clamp(n: f64, min: Option<f64>, max: Option<f64>) -> f64 {
    let n = min.map_or(n, |m| n.max(m));
    max.map_or(n, |m| n.min(m))
}

/// Los valores que recibe `run(p)`: uno por parámetro declarado, validado y acotado; los que faltan toman su
/// `default`. Las claves que el script no declara se ignoran. Un tipo equivocado o una opción desconocida es un
/// error [`ErrorKind::BadParam`] que nombra el parámetro.
pub fn resolve_values(
    decls: &[ParamDecl],
    given: &Map<String, Value>,
) -> Result<Map<String, Value>, ScriptError> {
    let mut out = Map::new();
    for d in decls {
        let value = match given.get(&d.key) {
            None | Some(Value::Null) => d.default_value(),
            Some(v) => d.resolve(v).map_err(|detail| {
                ScriptError::new(
                    ErrorKind::BadParam {
                        name: d.key.clone(),
                    },
                    format!("Parameter `{}`: {detail}", d.key),
                )
            })?,
        };
        out.insert(d.key.clone(), value);
    }
    Ok(out)
}
