//! Nombres de los elementos de un SVG importado (`id`, `inkscape:label`, `<title>`).
//!
//! El importador de la app (`tlaku-pipeline`) junta todo lo del mismo color en un solo objeto, y un
//! objeto de Tlaku no tiene campo de nombre. Aquí se vuelve a leer el SVG con `tlaku-svg` (que
//! ahora anota cada curva con su elemento y su nombre) y se casa con los objetos que salieron del
//! pipeline: el objeto de un color tiene, en orden, las curvas de ese color. Con
//! `one_object_per_element` cada elemento del SVG pasa a ser un objeto; el nombre va a la
//! respuesta como mapa `id del objeto -> nombre`.

use std::path::Path;
use tlaku_core::Rgb;
use tlaku_doc::{DesignObject, ObjectKind, VectorObject};

/// Más objetos que esto y el SVG se deja unido por color (un SVG con miles de elementos).
const MAX_SPLIT_OBJECTS: usize = 5_000;
/// Nombres que se listan en una nota de texto.
pub const MAX_NAMES_LISTED: usize = 60;

/// Elemento y nombre de una curva del SVG.
type CurveInfo = (usize, Option<String>);

pub struct Named {
    pub objects: Vec<DesignObject>,
    /// Nombre de cada objeto (misma posición que `objects`).
    pub names: Vec<Option<String>>,
    pub notes: Vec<String>,
}

/// Cuántos nombres distintos trae el SVG (para avisar si se perdieron al juntar por color).
fn distinct(names: impl Iterator<Item = Option<String>>) -> usize {
    let mut seen: Vec<String> = Vec::new();
    for n in names.flatten() {
        if !seen.contains(&n) {
            seen.push(n);
        }
    }
    seen.len()
}

/// Casa los objetos importados de `file` (un SVG) con los nombres de sus elementos. Si el archivo
/// no es un SVG o no se puede casar, devuelve los objetos tal cual (y, si se pidió
/// `per_element`, con una nota que lo explica).
pub fn name_objects(file: &Path, objects: Vec<DesignObject>, per_element: bool) -> Named {
    let plain = |objects: Vec<DesignObject>, notes: Vec<String>| Named {
        names: vec![None; objects.len()],
        objects,
        notes,
    };
    let is_svg = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"));
    if !is_svg {
        let notes = if per_element {
            vec!["one_object_per_element only applies to SVG files; ignored.".to_string()]
        } else {
            Vec::new()
        };
        return plain(objects, notes);
    }
    let Ok(data) = std::fs::read(file) else {
        return plain(objects, Vec::new());
    };
    name_objects_bytes(&data, objects, per_element)
}

/// Como [`name_objects`] para el SVG ya leído (`data` son sus bytes): no toca el disco.
pub fn name_objects_bytes(data: &[u8], objects: Vec<DesignObject>, per_element: bool) -> Named {
    let plain = |objects: Vec<DesignObject>, notes: Vec<String>| Named {
        names: vec![None; objects.len()],
        objects,
        notes,
    };
    let Ok(doc) = tlaku_svg::import_svg_sandboxed(data, 0.05) else {
        return plain(objects, Vec::new());
    };
    // Las curvas de cada color en el orden en que el pipeline las puso en su objeto.
    let mut by_color: Vec<(Rgb, Vec<CurveInfo>)> = Vec::new();
    for c in &doc.curves {
        let entry = (c.element, c.name.clone());
        match by_color.iter_mut().find(|(col, _)| *col == c.color) {
            Some((_, v)) => v.push(entry),
            None => by_color.push((c.color, vec![entry])),
        }
    }
    let total_named = distinct(doc.curves.iter().map(|c| c.name.clone()));
    let mut notes = Vec::new();
    let mut per_element = per_element;
    let elements = doc.curves.iter().map(|c| c.element).max().unwrap_or(0);
    if per_element && elements > MAX_SPLIT_OBJECTS {
        per_element = false;
        notes.push(format!(
            "The SVG has {elements} elements (limit {MAX_SPLIT_OBJECTS} for one_object_per_element); \
             it stays merged by color. Simplify or split the SVG first."
        ));
    }
    let mut out_objects: Vec<DesignObject> = Vec::new();
    let mut out_names: Vec<Option<String>> = Vec::new();
    let mut unmatched = false;
    for o in objects {
        let info = by_color
            .iter()
            .find(|(col, _)| *col == o.layer)
            .map(|x| &x.1);
        let matched = match (&o.kind, info) {
            (ObjectKind::Vector(v), Some(info)) if v.paths.len() == info.len() => Some(info),
            _ => None,
        };
        let Some(info) = matched else {
            unmatched = true;
            out_objects.push(o);
            out_names.push(None);
            continue;
        };
        if per_element {
            // Un objeto por elemento, en orden de aparición.
            let mut groups: Vec<(usize, Option<String>, Vec<usize>)> = Vec::new();
            for (k, (el, name)) in info.iter().enumerate() {
                match groups.iter_mut().find(|g| g.0 == *el) {
                    Some(g) => g.2.push(k),
                    None => groups.push((*el, name.clone(), vec![k])),
                }
            }
            let ObjectKind::Vector(v) = &o.kind else {
                unreachable!("casado como vector");
            };
            for (_, name, idx) in groups {
                let mut piece = o.clone();
                piece.kind = ObjectKind::Vector(VectorObject::new(
                    idx.iter().map(|&k| v.paths[k].clone()).collect(),
                ));
                out_objects.push(piece);
                out_names.push(name);
            }
        } else {
            // Un objeto por color: tiene nombre solo si todas sus curvas lo comparten.
            let first = info.first().and_then(|i| i.1.clone());
            let all_same = first.is_some() && info.iter().all(|i| i.1 == first);
            out_names.push(if all_same { first } else { None });
            out_objects.push(o);
        }
    }
    if unmatched && per_element {
        notes.push(
            "Some imported shapes could not be matched to SVG elements; they stay merged by color."
                .to_string(),
        );
    }
    if !per_element && total_named > out_objects.len() {
        notes.push(format!(
            "The SVG names {total_named} element(s) (id, label or title) but they were merged into {} object(s) by color. \
             Pass one_object_per_element: true to keep one object per element, with the names in the reply.",
            out_objects.len()
        ));
    }
    Named {
        objects: out_objects,
        names: out_names,
        notes,
    }
}

/// Nota de texto `names (id=name): a=Jalisco; b=Colima ...` (recortada a [`MAX_NAMES_LISTED`]).
pub fn names_note(pairs: &[(String, String)]) -> Option<String> {
    if pairs.is_empty() {
        return None;
    }
    let listed: Vec<String> = pairs
        .iter()
        .take(MAX_NAMES_LISTED)
        .map(|(id, n)| format!("{id}={n}"))
        .collect();
    let more = pairs.len().saturating_sub(MAX_NAMES_LISTED);
    Some(format!(
        "SVG names (object id = element name): {}{}",
        listed.join("; "),
        if more > 0 {
            format!("; ... (+{more} more)")
        } else {
            String::new()
        }
    ))
}
