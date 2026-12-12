//! `split`: separar un objeto en una pieza por región cerrada exterior («Separar» de la app).
//!
//! Un SVG de un mapa por estados, o un calco con muchas formas, entra como un solo objeto con
//! muchos subtrayectos. La op usa el mismo reparto que la app (`tlaku_geom::break_groups`, que
//! sale de `nesting_tree`): cada contorno exterior se lleva los huecos que lo rodean de forma
//! inmediata, una isla dentro de un hueco es otra pieza y los trazos abiertos van uno por objeto.

use super::clean::{check_limit, flat_of, longest_side_of, set_world_paths, world_subpaths};
use super::{Batch, Effects, IdList};
use crate::error::ToolResult;
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_geom::break_groups;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SplitOp {
    /// Object or group ids (vector objects; text and images are skipped). Each one is replaced by
    /// its pieces `<id>_1`, `<id>_2`... (same layer, in a group named `<id>`).
    pub ids: IdList,
    /// Keep the holes of each region with it (default true). With false every contour becomes its
    /// own object, holes included.
    pub keep_holes: Option<bool>,
    /// Drop the pieces whose longest side (box) is below this many mm instead of creating them
    /// (specks and loose islands of a trace). Default: keep every piece.
    pub min_size_mm: Option<f64>,
}

/// Cuántas cajas se nombran en la nota de una pieza (el resto va en la lista de la respuesta).
const MAX_NAMED: usize = 6;

pub fn split(b: &mut Batch, p: &SplitOp) -> ToolResult<Effects> {
    let keep_holes = p.keep_holes.unwrap_or(true);
    let min_size = check_limit("min_size_mm", p.min_size_mm)?;
    let mut idx = b.mutable_targets(&p.ids.to_vec())?;
    // De atrás hacia adelante: reemplazar un objeto no mueve los índices de los anteriores.
    idx.sort_unstable();
    let mut fx = Effects::default();
    for i in idx.into_iter().rev() {
        let src = b.doc.objects[i].clone();
        let Some(subs) = world_subpaths(&src) else {
            fx.notes.push(format!(
                "'{}' is not a vector object; skipped (convert text to shapes first).",
                src.id
            ));
            continue;
        };
        let flats: Vec<_> = subs.iter().map(flat_of).collect();
        let mut groups = break_groups(&flats, keep_holes);
        let found = groups.len();
        if let Some(m) = min_size {
            groups.retain(|g| {
                let members: Vec<_> = g.iter().map(|&k| flats[k].clone()).collect();
                longest_side_of(&members) >= m
            });
        }
        let dropped = found - groups.len();
        if groups.is_empty() {
            fx.notes.push(format!(
                "'{}': all {found} piece(s) are below min_size_mm; unchanged (lower it, or delete the object).",
                src.id
            ));
            continue;
        }
        if groups.len() < 2 {
            if dropped == 0 {
                fx.notes.push(format!(
                    "'{}' is a single piece already; unchanged.",
                    src.id
                ));
            } else {
                // Solo queda una pieza grande: el objeto sigue con su id y sin las migajas.
                let keep = groups.remove(0);
                set_world_paths(
                    &mut b.doc.objects[i],
                    keep.iter().map(|&k| subs[k].clone()).collect(),
                );
                fx.notes.push(format!(
                    "'{}': dropped {dropped} piece(s) below {} mm; one piece is left and keeps the id.",
                    src.id,
                    min_size.unwrap_or(0.0)
                ));
                fx.changed.push(src.id.clone());
            }
            continue;
        }
        // El grupo se llama como el objeto original, salvo que ya lo use otro.
        let group = {
            let used = |g: &str| {
                b.doc
                    .objects
                    .iter()
                    .enumerate()
                    .any(|(k, o)| k != i && o.group.as_deref() == Some(g))
            };
            let mut name = src.id.clone();
            let mut n = 1;
            while used(&name) {
                n += 1;
                name = format!("{}_pieces{n}", src.id);
            }
            name
        };
        b.release_id(&src.id);
        let mut pieces = Vec::with_capacity(groups.len());
        for g in &groups {
            let mut o = src.clone();
            o.id = b.fresh_id(&src.id);
            set_world_paths(&mut o, g.iter().map(|&k| subs[k].clone()).collect());
            o.group = Some(group.clone());
            pieces.push(o);
        }
        let (first, last) = (pieces[0].id.clone(), pieces[pieces.len() - 1].id.clone());
        let mut named = String::new();
        for o in pieces.iter().take(MAX_NAMED) {
            if let Some(bb) = o.bounds() {
                named.push_str(&format!(
                    "{} [{:.1}, {:.1}, {:.1}, {:.1}]; ",
                    o.id, bb.min.x, bb.min.y, bb.max.x, bb.max.y
                ));
            }
        }
        fx.notes.push(format!(
            "'{}': split into {} pieces {first}..{last} in group '{group}' (use ids [\"{group}\"] for all){}. \
             Boxes mm: {}{}",
            src.id,
            pieces.len(),
            if dropped > 0 {
                format!(", dropped {dropped} piece(s) below min_size_mm")
            } else {
                String::new()
            },
            named.trim_end_matches("; "),
            if pieces.len() > MAX_NAMED {
                "; ... (boxes of the rest are in objects)".to_string()
            } else {
                String::new()
            }
        ));
        fx.deleted.push(src.id.clone());
        fx.created.extend(pieces.iter().map(|o| o.id.clone()));
        b.doc.objects.splice(i..=i, pieces);
    }
    Ok(fx)
}
