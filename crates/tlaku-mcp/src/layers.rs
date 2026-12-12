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
use tlaku_doc::{Document, ImageMode, LayerMode, LayerSettings};

// Los comentarios `///` de los tipos de este archivo son lo que lee el agente en el esquema:
// van en inglés.

/// A layer: its name (`"Cut"`), its color (`"#ff0000"`) or its position in the layer list.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum LayerRef {
    /// Layer index (0 is the first).
    Index(u32),
    /// Layer name or `#rrggbb` color.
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

/// Como [`resolve_layer`] (creando si falta), pero una capa **nueva** nace en el modo `new_mode`
/// (con la velocidad habitual de grabado si es de imagen). Una capa que ya existe no se toca.
pub fn resolve_layer_as(
    doc: &mut Document,
    layer: &LayerRef,
    new_mode: Option<LayerMode>,
) -> ToolResult<Rgb> {
    let existed = find_layer(doc, layer).is_ok();
    let color = resolve_layer(doc, layer, true)?;
    if !existed
        && let Some(mode) = new_mode
        && let Some(l) = doc.layers.iter_mut().find(|l| l.color == color)
    {
        l.mode = mode;
        if mode == LayerMode::Image {
            l.speed = LayerSettings::for_images().speed;
        }
    }
    Ok(color)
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

/// Modo de grabado de una imagen (cómo se convierte a puntos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImageModeArg {
    /// Blanco y negro con `threshold`.
    Threshold,
    /// Tramados por difusión de error (suaves; `stucki` por omisión).
    Floyd,
    Jarvis,
    Stucki,
    Atkinson,
    /// Tramado ordenado 4x4.
    Bayer4,
    /// Potencia proporcional al gris (sin puntos).
    Grayscale,
    /// Puntos de tamaño variable (`halftone_cell`, `halftone_angle`).
    Halftone,
    /// Líneas de grosor variable.
    Newsprint,
    /// Solo bordes, como lápiz.
    Sketch,
}

impl From<ImageModeArg> for ImageMode {
    fn from(m: ImageModeArg) -> Self {
        match m {
            ImageModeArg::Threshold => ImageMode::Threshold,
            ImageModeArg::Floyd => ImageMode::Floyd,
            ImageModeArg::Jarvis => ImageMode::Jarvis,
            ImageModeArg::Stucki => ImageMode::Stucki,
            ImageModeArg::Atkinson => ImageMode::Atkinson,
            ImageModeArg::Bayer4 => ImageMode::Bayer4,
            ImageModeArg::Grayscale => ImageMode::Grayscale,
            ImageModeArg::Halftone => ImageMode::Halftone,
            ImageModeArg::Newsprint => ImageMode::Newsprint,
            ImageModeArg::Sketch => ImageMode::Sketch,
        }
    }
}

impl From<ImageMode> for ImageModeArg {
    fn from(m: ImageMode) -> Self {
        match m {
            ImageMode::Threshold => ImageModeArg::Threshold,
            ImageMode::Floyd => ImageModeArg::Floyd,
            ImageMode::Jarvis => ImageModeArg::Jarvis,
            ImageMode::Stucki => ImageModeArg::Stucki,
            ImageMode::Atkinson => ImageModeArg::Atkinson,
            ImageMode::Bayer4 => ImageModeArg::Bayer4,
            ImageMode::Grayscale => ImageModeArg::Grayscale,
            ImageMode::Halftone => ImageModeArg::Halftone,
            ImageMode::Newsprint => ImageModeArg::Newsprint,
            ImageMode::Sketch => ImageModeArg::Sketch,
        }
    }
}

/// Engraving settings of an image layer; every field is optional (only given ones change).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageArgs {
    /// How the picture becomes dots. Photos on wood: `stucki`, `jarvis` or `grayscale`.
    pub mode: Option<ImageModeArg>,
    /// 0 to 1; only for `threshold`.
    pub threshold: Option<f64>,
    /// -1 to 1.
    pub brightness: Option<f64>,
    /// -1 to 1.
    pub contrast: Option<f64>,
    /// Above 0 (1 = unchanged); above 1 darkens the mid-tones.
    pub gamma: Option<f64>,
    /// Swap light and dark.
    pub invert: Option<bool>,
    /// Beam dot width in mm (0 or more); shortens every burned run.
    pub dot_width: Option<f64>,
    /// Cell size in mm (above 0) for `halftone` and `newsprint`.
    pub halftone_cell: Option<f64>,
    /// Grid angle in degrees for `halftone` and `newsprint`.
    pub halftone_angle: Option<f64>,
    /// Send the picture as is (each pixel is already the power); no dithering or adjustments.
    pub pass_through: Option<bool>,
    /// Edge sharpening radius in px (0 = off).
    pub enhance_radius: Option<f64>,
    /// Edge sharpening strength, 0 or more.
    pub enhance_amount: Option<f64>,
    /// Remove specks up to this size in px, 0 to 16 (0 = off).
    pub denoise: Option<f64>,
    /// Scan line spacing in mm (above 0).
    pub interval_mm: Option<f64>,
}

/// Image settings as stored in the layer (only reported for `image` layers).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ImageInfo {
    pub mode: ImageModeArg,
    pub threshold: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub gamma: f64,
    pub invert: bool,
    pub dot_width: f64,
    pub halftone_cell: f64,
    pub halftone_angle: f64,
    pub pass_through: bool,
    pub enhance_radius: f64,
    pub enhance_amount: f64,
    pub denoise: f64,
    pub interval_mm: f64,
}

impl ImageInfo {
    pub fn of(l: &LayerSettings) -> Self {
        let i = &l.image;
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        Self {
            mode: i.mode.into(),
            threshold: r(i.threshold),
            brightness: r(i.brightness),
            contrast: r(i.contrast),
            gamma: r(i.gamma),
            invert: i.invert,
            dot_width: r(i.dot_width),
            halftone_cell: r(i.halftone_cell),
            halftone_angle: r(i.halftone_angle),
            pass_through: i.pass_through,
            enhance_radius: r(i.enhance_radius),
            enhance_amount: r(i.enhance_amount),
            denoise: r(i.denoise),
            interval_mm: r(l.interval),
        }
    }
}

fn check_range(name: &str, v: Option<f64>, lo: f64, hi: f64) -> ToolResult<()> {
    if let Some(v) = v
        && (!v.is_finite() || v < lo || v > hi)
    {
        fail!("image.{name} must be between {lo} and {hi}; got {v}.");
    }
    Ok(())
}

impl ImageArgs {
    /// Valida los rangos con los mismos límites que el documento.
    pub fn validate(&self) -> ToolResult<()> {
        check_range("threshold", self.threshold, 0.0, 1.0)?;
        check_range("brightness", self.brightness, -1.0, 1.0)?;
        check_range("contrast", self.contrast, -1.0, 1.0)?;
        check_range("gamma", self.gamma, 0.01, 100.0)?;
        check_range("dot_width", self.dot_width, 0.0, 10.0)?;
        check_range("halftone_cell", self.halftone_cell, 0.01, 100.0)?;
        check_range("halftone_angle", self.halftone_angle, -360.0, 360.0)?;
        check_range("enhance_radius", self.enhance_radius, 0.0, 100.0)?;
        check_range("enhance_amount", self.enhance_amount, 0.0, 100.0)?;
        check_range(
            "denoise",
            self.denoise,
            0.0,
            f64::from(tlaku_raster::adjust::MAX_DENOISE_PX),
        )?;
        check_range("interval_mm", self.interval_mm, 0.001, 100.0)?;
        Ok(())
    }

    /// Aplica los campos dados a la capa y anota en `changed` los que cambiaron (`image.x`).
    pub fn apply(&self, layer: &mut LayerSettings, changed: &mut Vec<String>) {
        fn set<T: PartialEq + Copy>(
            slot: &mut T,
            v: Option<T>,
            name: &str,
            changed: &mut Vec<String>,
        ) {
            if let Some(v) = v
                && *slot != v
            {
                *slot = v;
                changed.push(format!("image.{name}"));
            }
        }
        let i = &mut layer.image;
        set(&mut i.mode, self.mode.map(Into::into), "mode", changed);
        set(&mut i.threshold, self.threshold, "threshold", changed);
        set(&mut i.brightness, self.brightness, "brightness", changed);
        set(&mut i.contrast, self.contrast, "contrast", changed);
        set(&mut i.gamma, self.gamma, "gamma", changed);
        set(&mut i.invert, self.invert, "invert", changed);
        set(&mut i.dot_width, self.dot_width, "dot_width", changed);
        set(
            &mut i.halftone_cell,
            self.halftone_cell,
            "halftone_cell",
            changed,
        );
        set(
            &mut i.halftone_angle,
            self.halftone_angle,
            "halftone_angle",
            changed,
        );
        set(
            &mut i.pass_through,
            self.pass_through,
            "pass_through",
            changed,
        );
        set(
            &mut i.enhance_radius,
            self.enhance_radius,
            "enhance_radius",
            changed,
        );
        set(
            &mut i.enhance_amount,
            self.enhance_amount,
            "enhance_amount",
            changed,
        );
        set(&mut i.denoise, self.denoise, "denoise", changed);
        set(
            &mut layer.interval,
            self.interval_mm,
            "interval_mm",
            changed,
        );
    }
}
