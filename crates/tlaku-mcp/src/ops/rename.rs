//! `rename`: cambia el id de objetos (o el nombre de grupos) sin tocar su geometría.
//!
//! El id es el único nombre de un objeto: tras importar un mapa salen `raw_3`..`raw_34` y la IA
//! necesita llamarlos `sonora`, `chihuahua`... Se pasa un **mapa** `{viejo: nuevo}` y no dos
//! listas paralelas: con 30 objetos no hay forma de desalinear el orden y un nombre repetido se ve.
//!
//! Los renombres son simultáneos, así que se pueden intercambiar dos ids (`a`↔`b`). Lo que el
//! documento guarda por id se mueve con el objeto: `Document.source_fills` (objetos) y
//! `Document.generators` (el id del grupo que regeneró el generador). `OpenDoc.trace_memos` va por
//! capa, no por id, y no cambia.
//!
//! Una clave que es id de objeto renombra el objeto; si no, es un grupo: se cambia ese nombre (y los
//! subgrupos `g/...`) en todos sus miembros. Los grupos anidados se escriben `a/b`.

use super::{Batch, Effects, check_id};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RenameOp {
    /// `{"old_id": "new_id"}` for objects or groups (no `*`). Applied together, so two ids can swap
    /// names. Ids: 1-64 letters, digits, `_`, `-`, `.`; a group may be nested as `a/b`.
    pub map: BTreeMap<String, String>,
}

/// Nombres de grupo del documento: cada ruta completa y cada prefijo (`a/b/c` → `a`, `a/b`, `a/b/c`).
fn group_names<'a>(groups: impl Iterator<Item = &'a str>) -> HashSet<String> {
    let mut out = HashSet::new();
    for g in groups {
        let mut acc = String::new();
        for seg in g.split('/').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            out.insert(acc.clone());
        }
    }
    out
}

/// Cambia el prefijo `old` de una ruta de grupo por `new` (`old` exacto o `old/...`).
fn move_group(group: &str, old: &str, new: &str) -> Option<String> {
    if group == old {
        return Some(new.to_string());
    }
    group
        .strip_prefix(old)
        .and_then(|rest| rest.strip_prefix('/'))
        .map(|rest| format!("{new}/{rest}"))
}

pub fn rename(b: &mut Batch, p: &RenameOp) -> ToolResult<Effects> {
    if p.map.is_empty() {
        fail!("map is empty: give {{\"old_id\": \"new_id\"}} pairs.");
    }
    let existing_groups = group_names(b.doc.objects.iter().filter_map(|o| o.group.as_deref()));
    // Qué se renombra: objetos por índice, grupos por ruta.
    let mut objects: Vec<(usize, String)> = Vec::new();
    let mut groups: Vec<(String, String)> = Vec::new();
    for (old, new) in &p.map {
        if old.contains('*') {
            fail!("'{old}': a prefix with '*' cannot be renamed. List each id.");
        }
        if old == new {
            continue;
        }
        if let Some(i) = b.doc.objects.iter().position(|o| o.id == *old) {
            check_id(new)?;
            objects.push((i, new.clone()));
        } else if existing_groups.contains(old.as_str()) {
            for seg in new.split('/') {
                check_id(seg)?;
            }
            groups.push((old.clone(), new.clone()));
        } else {
            // Mismo mensaje que el resto de las operaciones: lista ids que sí existen.
            return match b.targets(std::slice::from_ref(old)) {
                Err(e) => Err(e),
                Ok(_) => Err(crate::error::ToolError::new(format!(
                    "No object or group with id '{old}'."
                ))),
            };
        }
    }
    if objects.is_empty() && groups.is_empty() {
        return Ok(Effects {
            notes: vec!["Every new id equals the old one; nothing to rename.".to_string()],
            ..Effects::default()
        });
    }

    // Dos claves de grupo que se pisan (`a` y `a/b`) darían un resultado ambiguo.
    for (a, _) in &groups {
        for (c, _) in &groups {
            if a != c && c.starts_with(&format!("{a}/")) {
                fail!(
                    "Cannot rename the groups '{a}' and '{c}' in the same call: '{c}' is inside '{a}'. Rename '{a}' (its subgroups follow) or use two operations."
                );
            }
        }
    }

    // Lo que cambia, ya calculado: ids nuevos y grupos nuevos de cada objeto.
    let by_index: HashMap<usize, &String> = objects.iter().map(|(i, n)| (*i, n)).collect();
    let new_group_of = |g: &str| -> Option<String> {
        groups.iter().find_map(|(old, new)| move_group(g, old, new))
    };
    let mut locked: Vec<String> = Vec::new();
    let mut final_ids: Vec<String> = Vec::with_capacity(b.doc.objects.len());
    let mut final_group: Vec<Option<String>> = Vec::with_capacity(b.doc.objects.len());
    for (i, o) in b.doc.objects.iter().enumerate() {
        let id = by_index.get(&i).map_or(&o.id, |n| *n);
        let moved = o.group.as_deref().and_then(new_group_of);
        if o.locked && (by_index.contains_key(&i) || moved.is_some()) {
            locked.push(o.id.clone());
        }
        final_ids.push(id.clone());
        final_group.push(moved.or_else(|| o.group.clone()));
    }
    if !locked.is_empty() {
        fail!(
            "Object(s) {} are locked by the user and cannot be renamed. Ask the user to unlock them in Tlaku.",
            locked.join(", ")
        );
    }

    // Choques: ids repetidos, y ids que serían también un nombre de grupo (una referencia sería
    // ambigua: gana el objeto).
    let after_groups = group_names(final_group.iter().filter_map(|g| g.as_deref()));
    let mut count: HashMap<&str, usize> = HashMap::new();
    for id in &final_ids {
        *count.entry(id.as_str()).or_insert(0) += 1;
    }
    for (_, new) in &objects {
        if count[new.as_str()] > 1 {
            fail!(
                "The new id '{new}' is repeated or already used by another object. Pick another id."
            );
        }
        if after_groups.contains(new.as_str()) {
            fail!("The new id '{new}' is already the name of a group. Pick another id.");
        }
    }
    let renamed_away: HashSet<&str> = groups.iter().map(|(o, _)| o.as_str()).collect();
    let mut seen_new: HashSet<&str> = HashSet::new();
    for (old, new) in &groups {
        if !seen_new.insert(new.as_str()) {
            fail!("The new group name '{new}' is given twice.");
        }
        if count.contains_key(new.as_str()) {
            fail!("The new group name '{new}' is already the id of an object. Pick another name.");
        }
        if existing_groups.contains(new.as_str()) && !renamed_away.contains(new.as_str()) {
            fail!(
                "The group '{new}' already exists, so renaming '{old}' to it would merge them. Pick another name."
            );
        }
    }

    // Aplicar.
    let mut changed: Vec<String> = Vec::new();
    for (i, o) in b.doc.objects.iter().enumerate() {
        if by_index.contains_key(&i) || final_group[i] != o.group {
            changed.push(final_ids[i].clone());
        }
    }
    let old_ids: Vec<(usize, String)> = objects
        .iter()
        .map(|(i, _)| (*i, b.doc.objects[*i].id.clone()))
        .collect();
    // El relleno de origen sigue al objeto; el de un id nuevo que otro objeto dejó atrás no.
    let mut fills: Vec<(String, String)> = Vec::new();
    for (_, old) in &old_ids {
        if let Some(f) = b.doc.source_fills.remove(old) {
            fills.push((old.clone(), f));
        }
    }
    for (_, new) in &objects {
        b.doc.source_fills.remove(new);
    }
    for ((_, old), (_, new)) in old_ids.iter().zip(&objects) {
        if let Some((_, f)) = fills.iter().find(|(o, _)| o == old) {
            b.doc.source_fills.insert(new.clone(), f.clone());
        }
        b.release_id(old);
    }
    for (_, new) in &objects {
        b.ids.insert(new.clone());
    }
    for (i, o) in b.doc.objects.iter_mut().enumerate() {
        o.id.clone_from(&final_ids[i]);
        o.group.clone_from(&final_group[i]);
    }
    for g in &mut b.doc.generators {
        if let Some(new) = new_group_of(&g.group) {
            g.group = new;
        }
    }
    Ok(Effects {
        changed,
        ..Effects::default()
    })
}
