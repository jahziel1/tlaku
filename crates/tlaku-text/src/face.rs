//! Cara de fuente lista para usar: junta el shaping (`harfrust`) y la lectura de tablas y
//! contornos (`skrifa`) con una sola posición de ejes, para que las medidas y los contornos
//! salgan siempre de la misma instancia.

use harfrust::font::Variation;
use harfrust::{Buffer, Direction, Feature, ShapeOptions, ShaperFont};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::pen::PathStyle;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::raw::tables::layout::FeatureParams;
use skrifa::raw::tables::name::NameRecord;
use skrifa::raw::types::{GlyphId, NameId, Tag};
use skrifa::{FontRef, MetadataProvider};
use std::collections::{BTreeMap, BTreeSet};

/// Idioma preferido para los nombres de la fuente: inglés de Estados Unidos (ID de Windows).
const LANG_EN_US: u16 = 0x409;

/// Cara cargada de un archivo de fuente (TTF, OTF o colección).
pub(crate) struct Face<'a> {
    /// Tablas, métricas y contornos.
    font: FontRef<'a>,
    /// La misma fuente para `harfrust`, en la posición de ejes elegida; sus coordenadas
    /// normalizadas son también las de las métricas y los contornos.
    shaping: harfrust::Font,
}

/// Eje de una fuente variable, tal como lo declara `fvar`.
pub(crate) struct Axis {
    pub tag: Tag,
    pub name_id: NameId,
    pub hidden: bool,
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

/// Instancia con nombre de `fvar`: nombre (si existe) y una coordenada por eje.
pub(crate) struct NamedInstance {
    pub name: Option<String>,
    pub coords: Vec<(Tag, f32)>,
}

impl<'a> Face<'a> {
    /// `None` si los bytes no son una fuente válida o el índice no existe.
    pub(crate) fn from_slice(data: &'a [u8], index: u32) -> Option<Self> {
        let font = FontRef::from_index(data, index).ok()?;
        // Sin `head` válida (fuentes solo de mapas de bits, por ejemplo) no hay medidas que usar.
        if font.head().ok()?.units_per_em() == 0 {
            return None;
        }
        // `harfrust` pide los bytes en propiedad: se copian una vez por cara.
        let shaping = harfrust::Font::new(data.to_vec(), index)?;
        Some(Self { font, shaping })
    }

    pub(crate) fn units_per_em(&self) -> u16 {
        self.font.head().map_or(0, |h| h.units_per_em())
    }

    pub(crate) fn is_variable(&self) -> bool {
        self.font.fvar().is_ok()
    }

    /// Fija la posición de los ejes (los ejes que la fuente no tiene se ignoran).
    pub(crate) fn set_variations(&mut self, variations: &[Variation]) {
        self.shaping = self
            .shaping
            .instance_builder()
            .variations(variations)
            .build();
    }

    /// Altura de la mayúscula en unidades de la fuente, si la declara (`OS/2`).
    pub(crate) fn capital_height(&self) -> Option<f32> {
        let location = LocationRef::new(self.shaping.normalized_coords());
        self.font
            .metrics(Size::unscaled(), location)
            .cap_height
            .filter(|h| *h > 0.0)
    }

    /// Da forma a un tramo de texto de una sola dirección (`rtl` = de derecha a izquierda).
    /// Los glifos salen en orden visual, de izquierda a derecha. La escritura (árabe, hebreo,
    /// latín...) se deduce del texto.
    /// Si `harfrust` no puede dar forma al tramo, sale vacío.
    pub(crate) fn shape(&self, text: &str, features: &[Feature], rtl: bool) -> Buffer {
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        buffer.guess_segment_properties();
        let shaper = ShaperFont::new(&self.shaping);
        if harfrust::shape(&shaper, &mut buffer, ShapeOptions::new().features(features)).is_err() {
            return Buffer::new();
        }
        buffer
    }

    /// Dibuja el contorno del glifo en unidades de la fuente. `false` si no tiene contorno
    /// (un espacio, por ejemplo).
    pub(crate) fn outline(&self, glyph: u16, pen: &mut impl OutlinePen) -> bool {
        let location = LocationRef::new(self.shaping.normalized_coords());
        let Some(g) = self
            .font
            .outline_glyphs()
            .get(GlyphId::new(u32::from(glyph)))
        else {
            return false;
        };
        // El punto de partida de cada contorno sigue el estilo de HarfBuzz (el mismo que daba
        // `ttf-parser`), para que los trazos no cambien de lugar de inicio.
        let settings =
            DrawSettings::unhinted(Size::unscaled(), location).with_path_style(PathStyle::HarfBuzz);
        g.draw(settings, pen).is_ok()
    }

    /// Etiquetas de todas las funciones que declaran GSUB y GPOS.
    pub(crate) fn layout_tags(&self) -> BTreeSet<[u8; 4]> {
        let mut out = BTreeSet::new();
        if let Ok(gsub) = self.font.gsub()
            && let Ok(list) = gsub.feature_list()
        {
            out.extend(
                list.feature_records()
                    .iter()
                    .map(|r| r.feature_tag().to_be_bytes()),
            );
        }
        if let Ok(gpos) = self.font.gpos()
            && let Ok(list) = gpos.feature_list()
        {
            out.extend(
                list.feature_records()
                    .iter()
                    .map(|r| r.feature_tag().to_be_bytes()),
            );
        }
        out
    }

    /// Nombre que el diseñador da a cada conjunto estilístico (`ss01`...`ss20`), de los
    /// parámetros de la función en GSUB y la tabla `name`. Solo salen los que lo traen.
    pub(crate) fn stylistic_set_names(&self) -> BTreeMap<[u8; 4], String> {
        let mut out = BTreeMap::new();
        let Ok(gsub) = self.font.gsub() else {
            return out;
        };
        let Ok(list) = gsub.feature_list() else {
            return out;
        };
        for record in list.feature_records() {
            let tag = record.feature_tag().to_be_bytes();
            if !tag.starts_with(b"ss") {
                continue;
            }
            let Ok(feature) = record.feature(list.offset_data()) else {
                continue;
            };
            if let Some(Ok(FeatureParams::StylisticSet(params))) = feature.feature_params()
                && let Some(name) = self.name_string(params.ui_name_id())
            {
                out.entry(tag).or_insert(name);
            }
        }
        out
    }

    /// Ejes de la tabla `fvar` (vacío si la fuente no es variable).
    pub(crate) fn axes(&self) -> Vec<Axis> {
        self.font
            .axes()
            .iter()
            .map(|a| Axis {
                tag: a.tag(),
                name_id: a.name_id(),
                hidden: a.is_hidden(),
                min: a.min_value(),
                default: a.default_value(),
                max: a.max_value(),
            })
            .collect()
    }

    /// Instancias con nombre de `fvar`.
    pub(crate) fn named_instances(&self) -> Vec<NamedInstance> {
        let axes: Vec<Tag> = self.font.axes().iter().map(|a| a.tag()).collect();
        self.font
            .named_instances()
            .iter()
            .map(|inst| NamedInstance {
                name: self.name_string(inst.subfamily_name_id()),
                coords: axes.iter().copied().zip(inst.user_coords()).collect(),
            })
            .collect()
    }

    /// Cadena de la tabla `name`: la inglesa de Windows si existe y, si no, la primera que haya.
    pub(crate) fn name_string(&self, id: NameId) -> Option<String> {
        let name = self.font.name().ok()?;
        let records = name.name_record();
        let text = |r: &NameRecord| {
            let s = r.string(name.string_data()).ok()?.to_string();
            (!s.is_empty()).then_some(s)
        };
        records
            .iter()
            .filter(|r| r.name_id() == id && r.language_id() == LANG_EN_US)
            .find_map(text)
            .or_else(|| records.iter().filter(|r| r.name_id() == id).find_map(text))
    }
}
