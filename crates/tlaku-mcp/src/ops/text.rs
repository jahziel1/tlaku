//! `add_text`: texto a contornos con `tlaku-text`.

use super::{Batch, Effects, new_object, positive};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, layer_or_default};
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_doc::affine;
use tlaku_doc::{ObjectKind, TextAlign, TextObject, TextVAlign};
use tlaku_text::{Align, FontLibrary, TextSpec, VAlign};

/// Fuente por omisión: una Hershey de un trazo, que viene con el programa y no depende de las
/// fuentes que tenga instaladas la máquina.
pub const DEFAULT_FONT: &str = "Hershey Roman Simplex";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlignArg {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VAlignArg {
    /// `at` is the baseline of the first line (default).
    Baseline,
    /// `at` is the top of the capital letters of the first line.
    Top,
    /// `at` is the vertical middle of the text block.
    Middle,
    /// `at` is the baseline of the last line.
    Bottom,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AddText {
    /// Id for the new object; omit to let the server choose (`text_1`...).
    pub id: Option<String>,
    /// The text; `\n` separates lines. Up to 2000 characters.
    pub text: String,
    /// Font family. Default "Hershey Roman Simplex" (single-line font that is always available;
    /// tlaku_list_fonts lists the others, including those installed on this computer).
    pub font: Option<String>,
    /// Font size in mm (the em, not the capital height; capitals are roughly 0.7 of it).
    pub size_mm: f64,
    /// Anchor `[x, y]` in mm (default `[0, 0]`). See align and valign for what it refers to.
    pub at: Option<[f64; 2]>,
    /// Horizontal alignment of each line around `at` (default left).
    pub align: Option<AlignArg>,
    /// Vertical reference of `at` (default baseline).
    pub valign: Option<VAlignArg>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// Extra space between characters in mm (negative tightens).
    pub letter_spacing_mm: Option<f64>,
    /// Line spacing as a multiple of the size (default 1.2).
    pub line_spacing: Option<f64>,
    /// Layer name, `#rrggbb` color or index; created if missing. Default: first layer.
    pub layer: Option<LayerRef>,
}

pub fn to_spec(p: &AddText) -> TextSpec {
    TextSpec {
        text: p.text.clone(),
        font_family: p.font.clone().unwrap_or_else(|| DEFAULT_FONT.to_string()),
        bold: p.bold.unwrap_or(false),
        italic: p.italic.unwrap_or(false),
        size_mm: p.size_mm,
        letter_spacing_mm: p.letter_spacing_mm.unwrap_or(0.0),
        line_spacing: p.line_spacing.unwrap_or(1.2),
        align: match p.align.unwrap_or(AlignArg::Left) {
            AlignArg::Left => Align::Left,
            AlignArg::Center => Align::Center,
            AlignArg::Right => Align::Right,
        },
        valign: match p.valign.unwrap_or(VAlignArg::Baseline) {
            VAlignArg::Baseline => VAlign::Baseline,
            VAlignArg::Top => VAlign::Top,
            VAlignArg::Middle => VAlign::Middle,
            VAlignArg::Bottom => VAlign::Bottom,
        },
        ..TextSpec::default()
    }
}

/// Medidas de un texto (`tlaku.measure.text` de los scripts): la caja de sus contornos, en mm, con
/// el **mismo** motor y los mismos valores por omisión que `add_text`. Solo lee: no crea nada.
#[derive(Debug, Clone, Default)]
pub struct MeasureText {
    pub text: String,
    pub font: Option<String>,
    pub size_mm: f64,
    pub bold: bool,
    pub italic: bool,
    pub letter_spacing_mm: f64,
}

/// Ancho y alto (mm) de la caja de los contornos de `m`, tal como los dibujaría `add_text`.
pub fn measure_text(m: &MeasureText) -> ToolResult<(f64, f64)> {
    if m.text.trim().is_empty() {
        fail!("text is empty.");
    }
    if m.text.chars().count() > 2000 {
        fail!("text is too long (limit 2000 characters).");
    }
    positive("size_mm", Some(m.size_mm), "")?;
    let spec = to_spec(&AddText {
        id: None,
        text: m.text.clone(),
        font: m.font.clone(),
        size_mm: m.size_mm,
        at: None,
        align: None,
        valign: None,
        bold: Some(m.bold),
        italic: Some(m.italic),
        letter_spacing_mm: Some(m.letter_spacing_mm),
        line_spacing: None,
        layer: None,
    });
    let out = tlaku_text::outline(FontLibrary::system_shared(), &spec, None).map_err(|e| {
        ToolError::new(format!(
            "{e} (font '{}'). Call tlaku_list_fonts to see the available families.",
            spec.font_family
        ))
    })?;
    match out.bounds {
        Some(b) => Ok((b.max.x - b.min.x, b.max.y - b.min.y)),
        None => fail!(
            "The text '{}' produced no outlines (only spaces or characters the font lacks).",
            m.text.trim()
        ),
    }
}

pub fn add_text(b: &mut Batch, p: &AddText) -> ToolResult<Effects> {
    if p.text.trim().is_empty() {
        fail!("text is empty.");
    }
    if p.text.chars().count() > 2000 {
        fail!("text is too long (limit 2000 characters).");
    }
    positive("size_mm", Some(p.size_mm), "")?;
    let at = p.at.unwrap_or([0.0, 0.0]);
    if !at[0].is_finite() || !at[1].is_finite() {
        fail!("at must be two finite numbers [x, y] in mm.");
    }
    let spec = to_spec(p);
    let lib: &FontLibrary = FontLibrary::system_shared();
    let out = tlaku_text::outline(lib, &spec, None).map_err(|e| {
        ToolError::new(format!(
            "{e} (font '{}'). Call tlaku_list_fonts to see the available families.",
            spec.font_family
        ))
    })?;
    if out.paths.is_empty() {
        fail!(
            "The text '{}' produced no outlines (only spaces or characters the font lacks).",
            p.text.trim()
        );
    }
    let layer = layer_or_default(&mut b.doc, p.layer.as_ref())?;
    let id = b.claim_id(p.id.as_deref(), "text")?;
    let text = TextObject {
        text: p.text.clone(),
        font_family: spec.font_family.clone(),
        bold: spec.bold,
        italic: spec.italic,
        size_mm: spec.size_mm,
        letter_spacing_mm: spec.letter_spacing_mm,
        line_spacing: spec.line_spacing,
        align: match spec.align {
            Align::Left => TextAlign::Left,
            Align::Center => TextAlign::Center,
            Align::Right => TextAlign::Right,
        },
        on_path: None,
        bend_deg: None,
        welded: None,
        features: None,
        variations: None,
        uppercase: None,
        valign: Some(match spec.valign {
            VAlign::Baseline => TextVAlign::Baseline,
            VAlign::Top => TextVAlign::Top,
            VAlign::Middle => TextVAlign::Middle,
            VAlign::Bottom => TextVAlign::Bottom,
        }),
        word_spacing_mm: None,
        direction: None,
        kerning: None,
        outline: out.paths,
    };
    let mut obj = new_object(id.clone(), layer, ObjectKind::Text(text));
    obj.transform = affine::translate(at[0], at[1]);
    b.push(obj);
    Ok(Effects {
        created: vec![id],
        notes: out.warnings,
        ..Effects::default()
    })
}
