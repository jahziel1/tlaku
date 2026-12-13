//! Nombres de los elementos de un SVG importado (`id`, `inkscape:label`, `<title>`).
//!
//! El importador de la app (`tlaku-pipeline`) junta todo lo del mismo color en un solo objeto, y un
//! objeto de Tlaku no tiene campo de nombre. Aquí se vuelve a leer el SVG con `tlaku-svg` (que
//! ahora anota cada curva con su elemento y su nombre) y se casa con los objetos que salieron del
//! pipeline: el objeto de un color tiene, en orden, las curvas de ese color. Con
//! `one_object_per_element` cada elemento del SVG pasa a ser un objeto; el nombre va a la
//! respuesta como mapa `id del objeto -> nombre`.

use std::collections::BTreeMap;
use std::path::Path;
use tlaku_core::Rgb;
use tlaku_doc::{DesignObject, ObjectKind, VectorObject};
use tlaku_svg::SourceFill;

/// Más objetos que esto y el SVG se deja unido por color (un SVG con miles de elementos).
const MAX_SPLIT_OBJECTS: usize = 5_000;
/// Nombres que se listan en una nota de texto.
pub const MAX_NAMES_LISTED: usize = 60;

/// Elemento, nombre y relleno de una curva del SVG.
type CurveInfo = (usize, Option<String>, SourceFill);

/// Lo que se sabe de un objeto por el elemento SVG del que salió.
#[derive(Debug, Clone, Default)]
pub struct ElInfo {
    /// `inkscape:label`, `<title>` o `id` del elemento.
    pub name: Option<String>,
    /// Relleno de origen: `"none"` o `"#rrggbb"`; `None` si no se sabe (no vino de un SVG, es un
    /// degradado o el objeto junta elementos con rellenos distintos).
    pub fill: Option<String>,
}

fn fill_text(f: SourceFill) -> Option<String> {
    match f {
        SourceFill::Unknown => None,
        SourceFill::None => Some("none".to_string()),
        SourceFill::Color(c) => Some(format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)),
    }
}

pub struct Named {
    pub objects: Vec<DesignObject>,
    /// Nombre y relleno de cada objeto (misma posición que `objects`).
    pub names: Vec<ElInfo>,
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
        names: vec![ElInfo::default(); objects.len()],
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
        names: vec![ElInfo::default(); objects.len()],
        objects,
        notes,
    };
    let Ok(doc) = tlaku_svg::import_svg_sandboxed(data, 0.05) else {
        return plain(objects, Vec::new());
    };
    // Las curvas de cada color en el orden en que el pipeline las puso en su objeto.
    let mut by_color: Vec<(Rgb, Vec<CurveInfo>)> = Vec::new();
    for c in &doc.curves {
        let entry = (c.element, c.name.clone(), c.fill);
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
    let mut out_names: Vec<ElInfo> = Vec::new();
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
            out_names.push(ElInfo::default());
            continue;
        };
        if per_element {
            // Un objeto por elemento, en orden de aparición.
            let mut groups: Vec<(usize, ElInfo, Vec<usize>)> = Vec::new();
            for (k, (el, name, fill)) in info.iter().enumerate() {
                match groups.iter_mut().find(|g| g.0 == *el) {
                    Some(g) => g.2.push(k),
                    None => {
                        let meta = ElInfo {
                            name: name.clone(),
                            fill: fill_text(*fill),
                        };
                        groups.push((*el, meta, vec![k]));
                    }
                }
            }
            let ObjectKind::Vector(v) = &o.kind else {
                unreachable!("casado como vector");
            };
            for (_, meta, idx) in groups {
                let mut piece = o.clone();
                piece.kind = ObjectKind::Vector(VectorObject::new(
                    idx.iter().map(|&k| v.paths[k].clone()).collect(),
                ));
                out_objects.push(piece);
                out_names.push(meta);
            }
        } else {
            // Un objeto por color: tiene nombre solo si todas sus curvas lo comparten.
            let first = info.first().and_then(|i| i.1.clone());
            let all_same = first.is_some() && info.iter().all(|i| i.1 == first);
            let fill = info
                .first()
                .map(|i| i.2)
                .filter(|f| info.iter().all(|i| i.2 == *f));
            out_names.push(ElInfo {
                name: if all_same { first } else { None },
                fill: fill.and_then(fill_text),
            });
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

/// Un nombre que comparten casi todos los objetos (al menos 3 y 4 de cada 5) no distingue nada: es
/// el del `<g>` padre que heredó cada elemento sin nombre propio. Se quita de `named` y se devuelve
/// una línea que lo dice; los nombres propios (otros valores) se quedan.
pub fn drop_shared_name(named: &mut BTreeMap<String, String>, total: usize) -> Option<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for n in named.values() {
        *counts.entry(n.as_str()).or_default() += 1;
    }
    let (shared, count) = counts
        .into_iter()
        .max_by_key(|&(_, c)| c)
        .map(|(n, c)| (n.to_string(), c))?;
    if count < 3 || count * 5 < total * 4 {
        return None;
    }
    named.retain(|_, n| *n != shared);
    Some(format!(
        "{count} of {total} objects share the name '{shared}' (their group, not their own): left out of names."
    ))
}

/// Aviso cuando, con un objeto por elemento, algunos objetos no traen nombre propio del SVG: solo
/// tienen un id numerado y no se sabe cuál es cuál sin verlos.
pub fn unnamed_note(total: usize, named: usize) -> Option<String> {
    if total < 2 || named >= total {
        return None;
    }
    Some(format!(
        "{} of {total} objects have no name of their own in the SVG, only a numbered id. To see which \
         is which, call tlaku_render_view with label_objects: true (and color_by: object): every \
         object gets a number and the reply maps number -> id; then name them with the rename op.",
        total - named
    ))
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

/// Fichas de un objeto: `(id, relleno de origen)`.
pub type IdFill = (String, Option<String>);

/// Anota en el documento el relleno de origen de los objetos recién importados (los que no lo
/// saben borran lo que hubiera de un objeto anterior con el mismo id).
pub fn record_fills(doc: &mut tlaku_doc::Document, pairs: &[IdFill]) {
    for (id, fill) in pairs {
        match fill {
            Some(f) => {
                doc.source_fills.insert(id.clone(), f.clone());
            }
            None => {
                doc.source_fills.remove(id);
            }
        }
    }
}

/// Ids separados por comas con las corridas `a_3, a_4, a_5...` abreviadas a `a_3..a_9`; más de
/// `max` elementos se recortan.
pub fn compress_ids(ids: &[String], max: usize) -> String {
    fn split(id: &str) -> Option<(&str, u64)> {
        let (p, n) = id.rsplit_once('_')?;
        Some((p, n.parse().ok()?))
    }
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ids.len() {
        let mut j = i;
        if let Some((p, mut n)) = split(&ids[i]) {
            while j + 1 < ids.len() && split(&ids[j + 1]) == Some((p, n + 1)) {
                j += 1;
                n += 1;
            }
        }
        if j >= i + 2 {
            parts.push(format!("{}..{}", ids[i], ids[j]));
        } else {
            parts.extend(ids[i..=j].iter().cloned());
        }
        i = j + 1;
    }
    let more = parts.len().saturating_sub(max);
    parts.truncate(max);
    let mut s = parts.join(", ");
    if more > 0 {
        s.push_str(&format!(" (+{more} more)"));
    }
    s
}

/// Los ids agrupados por relleno de origen, en el orden en que aparece cada relleno.
pub fn group_by_fill(pairs: &[IdFill]) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for (id, fill) in pairs {
        let key = fill.clone().unwrap_or_else(|| "unknown".to_string());
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(id.clone()),
            None => groups.push((key, vec![id.clone()])),
        }
    }
    groups
}

/// Nota `Source fill in the SVG ...: none: a, b; #efeeee: c_1..c_32`; `None` si ningún objeto
/// trae un relleno conocido (no hay nada que contar).
pub fn fills_note(pairs: &[IdFill]) -> Option<String> {
    if pairs.iter().all(|p| p.1.is_none()) {
        return None;
    }
    let listed: Vec<String> = group_by_fill(pairs)
        .iter()
        .map(|(f, ids)| format!("{f}: {}", compress_ids(ids, 40)))
        .collect();
    Some(format!(
        "Source fill in the SVG (fill none = outline only: it paints nothing, so flatten leaves it alone): {}.",
        listed.join("; ")
    ))
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn compresses_runs_of_consecutive_ids() {
        assert_eq!(
            compress_ids(&ids(&["a_1", "a_2", "a_3", "a_4", "a_7", "b_8", "a_9"]), 40),
            "a_1..a_4, a_7, b_8, a_9"
        );
        assert_eq!(compress_ids(&ids(&["a_1", "a_2"]), 40), "a_1, a_2");
        assert_eq!(
            compress_ids(&ids(&["a", "c", "e", "g"]), 2),
            "a, c (+2 more)"
        );
    }

    #[test]
    fn note_groups_ids_by_fill_and_skips_all_unknown() {
        let p = vec![
            ("m_1".to_string(), Some("#efeeee".to_string())),
            ("m_2".to_string(), Some("none".to_string())),
            ("m_3".to_string(), Some("#efeeee".to_string())),
            ("m_4".to_string(), None),
        ];
        let n = fills_note(&p).unwrap();
        assert!(
            n.contains("#efeeee: m_1, m_3; none: m_2; unknown: m_4"),
            "{n}"
        );
        assert!(fills_note(&[("x".to_string(), None)]).is_none());
    }
}
