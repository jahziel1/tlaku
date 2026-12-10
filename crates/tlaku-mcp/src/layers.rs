//! Capas del documento: cómo las nombra el agente y cómo se crean.
//!
//! Una capa de Tlaku es un color (`#rrggbb`) con sus ajustes. El agente la nombra con su nombre
//! (sin distinguir mayúsculas), su color `#rrggbb` o su posición (número). Si no existe y la
//! herramienta permite crearla, se crea con el siguiente color libre de la paleta.

use crate::error::{ToolError, ToolResult};
use crate::fail;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tlaku_core::Rgb;
use tlaku_doc::{Document, LayerMode, LayerSettings};

// Los comentarios `///` de los tipos de este archivo son lo que lee el agente en el esquema:
// van en inglés.

/// A layer: its name (`"Cut"`), its color (`"#ff0000"`) or its position in the layer list.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum LayerRef {
    /// Position in the layer list (0 is the first), as shown by tlaku_doc_info.
    Index(u32),
    /// Layer name (case-insensitive) or `#rrggbb` color.
    Name(String),
}

/// Colores que se asignan, en orden, a las capas nuevas.
const PALETTE: &[Rgb] = &[
    Rgb(255, 0, 0),
    Rgb(0, 0, 255),
    Rgb(0, 160, 0),
    Rgb(255, 128, 0),
    Rgb(128, 0, 255),
    Rgb(0, 192, 192),
    Rgb(192, 0, 192),
    Rgb(128, 128, 0),
    Rgb(0, 0, 0),
    Rgb(255, 128, 192),
    Rgb(128, 64, 0),
    Rgb(0, 128, 255),
];

/// Layer mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModeArg {
    /// Follows the contours (cutting or line marking).
    Line,
    /// Hatches closed shapes (engraving).
    Fill,
    /// Engraves raster images.
    Image,
}

impl From<ModeArg> for LayerMode {
    fn from(m: ModeArg) -> Self {
        match m {
            ModeArg::Line => LayerMode::Line,
            ModeArg::Fill => LayerMode::Fill,
            ModeArg::Image => LayerMode::Image,
        }
    }
}

/// Nombres de las capas de un documento nuevo, según el idioma del motor.
fn default_names() -> (&'static str, &'static str) {
    match tlaku_i18n::locale() {
        tlaku_i18n::Locale::Es => ("Corte", "Grabado"),
        tlaku_i18n::Locale::En => ("Cut", "Engrave"),
    }
}

/// Capas con las que nace un documento vacío: corte (línea, rojo) y grabado (relleno, azul).
pub fn default_layers() -> Vec<LayerSettings> {
    let (cut, engrave) = default_names();
    let mut a = LayerSettings::for_color(PALETTE[0]);
    a.name = cut.to_string();
    let mut b = LayerSettings::for_color(PALETTE[1]);
    b.name = engrave.to_string();
    b.mode = LayerMode::Fill;
    vec![a, b]
}

fn free_color(doc: &Document) -> Rgb {
    PALETTE
        .iter()
        .copied()
        .find(|c| doc.layer(*c).is_none())
        .unwrap_or_else(|| {
            // Más capas que colores de paleta: se recorre el espacio de grises/verdes.
            (0u8..=255)
                .map(|i| Rgb(i, 255 - i, 128))
                .find(|c| doc.layer(*c).is_none())
                .unwrap_or(Rgb(1, 1, 1))
        })
}

/// ¿Parece que el nombre es de grabado? Solo para elegir el modo de una capa nueva.
fn looks_like_engrave(name: &str) -> bool {
    let n = name.to_lowercase();
    ["grab", "engrav", "relleno", "fill", "raster"]
        .iter()
        .any(|k| n.contains(k))
}

/// Busca una capa que ya existe, sin crear nada.
pub fn find_layer(doc: &Document, layer: &LayerRef) -> ToolResult<Rgb> {
    match layer {
        LayerRef::Index(i) => match doc.layers.get(*i as usize) {
            Some(l) => Ok(l.color),
            None => fail!(
                "Layer index {i} does not exist: the document has {} layer(s) (valid indexes 0..{}). \
                 Use a layer name or color to create a new one.",
                doc.layers.len(),
                doc.layers.len().saturating_sub(1)
            ),
        },
        LayerRef::Name(raw) => {
            let name = raw.trim();
            if name.is_empty() {
                fail!("The layer name is empty.");
            }
            if name.starts_with('#') {
                let color = parse_color(name)?;
                if doc.layer(color).is_none() {
                    fail!(
                        "No layer has color {color}. Existing layers: {}.",
                        list_names(doc)
                    );
                }
                return Ok(color);
            }
            let lower = name.to_lowercase();
            match doc
                .layers
                .iter()
                .find(|l| l.name.trim().to_lowercase() == lower)
            {
                Some(l) => Ok(l.color),
                None => fail!(
                    "No layer named '{name}'. Existing layers: {}.",
                    list_names(doc)
                ),
            }
        }
    }
}

fn parse_color(name: &str) -> ToolResult<Rgb> {
    name.parse().map_err(|_| {
        ToolError::new(format!(
            "'{name}' is not a valid layer color; use #rrggbb (for example #ff0000) or a layer name."
        ))
    })
}

/// Resuelve una referencia a capa. Con `create` y una capa que no existe se crea (color
/// `#rrggbb` nuevo, o nombre nuevo con el siguiente color libre).
pub fn resolve_layer(doc: &mut Document, layer: &LayerRef, create: bool) -> ToolResult<Rgb> {
    match find_layer(doc, layer) {
        Ok(c) => Ok(c),
        Err(e) if !create => Err(e),
        Err(e) => {
            let LayerRef::Name(raw) = layer else {
                return Err(e);
            };
            let name = raw.trim();
            if name.is_empty() {
                return Err(e);
            }
            if name.starts_with('#') {
                let color = parse_color(name)?;
                doc.layers.push(LayerSettings::for_color(color));
                return Ok(color);
            }
            let color = free_color(doc);
            let mut settings = LayerSettings::for_color(color);
            settings.name = name.to_string();
            if looks_like_engrave(name) {
                settings.mode = LayerMode::Fill;
            }
            doc.layers.push(settings);
            Ok(color)
        }
    }
}

/// Capa por omisión de un objeto nuevo: la primera del documento (se crea una si no hay).
pub fn default_layer(doc: &mut Document) -> Rgb {
    if let Some(l) = doc.layers.first() {
        return l.color;
    }
    let mut layers = default_layers();
    let color = layers[0].color;
    doc.layers.append(&mut layers);
    color
}

/// Capa pedida, o la de por omisión.
pub fn layer_or_default(doc: &mut Document, layer: Option<&LayerRef>) -> ToolResult<Rgb> {
    match layer {
        Some(l) => resolve_layer(doc, l, true),
        None => Ok(default_layer(doc)),
    }
}

pub fn list_names(doc: &Document) -> String {
    if doc.layers.is_empty() {
        return "none".to_string();
    }
    doc.layers
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{i}: '{}' ({})", l.name, l.color))
        .collect::<Vec<_>>()
        .join(", ")
}
