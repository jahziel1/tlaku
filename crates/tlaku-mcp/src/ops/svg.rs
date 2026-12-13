//! `import_svg`: SVG como texto o como archivo de una carpeta permitida.
//!
//! El SVG pasa por el mismo importador que la app (`tlaku-pipeline`, que usa `tlaku-svg`): curvas
//! conservadas, Y hacia arriba, un objeto por color. Un SVG recibido como texto se importa **desde
//! la memoria** (sin archivo temporal y sin leer nada del disco, ni las imágenes que enlace por
//! ruta); por eso un SVG de solo imágenes incrustadas solo se puede importar por `path`.

use super::clean::{flat_of, longest_side_of, world_subpaths};
use super::{Batch, Effects, check_id, positive};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::{LayerRef, resolve_layer};
use crate::svg_names::ElInfo;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use tlaku_doc::{DesignObject, affine};
use tlaku_geom::{nesting_tree, signed_area};

/// Tamaño máximo del SVG que se recibe como texto.
pub const MAX_SVG_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ImportSvg {
    /// Base id of the imported objects: one object keeps it as is; several (one per color) become
    /// `<id>_1`, `<id>_2`... and share the group `<id>`, so `ids: ["<id>"]` in later
    /// operations moves them all. Omit to use "svg".
    pub id: Option<String>,
    /// SVG markup (up to 4 MB). Give this or `path`. Units: mm if the SVG says so, otherwise
    /// 96 px per inch. The SVG's Y axis is flipped to the document's (Y up).
    pub svg: Option<String>,
    /// Path of an `.svg` file inside an allowed folder. Give this or `svg`.
    pub path: Option<String>,
    /// Put everything in this layer (name, `#rrggbb` or index). Default: one layer per SVG color.
    pub layer: Option<LayerRef>,
    /// Move the imported block so its bottom-left corner lands at `[x, y]` mm. Default: keep the
    /// SVG's own position (its bottom-left at the origin).
    pub at: Option<[f64; 2]>,
    /// Keep one object per SVG element (path, rect, circle...) instead of one per color, so
    /// every state/part of a map or drawing is its own object. The notes list `object id =
    /// element name` (its inkscape:label, `<title>` or id). Default false.
    pub one_object_per_element: Option<bool>,
    /// Import only elements with these names (inkscape:label, `<title>`, id, or the nearest
    /// named group's id); `abc*` is a prefix. Implies one_object_per_element.
    pub only: Option<Vec<String>>,
    /// Leave out elements with these names (same rules as only).
    pub skip: Option<Vec<String>>,
    /// Scale proportionally so the box is this wide (mm), e.g. an SVG in px. Not with height_mm.
    /// The box is that of everything imported (a background or sea element included): to size by
    /// the real content use fit_to, or leave the background out with skip.
    pub width_mm: Option<f64>,
    /// Scale proportionally so the box is this tall (mm).
    pub height_mm: Option<f64>,
    /// Size and place by the box of these elements only (same names as only; `abc*` is a prefix):
    /// width_mm/height_mm and `at` refer to that box, and everything else imported is scaled by
    /// the same factor (a sea or frame element does not distort the scale). Implies
    /// one_object_per_element.
    pub fit_to: Option<Vec<String>>,
}

/// Una pieza de `only`/`skip`: el nombre exacto o, si acaba en `*`, un prefijo.
fn name_matches(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => p == name,
    })
}

/// Caja de los objetos cuyo nombre pide `fit_to` (en el sistema del SVG, antes de escalar). Falla,
/// con una muestra de los nombres, si ninguno coincide.
pub fn fit_box(
    objects: &[DesignObject],
    names: &[ElInfo],
    fit_to: &[String],
) -> ToolResult<tlaku_core::Bounds> {
    let hit = objects
        .iter()
        .zip(names)
        .filter(|(_, n)| n.name.as_deref().is_some_and(|n| name_matches(fit_to, n)))
        .filter_map(|(o, _)| o.bounds())
        .reduce(tlaku_doc::union);
    match hit {
        Some(b) => Ok(b),
        None => {
            let sample: Vec<&str> = names
                .iter()
                .filter_map(|n| n.name.as_deref())
                .take(12)
                .collect();
            fail!(
                "No imported element matches fit_to. {}",
                if sample.is_empty() {
                    "The SVG has no element names (id, inkscape:label, title).".to_string()
                } else {
                    format!("Names in the file (first 12): {}.", sample.join(", "))
                }
            )
        }
    }
}

/// Deja solo los objetos que piden `only` y `skip` (por el nombre de su elemento SVG). Falla, con
/// una muestra de los nombres que sí hay, si no queda ninguno. Devuelve cuántos quitó.
pub fn filter_by_names(
    objects: &mut Vec<DesignObject>,
    names: &mut Vec<ElInfo>,
    only: Option<&[String]>,
    skip: Option<&[String]>,
) -> ToolResult<usize> {
    let only = only.filter(|v| !v.is_empty());
    let skip = skip.filter(|v| !v.is_empty());
    if only.is_none() && skip.is_none() {
        return Ok(0);
    }
    names.resize(objects.len(), ElInfo::default());
    let keep: Vec<bool> = names
        .iter()
        .map(|n| {
            let n = n.name.as_deref();
            let hit_only = only.is_none_or(|o| n.is_some_and(|n| name_matches(o, n)));
            let hit_skip = skip.is_some_and(|s| n.is_some_and(|n| name_matches(s, n)));
            hit_only && !hit_skip
        })
        .collect();
    let kept = keep.iter().filter(|k| **k).count();
    if kept == 0 {
        let mut sample: Vec<&str> = Vec::new();
        for n in names.iter().filter_map(|n| n.name.as_ref()) {
            if !sample.contains(&n.as_str()) {
                sample.push(n);
            }
            if sample.len() >= 12 {
                break;
            }
        }
        fail!(
            "No SVG element matches only/skip. {}",
            if sample.is_empty() {
                "The SVG has no element names (id, inkscape:label, title), or it has too many elements to split.".to_string()
            } else {
                format!("Names in the file (first 12): {}.", sample.join(", "))
            }
        );
    }
    let removed = objects.len() - kept;
    let mut k = keep.iter();
    objects.retain(|_| *k.next().unwrap_or(&true));
    let mut k = keep.iter();
    names.retain(|_| *k.next().unwrap_or(&true));
    Ok(removed)
}

/// Qué es material y qué es hueco en lo importado (para descartar un SVG de encaje antes de
/// cortarlo).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PieceStats {
    /// Loose pieces of material (outer closed contours).
    pub pieces: usize,
    /// Pieces under 1 mm on their longest side.
    pub tiny_pieces: usize,
    /// Closed contours nested inside a piece.
    pub holes: usize,
    pub open_lines: usize,
}

/// Más contornos que esto y no se cuentan (el anidamiento es cuadrático).
const MAX_STAT_CONTOURS: usize = 20_000;

/// Cuenta piezas sueltas, huecos y líneas abiertas de los objetos (en mm del documento). `None`
/// si alguno trae demasiados contornos para contarlos.
pub fn piece_stats(objects: &[DesignObject]) -> Option<PieceStats> {
    let mut st = PieceStats {
        pieces: 0,
        tiny_pieces: 0,
        holes: 0,
        open_lines: 0,
    };
    for o in objects {
        let Some(subs) = world_subpaths(o) else {
            continue;
        };
        if subs.len() > MAX_STAT_CONTOURS {
            return None;
        }
        let flats: Vec<_> = subs.iter().map(flat_of).collect();
        let (depth, _) = nesting_tree(&flats);
        for (k, f) in flats.iter().enumerate() {
            if !f.closed {
                st.open_lines += 1;
            } else if f.points.len() < 3 || signed_area(&f.points).abs() < 1e-9 {
                continue;
            } else if depth[k] % 2 == 1 {
                st.holes += 1;
            } else {
                st.pieces += 1;
                if longest_side_of(std::slice::from_ref(f)) < 1.0 {
                    st.tiny_pieces += 1;
                }
            }
        }
    }
    Some(st)
}

impl PieceStats {
    /// Frase para la respuesta; con muchas piezas chicas dice qué hacer.
    pub fn sentence(&self) -> String {
        let mut s = format!(
            "Material check: {} loose piece(s) ({} under 1 mm), {} hole(s){}.",
            self.pieces,
            self.tiny_pieces,
            self.holes,
            if self.open_lines > 0 {
                format!(", {} open line(s)", self.open_lines)
            } else {
                String::new()
            }
        );
        if self.tiny_pieces > 50 || self.pieces > 500 {
            s.push_str(
                " That many small pieces is lace-like: it will hardly cut as one sheet. Consider another file, or remove_small / bridges.",
            );
        }
        s
    }
}

pub fn import_svg(b: &mut Batch, p: &ImportSvg) -> ToolResult<Effects> {
    let base = p.id.as_deref().unwrap_or("svg");
    check_id(base)?;
    let filtered = p.only.as_ref().is_some_and(|v| !v.is_empty())
        || p.skip.as_ref().is_some_and(|v| !v.is_empty());
    let fit_to = p.fit_to.as_deref().filter(|v| !v.is_empty());
    let per_element = p.one_object_per_element.unwrap_or(false) || filtered || fit_to.is_some();
    let (result, names) = match (&p.svg, &p.path) {
        (Some(text), None) => {
            if text.len() > MAX_SVG_BYTES {
                fail!(
                    "The svg text is too large ({} bytes, limit {MAX_SVG_BYTES}).",
                    text.len()
                );
            }
            crate::project::import_svg_text_named(text.as_bytes(), per_element)
        }
        (None, Some(path)) => {
            let file = b.allowed.resolve_read(path, &["svg"])?;
            crate::project::import_untrusted_named(&file, per_element)
        }
        _ => fail!("Give exactly one of svg (the markup) or path (a file in an allowed folder)."),
    }
    .map_err(|e| {
        ToolError::new(format!(
            "{e} Check that the SVG has visible stroked or filled shapes and valid markup."
        ))
    })?;

    let mut objects = result.objects;
    let mut names = names;
    names.resize(objects.len(), ElInfo::default());
    let removed = filter_by_names(
        &mut objects,
        &mut names,
        p.only.as_deref(),
        p.skip.as_deref(),
    )?;
    if objects.is_empty() {
        fail!("The SVG has no paths to import.");
    }

    // Capa destino: la pedida, o las que trae el SVG por color.
    match &p.layer {
        Some(l) => {
            let color = resolve_layer(&mut b.doc, l, true)?;
            for o in &mut objects {
                o.layer = color;
            }
        }
        None => {
            for l in result.new_layers {
                if b.doc.layer(l.color).is_none() {
                    b.doc.layers.push(l);
                }
            }
        }
    }

    // Colocación y tamaño: la caja se escala (si se pidió) y su esquina inferior izquierda va en
    // `at` (por omisión se queda donde está).
    let wanted = match (p.width_mm, p.height_mm) {
        (None, None) => None,
        (Some(w), None) => Some((positive("width_mm", Some(w), "")?, true)),
        (None, Some(h)) => Some((positive("height_mm", Some(h), "")?, false)),
        (Some(_), Some(_)) => {
            fail!("Give width_mm or height_mm, not both (the other follows the proportions).")
        }
    };
    if let Some(at) = p.at
        && (!at[0].is_finite() || !at[1].is_finite())
    {
        fail!("at must be two finite numbers [x, y] in mm.");
    }
    let bounds = match fit_to {
        Some(f) => Some(fit_box(&objects, &names, f)?),
        None => objects
            .iter()
            .filter_map(|o| o.bounds())
            .reduce(tlaku_doc::union),
    };
    let mut scaled_note = None;
    if let Some(bb) = bounds
        && (p.at.is_some() || wanted.is_some())
    {
        let (w, h) = (bb.max.x - bb.min.x, bb.max.y - bb.min.y);
        let k = match wanted {
            None => 1.0,
            Some((v, true)) if w > 1e-9 => v / w,
            Some((v, false)) if h > 1e-9 => v / h,
            Some(_) => {
                fail!("The import has no width or height to scale by (it is a straight line).")
            }
        };
        let to = p.at.unwrap_or([bb.min.x, bb.min.y]);
        let t = affine::compose(
            &affine::translate(to[0], to[1]),
            &affine::compose(
                &affine::scale(k, k),
                &affine::translate(-bb.min.x, -bb.min.y),
            ),
        );
        for o in &mut objects {
            o.transform = affine::compose(&t, &o.transform);
        }
        if wanted.is_some() {
            scaled_note = Some(format!(
                "Scaled by {:.4} ({} {:.2} x {:.2} mm -> {:.2} x {:.2} mm).",
                k,
                if fit_to.is_some() {
                    "fit_to box"
                } else {
                    "file box"
                },
                w,
                h,
                w * k,
                h * k
            ));
        }
    }
    let stats = piece_stats(&objects);

    let many = objects.len() > 1;
    let mut created = Vec::new();
    let mut named_ids: Vec<(String, String)> = Vec::new();
    let mut fills: Vec<crate::svg_names::IdFill> = Vec::new();
    // Con varios objetos, el grupo se llama como el id base y los objetos base_1, base_2...
    for (i, mut o) in objects.into_iter().enumerate() {
        let id = if many {
            b.claim_id(Some(&format!("{base}_{}", i + 1)), base)?
        } else {
            b.claim_id(p.id.as_deref(), "svg")?
        };
        o.id = id.clone();
        if many {
            o.group = Some(base.to_string());
        }
        let info = std::mem::take(&mut names[i]);
        if let Some(n) = info.name {
            named_ids.push((id.clone(), n));
        }
        fills.push((id.clone(), info.fill));
        created.push(id);
        b.push(o);
    }
    let mut notes = result.warnings;
    if per_element {
        // Un nombre que llevan casi todos es el de su grupo (la capa del SVG), no el de cada uno.
        let mut map: std::collections::BTreeMap<String, String> =
            named_ids.iter().cloned().collect();
        if let Some(note) = crate::svg_names::drop_shared_name(&mut map, created.len()) {
            named_ids.retain(|(id, _)| map.contains_key(id));
            notes.push(note);
        }
        notes.extend(crate::svg_names::names_note(&named_ids));
        notes.extend(crate::svg_names::unnamed_note(
            created.len(),
            named_ids.len(),
        ));
    }
    notes.extend(crate::svg_names::fills_note(&fills));
    crate::svg_names::record_fills(&mut b.doc, &fills);
    if removed > 0 {
        notes.push(format!("only/skip left out {removed} element(s)."));
    }
    notes.extend(scaled_note);
    notes.extend(stats.map(|s| s.sentence()));
    Ok(Effects {
        created,
        notes,
        ..Effects::default()
    })
}
