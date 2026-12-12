//! Del texto a curvas: shaping, disposición en líneas y colocación en trayecto.

use crate::bidi::{has_arabic, visual_runs};
use crate::effects::{MAX_BEND_DEG, bend_path, bend_radius, has_closed, weld_paths};
use crate::face::Face;
use crate::library::FontLibrary;
use crate::linefont::LineFont;
use crate::opentype::{parse_tag, selected_features, selected_variations};
use crate::path_sampler::PathSampler;
use crate::spec::{Align, FontFeature, TextSpec, VAlign};
use serde::Serialize;
use skrifa::outline::OutlinePen;
use skrifa::raw::types::Tag;
use std::collections::BTreeSet;
use std::collections::HashMap;
use tlaku_core::bezpath::{BezPath, PathSeg};
use tlaku_core::{Bounds, Point};
use tlaku_i18n::tr;

/// Distancias menores que esto (mm) se consideran el mismo punto.
const EPS_MM: f64 = 1e-6;
/// Áreas menores (mm²) se consideran un contorno vacío.
const MIN_AREA_MM2: f64 = 1e-10;
/// Tolerancia de aplanado usada solo para medir (área y límites).
const MEASURE_TOL_MM: f64 = 0.005;
/// Espacios que equivale un tabulador.
const TAB_SPACES: usize = 4;
/// Altura de la mayúscula (en em) cuando la fuente no la declara.
const DEFAULT_CAP_EM: f64 = 0.7;

/// Resultado de convertir un texto en curvas.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextOutline {
    /// Un `BezPath` por glifo visible, en orden lógico. Un glifo con huecos ("O", "B") trae
    /// varios subtrayectos con sentidos opuestos. Coordenadas en mm, Y hacia arriba.
    pub paths: Vec<BezPath>,
    /// Sustituciones de fuente, caracteres sin glifo, texto que no cabe en la trayectoria, etc.
    pub warnings: Vec<String>,
    /// Ancho de la línea más larga (mm), sin el espaciado tras el último carácter.
    pub advance_mm: f64,
    /// Caja que envuelve todas las curvas; `None` si no hay nada que dibujar.
    pub bounds: Option<Bounds>,
}

/// Un glifo ya situado dentro de su línea.
struct PlacedGlyph {
    id: u16,
    /// Posición de la pluma desde el inicio de la línea (mm).
    pen_x: f64,
    /// Avance propio del glifo (mm), sin el espaciado entre letras.
    advance: f64,
    x_offset: f64,
    y_offset: f64,
}

struct Line {
    glyphs: Vec<PlacedGlyph>,
    width: f64,
}

/// Glifo recién formado, en orden visual y antes de repartir los espaciados.
struct RawGlyph {
    id: u16,
    advance: f64,
    x_offset: f64,
    y_offset: f64,
    /// Byte de la línea donde empieza el carácter (o grupo) que lo originó.
    byte: usize,
    /// Kerning manual (mm) que va antes y después del glifo.
    kern_before: f64,
    kern_after: f64,
}

/// Kerning manual del usuario, listo para consultar.
struct Kerning {
    pairs: HashMap<(char, char), f64>,
    gaps: HashMap<usize, f64>,
}

impl Kerning {
    fn new(spec: &TextSpec) -> Self {
        let pairs = spec
            .kern_pairs
            .iter()
            .filter(|k| k.value.is_finite())
            .filter_map(|k| {
                let text = if spec.uppercase {
                    k.pair.to_uppercase()
                } else {
                    k.pair.clone()
                };
                let mut it = text.chars();
                match (it.next(), it.next(), it.next()) {
                    (Some(a), Some(b), None) => Some(((a, b), k.value)),
                    _ => None,
                }
            })
            .collect();
        let gaps = spec
            .kern_gaps
            .iter()
            .filter(|k| k.value.is_finite())
            .map(|k| (k.index as usize, k.value))
            .collect();
        Self { pairs, gaps }
    }

    /// Milésimas de em que se suman al hueco entre `prev` y `next`; `index` es la posición de
    /// `next`. El ajuste de un hueco concreto manda sobre la regla del par.
    fn gap(&self, index: usize, prev: char, next: char) -> f64 {
        self.gaps
            .get(&index)
            .or_else(|| self.pairs.get(&(prev, next)))
            .copied()
            .unwrap_or(0.0)
    }
}

/// Convierte `spec` en contornos. `on_path` solo se usa si `spec.on_path` es `Some`.
pub fn outline(
    lib: &FontLibrary,
    spec: &TextSpec,
    on_path: Option<&BezPath>,
) -> Result<TextOutline, String> {
    if !(spec.size_mm.is_finite() && spec.size_mm > 0.0) {
        return Err(tr!("text.layout.bad_size", value = spec.size_mm));
    }
    if !spec.letter_spacing_mm.is_finite() {
        return Err(tr!("text.layout.bad_letter_spacing"));
    }
    if !(spec.line_spacing.is_finite() && spec.line_spacing > 0.0) {
        return Err(tr!(
            "text.layout.bad_line_spacing",
            value = spec.line_spacing
        ));
    }

    if !spec.bend_deg.is_finite() {
        return Err(tr!("text.layout.bad_bend"));
    }
    if !spec.word_spacing_mm.is_finite() {
        return Err(tr!("text.layout.bad_word_spacing"));
    }
    if spec.kern_pairs.iter().any(|k| !k.value.is_finite())
        || spec.kern_gaps.iter().any(|k| !k.value.is_finite())
    {
        return Err(tr!("text.layout.bad_kerning"));
    }
    for f in &spec.features {
        if parse_tag(&f.tag).is_none() {
            return Err(tr!("text.layout.bad_tag", tag = f.tag));
        }
    }
    for a in &spec.variations {
        if parse_tag(&a.tag).is_none() {
            return Err(tr!("text.layout.bad_tag", tag = a.tag));
        }
        if !a.value.is_finite() {
            return Err(tr!("text.layout.bad_axis_value", tag = a.tag));
        }
    }

    let line_font = lib.line_font(&spec.font_family);
    let (mut warnings, shaped) = match &line_font {
        Some(font) => {
            let mut w = Vec::new();
            if spec.bold || spec.italic {
                w.push(tr!("text.layout.line_font_style", name = font.name));
            }
            if !spec.features.is_empty() || !spec.variations.is_empty() {
                w.push(tr!("text.layout.line_font_opentype", name = font.name));
            }
            (w, shape_line_font(font, spec))
        }
        None => {
            let choice = lib.resolve(&spec.font_family, spec.bold, spec.italic)?;
            let w = choice.warnings.clone();
            let shaped = lib
                .with_face_data(choice.id, |data, index| {
                    shape_and_extract(data, index, spec)
                })
                .ok_or_else(|| tr!("text.layout.font_unreadable", family = choice.family))??;
            (w, shaped)
        }
    };

    let sampler = match (&spec.on_path, on_path) {
        (None, _) => None,
        (Some(_), None) => {
            return Err(tr!("text.layout.missing_path"));
        }
        (Some(op), Some(path)) => {
            let (s, extra) = PathSampler::new(path, op.flip)?;
            if extra {
                warnings.push(tr!("text.layout.many_subpaths"));
            }
            Some(s)
        }
    };
    warnings.extend(shaped.warnings);

    let width = shaped.lines.iter().map(|l| l.width).fold(0.0_f64, f64::max);
    // Alineación vertical: se desplaza el bloque entero antes de colocarlo (en recta, curvado
    // o sobre un trayecto), así el origen queda arriba, al medio o abajo del texto.
    let last_baseline =
        -((shaped.lines.len().max(1) - 1) as f64) * spec.line_spacing * spec.size_mm;
    let y_shift = match spec.valign {
        VAlign::Baseline => 0.0,
        VAlign::Top => -shaped.cap_height_mm,
        VAlign::Middle => -(shaped.cap_height_mm + last_baseline) / 2.0,
        VAlign::Bottom => -last_baseline,
    };
    let mut paths = place(
        &shaped.glyph_paths,
        &shaped.lines,
        spec,
        width,
        y_shift,
        sampler.as_ref(),
        &mut warnings,
    );

    if spec.welded {
        if line_font.is_some() || !has_closed(&paths) {
            warnings.push(tr!("text.layout.weld_line_font"));
        } else {
            paths = weld_paths(&paths);
        }
    }
    if spec.bend_deg != 0.0 {
        if sampler.is_some() {
            warnings.push(tr!("text.layout.bend_on_path"));
        } else {
            let bend = spec.bend_deg.clamp(-MAX_BEND_DEG, MAX_BEND_DEG);
            if bend != spec.bend_deg {
                warnings.push(tr!("text.layout.bend_clamped", bend = bend));
            }
            if let Some(radius) = bend_radius(width, bend) {
                // Ancla horizontal del arco: el centro del bloque según la alineación.
                let x_mid = match spec.align {
                    Align::Left => width / 2.0,
                    Align::Center => 0.0,
                    Align::Right => -width / 2.0,
                };
                let lowest = last_baseline + y_shift - spec.size_mm * 0.3;
                if radius > 0.0 && radius + lowest <= 0.0 {
                    warnings.push(tr!("text.layout.bend_too_tight"));
                }
                paths = paths.iter().map(|p| bend_path(p, x_mid, radius)).collect();
            }
        }
    }

    let bounds = bounds_of(&paths);
    Ok(TextOutline {
        paths,
        warnings,
        advance_mm: width,
        bounds,
    })
}

/// Datos que salen del paso que necesita los bytes de la fuente.
struct Shaped {
    lines: Vec<Line>,
    /// Altura de la mayúscula (mm), para la alineación vertical.
    cap_height_mm: f64,
    /// Contorno de cada glifo usado, en mm con el origen en su punto de pluma.
    glyph_paths: std::collections::HashMap<u16, BezPath>,
    warnings: Vec<String>,
}

fn shape_and_extract(data: &[u8], index: u32, spec: &TextSpec) -> Result<Shaped, String> {
    let mut face = Face::from_slice(data, index).ok_or_else(|| tr!("text.layout.face_damaged"))?;
    let mut warnings = Vec::new();
    if !spec.variations.is_empty() {
        if face.is_variable() {
            face.set_variations(&selected_variations(&spec.variations));
        } else {
            warnings.push(tr!("text.layout.not_variable"));
        }
    }
    let upem = f64::from(face.units_per_em());
    if upem <= 0.0 {
        return Err(tr!("text.layout.bad_em"));
    }
    let scale = spec.size_mm / upem;

    // Con espaciado entre letras se desactivan las ligaduras: una ligadura funde caracteres
    // y el espaciado no tendría dónde aplicarse.
    let mut features = Vec::new();
    if spec.letter_spacing_mm != 0.0 {
        for tag in [b"liga", b"clig", b"dlig"] {
            features.push(harfrust::Feature::new(Tag::new(tag), 0, ..));
        }
    }
    // Las funciones elegidas por el usuario van después: ante la misma etiqueta, la última gana.
    features.extend(selected_features(&spec.features));
    warnings.extend(missing_feature_warnings(&face, &spec.features));

    let normalized = source_text(spec)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', &" ".repeat(TAB_SPACES));
    let kerning = Kerning::new(spec);
    if spec.letter_spacing_mm != 0.0 && has_arabic(&normalized) {
        warnings.push(tr!("text.layout.arabic_letter_spacing"));
    }

    let mut missing: BTreeSet<char> = BTreeSet::new();
    let mut lines = Vec::new();
    let mut glyph_paths = std::collections::HashMap::new();
    // Caracteres que hay antes de la línea actual (cada salto cuenta uno): los índices del
    // kerning manual son sobre el texto entero.
    let mut line_base = 0usize;

    for text_line in normalized.split('\n') {
        let line_chars: Vec<char> = text_line.chars().collect();
        // Índice en caracteres de cada byte donde empieza uno (para pasar de `cluster` a índice).
        let char_at_byte: HashMap<usize, usize> = text_line
            .char_indices()
            .enumerate()
            .map(|(n, (b, _))| (b, n))
            .collect();

        // Glifos en orden visual: cada tramo de dirección se forma por separado.
        let mut raw: Vec<RawGlyph> = Vec::new();
        for run in visual_runs(text_line, spec.direction) {
            let glyphs = face.shape(&text_line[run.range.clone()], &features, run.rtl);
            for (info, pos) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
                let byte = run.range.start + info.cluster as usize;
                let char_idx = char_at_byte.get(&byte).copied().unwrap_or(0);
                let gap = if char_idx > 0 {
                    kerning.gap(
                        line_base + char_idx,
                        line_chars[char_idx - 1],
                        line_chars[char_idx],
                    )
                } else {
                    0.0
                } * spec.size_mm
                    / 1000.0;
                raw.push(RawGlyph {
                    id: info.glyph_id as u16,
                    advance: f64::from(pos.x_advance) * scale,
                    x_offset: f64::from(pos.x_offset) * scale,
                    y_offset: f64::from(pos.y_offset) * scale,
                    byte,
                    // Entre dos letras que se escriben hacia la derecha el hueco queda antes
                    // del glifo; en un tramo hacia la izquierda, la letra anterior está a su
                    // derecha y el hueco queda después.
                    kern_before: if run.rtl { 0.0 } else { gap },
                    kern_after: if run.rtl { gap } else { 0.0 },
                });
            }
        }

        let mut placed = Vec::with_capacity(raw.len());
        let mut pen = 0.0;
        for (i, g) in raw.iter().enumerate() {
            if i > 0 {
                pen += spec.letter_spacing_mm + g.kern_before;
            }
            if g.id == 0 {
                // Carácter sin glifo en esta fuente: no se dibuja el recuadro de "no definido".
                let ch = text_line.get(g.byte..).and_then(|s| s.chars().next());
                if let Some(ch) = ch.filter(|c| !c.is_whitespace() && !c.is_control()) {
                    missing.insert(ch);
                }
            } else {
                glyph_paths
                    .entry(g.id)
                    .or_insert_with(|| glyph_outline(&face, g.id, scale));
            }
            placed.push(PlacedGlyph {
                id: g.id,
                pen_x: pen,
                advance: g.advance,
                x_offset: g.x_offset,
                y_offset: g.y_offset,
            });
            pen += g.advance;
            if i + 1 < raw.len() {
                pen += g.kern_after;
            }
            if is_word_space(text_line, g.byte) {
                pen += spec.word_spacing_mm;
            }
        }
        lines.push(Line {
            glyphs: placed,
            width: pen,
        });
        line_base += line_chars.len() + 1;
    }

    if !missing.is_empty() {
        let list: String = missing
            .iter()
            .map(|c| format!("'{c}'"))
            .collect::<Vec<_>>()
            .join(" ");
        warnings.push(tr!("text.layout.missing_glyphs", list = list));
    }
    let cap_units = face
        .capital_height()
        .map_or(upem * DEFAULT_CAP_EM, f64::from);
    Ok(Shaped {
        lines,
        cap_height_mm: cap_units * scale,
        glyph_paths,
        warnings,
    })
}

/// Relación entre la altura de la mayúscula y el em en las fuentes de una línea. Con ella
/// `size_mm` significa lo mismo (el em) que en las fuentes de contorno y cambiar de una a otra
/// mantiene el tamaño visual parecido.
pub const LINE_FONT_CAP_RATIO: f64 = 0.72;

/// Equivalente de [`shape_and_extract`] para fuentes de un trazo: cada glifo es una sola
/// trayectoria abierta con varios subtrayectos (uno por trazo), sin cerrar.
fn shape_line_font(font: &LineFont, spec: &TextSpec) -> Shaped {
    let unit = spec.size_mm * LINE_FONT_CAP_RATIO / font.cap_units;
    let normalized = source_text(spec)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', &" ".repeat(TAB_SPACES));

    let mut missing: BTreeSet<char> = BTreeSet::new();
    let mut ids: std::collections::HashMap<char, u16> = std::collections::HashMap::new();
    let mut glyph_paths = std::collections::HashMap::new();
    let mut lines = Vec::new();
    let kerning = Kerning::new(spec);
    let mut line_base = 0usize;
    let mut prev: Option<char> = None;
    for text_line in normalized.split('\n') {
        let mut placed = Vec::new();
        let mut pen = 0.0;
        let mut count = 0usize;
        for (i, ch) in text_line.chars().enumerate() {
            count += 1;
            if let (true, Some(p)) = (i > 0, prev) {
                pen += spec.letter_spacing_mm
                    + kerning.gap(line_base + i, p, ch) * spec.size_mm / 1000.0;
            }
            prev = Some(ch);
            let Some(glyph) = font.glyph(ch) else {
                if !ch.is_whitespace() && !ch.is_control() {
                    missing.insert(ch);
                }
                continue;
            };
            let next = ids.len() as u16;
            let id = *ids.entry(ch).or_insert_with(|| {
                let segs = glyph
                    .strokes
                    .iter()
                    .flat_map(|stroke| {
                        stroke.iter().enumerate().map(|(k, &(x, y))| {
                            let to = Point::new(x * unit, y * unit);
                            if k == 0 {
                                PathSeg::MoveTo { to }
                            } else {
                                PathSeg::LineTo { to }
                            }
                        })
                    })
                    .collect();
                glyph_paths.insert(next, BezPath(segs));
                next
            });
            let advance = glyph.advance * unit;
            placed.push(PlacedGlyph {
                id,
                pen_x: pen,
                advance,
                x_offset: 0.0,
                y_offset: 0.0,
            });
            pen += advance;
            if ch == ' ' || ch == '\u{a0}' {
                pen += spec.word_spacing_mm;
            }
        }
        lines.push(Line {
            glyphs: placed,
            width: pen,
        });
        line_base += count + 1;
    }
    let mut warnings = Vec::new();
    if !missing.is_empty() {
        let list: String = missing
            .iter()
            .map(|c| format!("'{c}'"))
            .collect::<Vec<_>>()
            .join(" ");
        warnings.push(tr!("text.layout.missing_glyphs", list = list));
    }
    Shaped {
        lines,
        cap_height_mm: spec.size_mm * LINE_FONT_CAP_RATIO,
        glyph_paths,
        warnings,
    }
}

/// Texto que se le da a la fuente: en mayúsculas si el objeto lo pide.
fn source_text(spec: &TextSpec) -> String {
    if spec.uppercase {
        spec.text.to_uppercase()
    } else {
        spec.text.clone()
    }
}

/// ¿El carácter que originó el glifo en `cluster` es un espacio entre palabras?
fn is_word_space(line: &str, cluster: usize) -> bool {
    line.get(cluster..)
        .and_then(|s| s.chars().next())
        .is_some_and(|c| c == ' ' || c == '\u{a0}')
}

/// Avisos de las funciones que se encienden y la fuente no declara (en GSUB ni GPOS).
fn missing_feature_warnings(face: &Face, features: &[FontFeature]) -> Vec<String> {
    let have = face.layout_tags();
    features
        .iter()
        .filter(|f| {
            f.value > 0 && parse_tag(&f.tag).is_some_and(|t| !have.contains(&t.to_be_bytes()))
        })
        .map(|f| tr!("text.layout.feature_missing", tag = f.tag))
        .collect()
}

/// Recoge los comandos del contorno sin aplanar, ya escalados a mm.
struct GlyphBuilder {
    scale: f64,
    segs: Vec<PathSeg>,
}

impl GlyphBuilder {
    fn pt(&self, x: f32, y: f32) -> Point {
        Point::new(f64::from(x) * self.scale, f64::from(y) * self.scale)
    }
}

impl OutlinePen for GlyphBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        let to = self.pt(x, y);
        self.segs.push(PathSeg::MoveTo { to });
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.pt(x, y);
        self.segs.push(PathSeg::LineTo { to });
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (ctrl, to) = (self.pt(x1, y1), self.pt(x, y));
        self.segs.push(PathSeg::QuadTo { ctrl, to });
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (ctrl1, ctrl2, to) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        self.segs.push(PathSeg::CubicTo { ctrl1, ctrl2, to });
    }
    fn close(&mut self) {
        self.segs.push(PathSeg::Close);
    }
}

fn glyph_outline(face: &Face, id: u16, scale: f64) -> BezPath {
    let mut builder = GlyphBuilder {
        scale,
        segs: Vec::new(),
    };
    // Sin contorno (espacios) devuelve None: queda un trayecto vacío.
    face.outline(id, &mut builder);
    clean(&BezPath(builder.segs))
}

fn near(a: Point, b: Point) -> bool {
    a.dist(b) < EPS_MM
}

/// Quita segmentos degenerados y contornos sin área; todos los subtrayectos quedan cerrados.
/// No cambia el sentido de giro de los contornos.
fn clean(path: &BezPath) -> BezPath {
    let mut out: Vec<PathSeg> = Vec::new();
    let mut contour: Vec<PathSeg> = Vec::new();
    let mut start = Point::new(0.0, 0.0);
    let mut cur = start;
    let mut open = false;

    let flush = |contour: &mut Vec<PathSeg>, out: &mut Vec<PathSeg>| {
        if contour.len() > 1 {
            // Una línea final que vuelve al inicio es redundante: el cierre ya la dibuja.
            let first = match contour[0] {
                PathSeg::MoveTo { to } => to,
                _ => unreachable!("un contorno siempre empieza con MoveTo"),
            };
            if matches!(contour.last(), Some(PathSeg::LineTo { to }) if near(*to, first)) {
                contour.pop();
            }
            contour.push(PathSeg::Close);
            if contour_area(contour).abs() >= MIN_AREA_MM2 {
                out.append(contour);
            }
        }
        contour.clear();
    };

    for seg in &path.0 {
        match *seg {
            PathSeg::MoveTo { to } => {
                flush(&mut contour, &mut out);
                contour.push(*seg);
                start = to;
                cur = to;
                open = true;
            }
            _ if !open => {}
            PathSeg::LineTo { to } => {
                if !near(to, cur) {
                    contour.push(*seg);
                    cur = to;
                }
            }
            PathSeg::QuadTo { ctrl, to } => {
                if !(near(to, cur) && near(ctrl, cur)) {
                    contour.push(*seg);
                    cur = to;
                }
            }
            PathSeg::CubicTo { ctrl1, ctrl2, to } => {
                if !(near(to, cur) && near(ctrl1, cur) && near(ctrl2, cur)) {
                    contour.push(*seg);
                    cur = to;
                }
            }
            PathSeg::Close => {
                flush(&mut contour, &mut out);
                cur = start;
                open = false;
            }
        }
    }
    flush(&mut contour, &mut out);
    BezPath(out)
}

/// Área con signo (fórmula del zapatero) del contorno aplanado.
fn contour_area(segs: &[PathSeg]) -> f64 {
    BezPath(segs.to_vec())
        .flatten(MEASURE_TOL_MM)
        .iter()
        .map(|p| {
            let n = p.points.len();
            (0..n)
                .map(|i| {
                    let (a, b) = (p.points[i], p.points[(i + 1) % n]);
                    a.x * b.y - b.x * a.y
                })
                .sum::<f64>()
                / 2.0
        })
        .sum()
}

/// Coloca los glifos en recta o sobre la trayectoria.
fn place(
    glyph_paths: &std::collections::HashMap<u16, BezPath>,
    lines: &[Line],
    spec: &TextSpec,
    block_width: f64,
    y_shift: f64,
    sampler: Option<&PathSampler>,
    warnings: &mut Vec<String>,
) -> Vec<BezPath> {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    let offset = spec.on_path.map_or(0.0, |o| o.offset_mm);

    for (line_idx, line) in lines.iter().enumerate() {
        let baseline = -(line_idx as f64) * spec.line_spacing * spec.size_mm + y_shift;
        for g in &line.glyphs {
            let Some(base) = glyph_paths.get(&g.id) else {
                continue;
            };
            if base.0.is_empty() {
                continue;
            }
            let placed = match sampler {
                None => {
                    // Ancla en x = 0: izquierda empieza ahí, centro se centra, derecha termina ahí.
                    let x0 = match spec.align {
                        Align::Left => 0.0,
                        Align::Center => -line.width / 2.0,
                        Align::Right => -line.width,
                    };
                    let (dx, dy) = (x0 + g.pen_x + g.x_offset, baseline + g.y_offset);
                    base.map_points(|p| Point::new(p.x + dx, p.y + dy))
                }
                Some(s) => {
                    // El bloque arranca en `offset`; las líneas cortas se alinean dentro del
                    // ancho de la más larga.
                    let slack = block_width - line.width;
                    let x0 = match spec.align {
                        Align::Left => 0.0,
                        Align::Center => slack / 2.0,
                        Align::Right => slack,
                    };
                    let s_mid = offset + x0 + g.pen_x + g.advance / 2.0;
                    if !s.closed && !(0.0..=s.length()).contains(&s_mid) {
                        skipped += 1;
                        continue;
                    }
                    let origin = s.point_at(s_mid);
                    let (tx, ty) = s.direction_at(s_mid, g.advance / 2.0);
                    // Normal a la izquierda del sentido de avance: hacia donde apunta la cabeza.
                    let (nx, ny) = (-ty, tx);
                    let half = g.advance / 2.0;
                    base.map_points(|p| {
                        let u = p.x + g.x_offset - half;
                        let v = p.y + g.y_offset + baseline;
                        Point::new(origin.x + u * tx + v * nx, origin.y + u * ty + v * ny)
                    })
                }
            };
            out.push(placed);
        }
    }

    if let Some(s) = sampler {
        let end = offset + block_width;
        if s.closed {
            if block_width > s.length() + EPS_MM {
                warnings.push(tr!(
                    "text.layout.longer_than_closed",
                    text = format!("{block_width:.2}"),
                    path = format!("{:.2}", s.length())
                ));
            }
        } else if skipped > 0 || end > s.length() + EPS_MM || offset < -EPS_MM {
            warnings.push(tr!(
                "text.layout.does_not_fit",
                text = format!("{block_width:.2}"),
                offset = format!("{offset:.2}"),
                path = format!("{:.2}", s.length()),
                skipped = skipped
            ));
        }
    }
    out
}

fn bounds_of(paths: &[BezPath]) -> Option<Bounds> {
    let mut min = Point::new(f64::INFINITY, f64::INFINITY);
    let mut max = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for path in paths {
        for line in path.flatten(MEASURE_TOL_MM) {
            for p in line.points {
                any = true;
                min = Point::new(min.x.min(p.x), min.y.min(p.y));
                max = Point::new(max.x.max(p.x), max.y.max(p.y));
            }
        }
    }
    any.then_some(Bounds { min, max })
}
