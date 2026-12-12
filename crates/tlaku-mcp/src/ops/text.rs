//! `add_text`: texto a contornos con `tlaku-text`.

use super::{Batch, Effects, new_object, positive};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, layer_or_default};
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_doc::affine;
use tlaku_doc::{
    LayerMode, ObjectKind, TextAlign, TextDirection, TextKernGap, TextKernPair, TextKerning,
    TextObject, TextVAlign,
};
use tlaku_text::{Align, FontLibrary, KernGap, KernPair, TextDir, TextSpec, VAlign};

/// Tope del kerning manual por valor (milésimas de em): el mismo rango del panel de texto.
pub const MAX_KERN_VALUE: f64 = 1000.0;
/// Cuántos pares y cuántos huecos de kerning acepta un texto.
pub const MAX_KERN_PAIRS: usize = 200;
pub const MAX_KERN_GAPS: usize = 500;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DirectionArg {
    /// The first character with a strong direction decides, for each line (default).
    Auto,
    /// Left to right.
    Ltr,
    /// Right to left (Arabic, Hebrew). The characters are written in logical order, as typed; the
    /// layout reorders them visually.
    Rtl,
}

/// Manual kerning of every occurrence of a pair of characters.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KernPairArg {
    /// Exactly two characters, in logical order (as typed), e.g. "AV".
    pub pair: String,
    /// Thousandths of an em added to the space between them (negative brings them closer);
    /// between -1000 and 1000.
    pub value: f64,
}

/// Manual kerning of one specific gap of the text.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KernGapArg {
    /// Position of the character that comes AFTER the gap, counted in characters from 0 over the
    /// whole text (each line break counts as one). So 1 is the gap between the first and the
    /// second character; 0 is not valid.
    pub index: u32,
    /// Thousandths of an em; overrides the pair rule in that gap. Between -1000 and 1000.
    pub value: f64,
}

/// Manual kerning adjustments, in thousandths of an em.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KerningArg {
    /// Adjustments for every occurrence of a pair of characters (up to 200).
    pub pairs: Option<Vec<KernPairArg>>,
    /// Adjustments for specific gaps, letter by letter (up to 500); they win over `pairs`.
    pub gaps: Option<Vec<KernGapArg>>,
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
    /// Base direction of each line: "auto" (default), "ltr" or "rtl". Use "rtl" for Arabic or
    /// Hebrew when the line does not start with a strongly right-to-left character. The font
    /// must contain those characters (tlaku_list_fonts).
    pub direction: Option<DirectionArg>,
    /// Manual kerning: `pairs` (a rule for each pair of characters) and `gaps` (a specific gap),
    /// in thousandths of an em between -1000 and 1000.
    pub kerning: Option<KerningArg>,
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
        direction: match p.direction {
            None | Some(DirectionArg::Auto) => TextDir::Auto,
            Some(DirectionArg::Ltr) => TextDir::Ltr,
            Some(DirectionArg::Rtl) => TextDir::Rtl,
        },
        kern_pairs: p
            .kerning
            .iter()
            .flat_map(|k| k.pairs.iter().flatten())
            .map(|k| KernPair {
                pair: k.pair.clone(),
                value: k.value,
            })
            .collect(),
        kern_gaps: p
            .kerning
            .iter()
            .flat_map(|k| k.gaps.iter().flatten())
            .map(|k| KernGap {
                index: k.index,
                value: k.value,
            })
            .collect(),
        ..TextSpec::default()
    }
}

fn kern_value(what: &str, v: f64) -> ToolResult<()> {
    if !v.is_finite() || v.abs() > MAX_KERN_VALUE {
        fail!(
            "kerning {what}: the value must be a number between -{MAX_KERN_VALUE} and \
             {MAX_KERN_VALUE} (thousandths of an em), got {v}."
        );
    }
    Ok(())
}

/// Revisa `kerning` con los mismos límites del panel y lo deja como lo guarda el documento
/// (sin pares en cero; `None` si no queda ningún ajuste).
fn check_kerning(text: &str, k: Option<&KerningArg>) -> ToolResult<Option<TextKerning>> {
    let Some(k) = k else { return Ok(None) };
    let pairs = k.pairs.as_deref().unwrap_or_default();
    let gaps = k.gaps.as_deref().unwrap_or_default();
    if pairs.len() > MAX_KERN_PAIRS {
        fail!(
            "kerning.pairs has {} entries; the limit is {MAX_KERN_PAIRS}.",
            pairs.len()
        );
    }
    if gaps.len() > MAX_KERN_GAPS {
        fail!(
            "kerning.gaps has {} entries; the limit is {MAX_KERN_GAPS}.",
            gaps.len()
        );
    }
    // Los huecos se numeran sobre el texto como lo ve el motor: `\r\n` cuenta uno y el
    // tabulador cuatro espacios.
    let count = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
        .chars()
        .count();
    let mut seen_pairs: Vec<&str> = Vec::new();
    let mut out_pairs = Vec::new();
    for p in pairs {
        if p.pair.chars().count() != 2 {
            fail!(
                "kerning.pairs: '{}' must be exactly two characters (e.g. \"AV\").",
                p.pair
            );
        }
        kern_value(&format!("pair '{}'", p.pair), p.value)?;
        if seen_pairs.contains(&p.pair.as_str()) {
            fail!(
                "kerning.pairs: the pair '{}' appears more than once.",
                p.pair
            );
        }
        seen_pairs.push(&p.pair);
        if p.value != 0.0 {
            out_pairs.push(TextKernPair {
                pair: p.pair.clone(),
                value: p.value,
            });
        }
    }
    let mut seen_gaps: Vec<u32> = Vec::new();
    let mut out_gaps = Vec::new();
    for g in gaps {
        if g.index == 0 || g.index as usize >= count {
            fail!(
                "kerning.gaps: index {} is outside the text; it must be between 1 and {} (the \
                 position of the character after the gap, from 0, over the whole text).",
                g.index,
                count.saturating_sub(1)
            );
        }
        kern_value(&format!("gap {}", g.index), g.value)?;
        if seen_gaps.contains(&g.index) {
            fail!("kerning.gaps: the gap {} appears more than once.", g.index);
        }
        seen_gaps.push(g.index);
        out_gaps.push(TextKernGap {
            index: g.index,
            value: g.value,
        });
    }
    out_gaps.sort_by_key(|g| g.index);
    Ok(if out_pairs.is_empty() && out_gaps.is_empty() {
        None
    } else {
        Some(TextKerning {
            pairs: out_pairs,
            gaps: out_gaps,
        })
    })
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
    pub direction: Option<DirectionArg>,
    pub kerning: Option<KerningArg>,
}

impl MeasureText {
    /// Lee `direction` y `kerning` como los recibe `add_text` (JSON); el mismo mensaje si no valen.
    pub fn set_text_options(
        &mut self,
        direction: Option<&serde_json::Value>,
        kerning: Option<&serde_json::Value>,
    ) -> ToolResult<()> {
        if let Some(d) = direction.filter(|v| !v.is_null()) {
            self.direction = Some(serde_json::from_value(d.clone()).map_err(|_| {
                ToolError::new(format!(
                    "direction must be \"auto\", \"ltr\" or \"rtl\" (got {d})."
                ))
            })?);
        }
        if let Some(k) = kerning.filter(|v| !v.is_null()) {
            self.kerning = Some(serde_json::from_value(k.clone()).map_err(|e| {
                ToolError::new(format!(
                    "kerning must be {{ pairs: [{{ pair, value }}], gaps: [{{ index, value }}] }}: {e}."
                ))
            })?);
        }
        Ok(())
    }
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
    check_kerning(&m.text, m.kerning.as_ref())?;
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
        direction: m.direction,
        kerning: m.kerning.clone(),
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
    add_text_with(b, p, FontLibrary::system_shared())
}

/// `add_text` con la biblioteca de fuentes que se le pase (las pruebas cargan una fuente propia).
fn add_text_with(b: &mut Batch, p: &AddText, lib: &FontLibrary) -> ToolResult<Effects> {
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
    let kerning = check_kerning(&p.text, p.kerning.as_ref())?;
    let spec = to_spec(p);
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
        direction: match p.direction {
            None | Some(DirectionArg::Auto) => None,
            Some(DirectionArg::Ltr) => Some(TextDirection::Ltr),
            Some(DirectionArg::Rtl) => Some(TextDirection::Rtl),
        },
        kerning,
        outline: out.paths,
    };
    let mut obj = new_object(id.clone(), layer, ObjectKind::Text(text));
    obj.transform = affine::translate(at[0], at[1]);
    b.push(obj);
    let mut notes = out.warnings;
    // Un trazo abierto no se rellena: con la Hershey en una capa de relleno no saldría nada.
    if lib.line_font(&spec.font_family).is_some()
        && b.doc
            .layer(layer)
            .is_some_and(|l| l.mode == LayerMode::Fill)
    {
        notes.push(format!(
            "'{id}' uses the single-line font '{}' in a fill layer: fill only hatches closed shapes, so the text would not engrave. Use an outline font (tlaku_list_fonts, kind outline) or put the text in a line layer.",
            spec.font_family
        ));
    }
    Ok(Effects {
        created: vec![id],
        notes,
        ..Effects::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::describe::object_info;
    use crate::paths::AllowedDirs;
    use serde_json::{Value, json};
    use tlaku_doc::Document;

    const ALEF: &str = "\u{5d0}";
    const BET: &str = "\u{5d1}";
    const GIMEL: &str = "\u{5d2}";

    /// Biblioteca con la fuente sintética de `tlaku-text` (rectángulos con medidas conocidas).
    fn bidi_lib() -> FontLibrary {
        let mut lib = FontLibrary::new();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tlaku-text/tests/fixtures/TlakuTest-Bidi.ttf");
        lib.load_font_file(&path)
            .expect("la fuente de prueba debe cargar");
        lib
    }

    fn params(extra: Value) -> AddText {
        let mut v =
            json!({"text": format!("{ALEF}{BET}{GIMEL}"), "font": "Tlaku Bidi", "size_mm": 10});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn run(p: &AddText) -> ToolResult<Document> {
        let allowed = AllowedDirs::new(&[std::env::temp_dir()]).unwrap();
        let mut b = Batch::new(Document::default(), &allowed);
        add_text_with(&mut b, p, &bidi_lib())?;
        Ok(b.doc)
    }

    fn text_of(doc: &Document) -> &TextObject {
        match &doc.objects[0].kind {
            ObjectKind::Text(t) => t,
            _ => panic!("debía ser un texto"),
        }
    }

    fn kerned() -> Value {
        json!({
            "direction": "rtl",
            "kerning": {
                "pairs": [{"pair": format!("{ALEF}{BET}"), "value": -150}],
                "gaps": [{"index": 2, "value": 80}]
            }
        })
    }

    #[test]
    fn hebrew_rtl_with_pair_kerning_is_stored_and_outlined() {
        let plain = run(&params(json!({}))).unwrap();
        let doc = run(&params(kerned())).unwrap();
        let t = text_of(&doc);
        assert_eq!(t.direction, Some(TextDirection::Rtl));
        let k = t
            .kerning
            .as_ref()
            .expect("el kerning queda en el documento");
        assert_eq!(k.pairs.len(), 1);
        assert_eq!(k.pairs[0].value, -150.0);
        assert_eq!((k.gaps[0].index, k.gaps[0].value), (2, 80.0));
        assert_eq!(t.outline.len(), 3, "tres letras, tres contornos");
        assert_ne!(
            t.outline,
            text_of(&plain).outline,
            "dirección y kerning mueven las letras"
        );
        // Sin lo opcional el documento queda como antes.
        assert!(text_of(&plain).direction.is_none() && text_of(&plain).kerning.is_none());
        // Lo que se guarda es lo que sale: se reconvierte igual con el motor.
        let again = tlaku_text::outline(&bidi_lib(), &to_spec(&params(kerned())), None).unwrap();
        assert_eq!(again.paths, t.outline);
    }

    #[test]
    fn rtl_flips_the_visual_order() {
        // Con una letra latina y dos hebreas, la dirección base cambia el orden de los tramos.
        let mixed = json!({"text": format!("a{ALEF}{BET}")});
        let with = |d: &str| {
            let mut v = mixed.clone();
            v["direction"] = json!(d);
            run(&params(v)).unwrap()
        };
        let (ltr, rtl) = (with("ltr"), with("rtl"));
        assert_eq!(text_of(&ltr).direction, Some(TextDirection::Ltr));
        assert_ne!(text_of(&ltr).outline, text_of(&rtl).outline);
    }

    #[test]
    fn auto_and_empty_kerning_are_not_stored() {
        let d = run(&params(json!({
            "direction": "auto",
            "kerning": {"pairs": [{"pair": format!("{ALEF}{BET}"), "value": 0}], "gaps": []}
        })))
        .unwrap();
        let t = text_of(&d);
        assert!(t.direction.is_none() && t.kerning.is_none());
    }

    #[test]
    fn inspection_returns_direction_and_kerning() {
        let d = run(&params(json!({
            "direction": "rtl",
            "kerning": {"pairs": [{"pair": format!("{ALEF}{BET}"), "value": -50}]}
        })))
        .unwrap();
        let v = serde_json::to_value(object_info(&d, &d.objects[0])).unwrap();
        assert_eq!(v["direction"], "rtl");
        assert_eq!(v["kerning"]["pairs"][0]["value"], -50.0);
        assert_eq!(v["kerning"]["gaps"], json!([]));
        let plain = run(&params(json!({}))).unwrap();
        let v = serde_json::to_value(object_info(&plain, &plain.objects[0])).unwrap();
        assert!(v.get("direction").is_none() && v.get("kerning").is_none());
    }

    fn rejected(extra: Value) -> String {
        run(&params(extra))
            .expect_err("debía rechazarse")
            .message()
            .to_string()
    }

    #[test]
    fn invalid_values_are_rejected_with_a_clear_message() {
        let ab = format!("{ALEF}{BET}");
        let m = rejected(json!({"kerning": {"pairs": [{"pair": ALEF, "value": 10}]}}));
        assert!(m.contains("exactly two characters"), "{m}");
        let three = format!("{ab}{GIMEL}");
        let m = rejected(json!({"kerning": {"pairs": [{"pair": three, "value": 10}]}}));
        assert!(m.contains("exactly two characters"), "{m}");
        let m = rejected(json!({"kerning": {"pairs": [{"pair": &ab, "value": 1001}]}}));
        assert!(m.contains("between -1000 and 1000"), "{m}");
        let m = rejected(json!({"kerning": {"gaps": [{"index": 1, "value": -2000}]}}));
        assert!(m.contains("gap 1") && m.contains("between -1000"), "{m}");
        let m = rejected(json!({"kerning": {"gaps": [{"index": 0, "value": 5}]}}));
        assert!(m.contains("outside the text"), "{m}");
        let m = rejected(json!({"kerning": {"gaps": [{"index": 3, "value": 5}]}}));
        assert!(
            m.contains("outside the text") && m.contains("between 1 and 2"),
            "{m}"
        );
        let dup = json!([{"pair": &ab, "value": 1}, {"pair": &ab, "value": 2}]);
        let m = rejected(json!({"kerning": {"pairs": dup}}));
        assert!(m.contains("more than once"), "{m}");
        let dup = json!([{"index": 1, "value": 1}, {"index": 1, "value": 2}]);
        let m = rejected(json!({"kerning": {"gaps": dup}}));
        assert!(m.contains("more than once"), "{m}");
        let many: Vec<Value> = (0..=MAX_KERN_GAPS)
            .map(|i| json!({"index": 1 + i, "value": 1}))
            .collect();
        let m = rejected(json!({"kerning": {"gaps": many}}));
        assert!(m.contains("limit"), "{m}");
        let many: Vec<Value> = (0..=MAX_KERN_PAIRS)
            .map(|i| json!({"pair": format!("a{i}"), "value": 1}))
            .collect();
        let m = rejected(json!({"kerning": {"pairs": many}}));
        assert!(m.contains("limit"), "{m}");
        // Un valor que no es finito (no llega por JSON, pero sí por código).
        let mut p = params(json!({}));
        p.kerning = Some(KerningArg {
            pairs: Some(vec![KernPairArg {
                pair: ab,
                value: f64::NAN,
            }]),
            gaps: None,
        });
        assert!(run(&p).is_err());
    }

    #[test]
    fn unknown_direction_or_kerning_fields_fail_to_parse() {
        let bad = |extra: Value| {
            let mut v = json!({"text": "a", "size_mm": 5});
            v.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value::<AddText>(v)
                .expect_err("debía fallar")
                .to_string()
        };
        assert!(
            bad(json!({"direction": "up"})).contains("rtl"),
            "las variantes válidas salen en el error"
        );
        assert!(bad(json!({"kerning": {"pair": []}})).contains("unknown field"));
        assert!(
            bad(json!({"kerning": {"pairs": [{"pair": "AV", "value": 1, "x": 2}]}}))
                .contains("unknown field")
        );
    }

    #[test]
    fn measure_accepts_direction_and_kerning() {
        let mut m = MeasureText {
            text: "AV".into(),
            font: Some("Hershey Roman Simplex".into()),
            size_mm: 10.0,
            ..MeasureText::default()
        };
        let (w0, _) = measure_text(&m).unwrap();
        m.set_text_options(
            None,
            Some(&json!({"pairs": [{"pair": "AV", "value": 500}]})),
        )
        .unwrap();
        let (w1, _) = measure_text(&m).unwrap();
        assert!(
            w1 > w0 + 4.0,
            "500 milésimas de em de 10 mm ensanchan unos 5 mm ({w0} -> {w1})"
        );
        assert!(m.set_text_options(Some(&json!("up")), None).is_err());
        m.set_text_options(
            None,
            Some(&json!({"pairs": [{"pair": "AV", "value": 5000}]})),
        )
        .unwrap();
        assert!(measure_text(&m).is_err());
    }
}
