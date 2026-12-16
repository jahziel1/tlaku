//! Funciones OpenType y ejes de fuentes variables: qué trae cada fuente y cómo se pasan a
//! HarfBuzz.
//!
//! - [`font_capabilities`] lee las tablas GSUB/GPOS y `fvar` de la cara elegida y devuelve solo
//!   lo que la fuente realmente declara (para que la interfaz no ofrezca lo que no existe), con
//!   una vista previa de cada función encendida y apagada.
//! - [`selected_features`] y [`selected_variations`] convierten lo guardado en el objeto de
//!   texto a los tipos de `harfrust`.

use crate::face::Face;
use crate::layout::outline;
use crate::library::FontLibrary;
use crate::spec::{FontAxis, FontFeature, TextSpec};
use harfrust::Feature;
use harfrust::font::Variation;
use serde::Serialize;
use skrifa::raw::types::Tag;
use tlaku_core::bezpath::BezPath;
use tlaku_i18n::tr;

/// Tamaño (mm) de las muestras de vista previa.
const PREVIEW_SIZE_MM: f64 = 10.0;
/// Funciones que HarfBuzz enciende sin que nadie lo pida.
const DEFAULT_ON: [&str; 4] = ["liga", "clig", "calt", "kern"];
/// Funciones de uso directo (el resto de GSUB/GPOS —`ccmp`, `locl`, marcas...— las aplica el
/// motor solo y no se ofrecen). Además de `ssNN` y `cvNN`.
const USER_FEATURES: [&str; 20] = [
    "liga", "clig", "dlig", "calt", "kern", "salt", "swsh", "cswh", "smcp", "c2sc", "pcap", "c2pc",
    "lnum", "onum", "tnum", "pnum", "frac", "zero", "case", "sups",
];
const USER_FEATURES_MORE: [&str; 3] = ["subs", "ordn", "afrc"];
/// Muestras de varias letras que suelen cambiar con ligaduras, kerning o fracciones.
const MULTI_SAMPLES: [&str; 26] = [
    "fi", "fl", "ff", "ffi", "ffl", "fj", "ft", "Th", "st", "ct", "tt", "ab", "AB", "AV", "AT",
    "To", "Wa", "Ye", "LT", "Va", "1/2", "3/4", "1/4", "ae", "oe", "AE",
];
/// Caracteres que se prueban uno a uno para armar la muestra de una función.
const SINGLE_SAMPLES: &str = "aAbBcCdDeEfFgGhHiIjJkKlLmMnNoOpPqQrRsStTuUvVwWxXyYzZ0123456789&@?";
/// Muestra de reserva cuando la función no cambia nada en las anteriores.
const FALLBACK_SAMPLE: &str = "Aa Rg 123";
/// Máximo de fragmentos en una muestra.
const MAX_SAMPLE_PARTS: usize = 5;

/// Etiqueta de cuatro caracteres ASCII imprimibles.
pub(crate) fn parse_tag(s: &str) -> Option<Tag> {
    let b = s.as_bytes();
    (b.len() == 4 && b.iter().all(|c| (0x20..=0x7e).contains(c)))
        .then(|| Tag::new(&[b[0], b[1], b[2], b[3]]))
}

/// Las funciones del objeto en el tipo de `harfrust` (las de etiqueta inválida se descartan;
/// `outline` ya las rechazó antes).
pub(crate) fn selected_features(features: &[FontFeature]) -> Vec<Feature> {
    features
        .iter()
        .filter_map(|f| Some(Feature::new(parse_tag(&f.tag)?, f.value, ..)))
        .collect()
}

pub(crate) fn selected_variations(axes: &[FontAxis]) -> Vec<Variation> {
    axes.iter()
        .filter_map(|a| {
            Some(Variation {
                tag: parse_tag(&a.tag)?,
                value: a.value,
            })
        })
        .collect()
}

fn is_user_feature(tag: &str) -> bool {
    if USER_FEATURES.contains(&tag) || USER_FEATURES_MORE.contains(&tag) {
        return true;
    }
    let numbered = |prefix: &str, max: u32| {
        tag.strip_prefix(prefix)
            .filter(|n| n.len() == 2 && n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|n| (1..=max).contains(&n))
    };
    numbered("ss", 20) || numbered("cv", 99)
}

/// Una función OpenType que la fuente declara.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeatureInfo {
    pub tag: String,
    /// Nombre que la fuente da a la función (los conjuntos estilísticos `ssNN` lo traen en su
    /// tabla `name`); `None` si no lo declara.
    pub name: Option<String>,
    /// Encendida sin que nadie lo pida (`liga`, `kern`...).
    pub default_on: bool,
    /// Texto de la vista previa: letras que la función cambia en esta fuente.
    pub sample: String,
    /// ¿La muestra sale distinta con la función encendida y apagada? Si no, la función existe
    /// pero ninguna letra de las probadas la usa.
    pub changes: bool,
    /// Muestra con la función encendida (curvas en mm, tamaño 10 mm, origen en la línea base).
    pub on: Vec<BezPath>,
    /// Muestra con la función apagada.
    pub off: Vec<BezPath>,
}

/// Eje de una fuente variable.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AxisInfo {
    pub tag: String,
    /// Nombre que da la fuente al eje, si lo trae.
    pub name: Option<String>,
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

/// Instancia con nombre de una fuente variable (por ejemplo «Bold Condensed»).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstanceInfo {
    pub name: String,
    pub coords: Vec<FontAxis>,
}

/// Lo que ofrece una cara: funciones y ejes. Todo vacío para las fuentes de una línea.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct FontCapabilities {
    pub features: Vec<FeatureInfo>,
    pub axes: Vec<AxisInfo>,
    pub instances: Vec<InstanceInfo>,
}

/// Función hallada en la fuente, antes de generar su vista previa.
struct Probe {
    tag: String,
    name: Option<String>,
    default_on: bool,
    sample: String,
    changes: bool,
}

type Signature = Vec<(u32, i32, i32, i32)>;

fn signature(face: &Face, text: &str, features: &[Feature]) -> Signature {
    let shaped = face.shape(text, features, false);
    shaped
        .glyph_infos()
        .iter()
        .zip(shaped.glyph_positions())
        .map(|(i, p)| (i.glyph_id, p.x_advance, p.x_offset, p.y_offset))
        .collect()
}

/// Busca letras que cambian al encender/apagar `tag`; devuelve la muestra y si hubo cambio.
fn find_sample(face: &Face, tag: Tag) -> (String, bool) {
    let on = [Feature::new(tag, 1, ..)];
    let off = [Feature::new(tag, 0, ..)];
    let changes = |text: &str| signature(face, text, &on) != signature(face, text, &off);
    let mut parts: Vec<String> = Vec::new();
    for s in MULTI_SAMPLES {
        if parts.len() >= 3 {
            break;
        }
        if changes(s) {
            parts.push(s.to_string());
        }
    }
    for c in SINGLE_SAMPLES.chars() {
        if parts.len() >= MAX_SAMPLE_PARTS {
            break;
        }
        let s = c.to_string();
        if changes(&s) && !parts.iter().any(|p| p.contains(c)) {
            parts.push(s);
        }
    }
    if parts.is_empty() {
        (FALLBACK_SAMPLE.to_string(), false)
    } else {
        (parts.join(" "), true)
    }
}

fn axis_tag(tag: Tag) -> String {
    String::from_utf8_lossy(&tag.to_be_bytes()).into_owned()
}

/// Instancias con nombre de la tabla `fvar`.
fn read_instances(face: &Face) -> Vec<InstanceInfo> {
    face.named_instances()
        .into_iter()
        .enumerate()
        .map(|(i, inst)| InstanceInfo {
            name: inst.name.unwrap_or_else(|| format!("#{}", i + 1)),
            coords: inst
                .coords
                .into_iter()
                .map(|(tag, value)| FontAxis {
                    tag: axis_tag(tag),
                    value,
                })
                .collect(),
        })
        .collect()
}

/// Funciones y ejes de la cara que `spec` elige (familia, negrita, cursiva). Las vistas previas
/// usan la posición de ejes de `spec` para que se vean como saldrá el texto.
pub fn font_capabilities(lib: &FontLibrary, spec: &TextSpec) -> Result<FontCapabilities, String> {
    if lib.line_font(&spec.font_family).is_some() {
        return Ok(FontCapabilities::default());
    }
    let choice = lib.resolve(&spec.font_family, spec.bold, spec.italic)?;
    let variations = selected_variations(&spec.variations);
    let found = lib
        .with_face_data(choice.id, |data, index| {
            let mut face = Face::from_slice(data, index)?;
            let axes_raw = face.axes();
            let instances = read_instances(&face);
            if face.is_variable() {
                face.set_variations(&variations);
            }
            let axes: Vec<AxisInfo> = axes_raw
                .iter()
                .filter(|a| !a.hidden)
                .map(|a| AxisInfo {
                    tag: axis_tag(a.tag),
                    name: face.name_string(a.name_id),
                    min: a.min,
                    default: a.default,
                    max: a.max,
                })
                .collect();
            let mut probes = Vec::new();
            let names = face.stylistic_set_names();
            for bytes in face.layout_tags() {
                let tag_text = String::from_utf8_lossy(&bytes).into_owned();
                if !is_user_feature(&tag_text) {
                    continue;
                }
                let (sample, changes) = find_sample(&face, Tag::new(&bytes));
                probes.push(Probe {
                    name: names.get(&bytes).cloned(),
                    default_on: DEFAULT_ON.contains(&tag_text.as_str()),
                    tag: tag_text,
                    sample,
                    changes,
                });
            }
            Some((probes, axes, instances))
        })
        .flatten()
        .ok_or_else(|| tr!("text.layout.face_damaged"))?;
    let (probes, axes, instances) = found;

    let sample_paths = |text: &str, tag: &str, value: u32| -> Vec<BezPath> {
        let s = TextSpec {
            text: text.to_string(),
            font_family: spec.font_family.clone(),
            bold: spec.bold,
            italic: spec.italic,
            size_mm: PREVIEW_SIZE_MM,
            variations: spec.variations.clone(),
            features: vec![FontFeature {
                tag: tag.to_string(),
                value,
            }],
            ..TextSpec::default()
        };
        outline(lib, &s, None).map(|o| o.paths).unwrap_or_default()
    };
    let features = probes
        .into_iter()
        .map(|p| FeatureInfo {
            on: sample_paths(&p.sample, &p.tag, 1),
            off: sample_paths(&p.sample, &p.tag, 0),
            tag: p.tag,
            name: p.name,
            default_on: p.default_on,
            sample: p.sample,
            changes: p.changes,
        })
        .collect();
    Ok(FontCapabilities {
        features,
        axes,
        instances,
    })
}
