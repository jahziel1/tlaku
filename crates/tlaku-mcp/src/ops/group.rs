//! `group` y `ungroup`: agrupan objetos sueltos para moverlos (o acomodarlos con `tlaku_arrange`)
//! como una sola pieza, sin unirlos con un `boolean`.
//!
//! El grupo de primer nivel de un objeto es el primer segmento de su `group` (`a/b` → `a`). `group`
//! pone ese nivel; si el objeto ya estaba en un grupo, se sustituye el de primer nivel y los
//! subgrupos siguen (`a/b` pasa a `nuevo/b`). `ungroup` quita el de primer nivel (`a/b` pasa a `b`,
//! `a` pasa a ningún grupo).
//!
//! Reglas de nombres (las de `rename`): el nombre es un id válido de un solo segmento y no puede ser
//! el id de un objeto. Un grupo que ya existe con ese nombre y tiene miembros que no están en `ids`
//! se **rechaza** en vez de unirse a escondidas; para unir basta incluir el grupo en `ids`
//! (`{"ids": ["viejo", "suelto"], "name": "viejo"}`), pues un id de grupo nombra a todos sus miembros.
//! El registro de un generador de piezas no se toca.

use super::{Batch, Effects, IdList, check_id};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct GroupOp {
    /// Object or group ids to put in one group (`prefix_*` works). They then move, scale and
    /// arrange as one piece. A new name must not be an object id nor an existing group with other
    /// members (include that group in ids to merge it).
    pub ids: IdList,
    /// Name of the top-level group (one id, no `/`). Replaces any top-level group they had.
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct UngroupOp {
    /// Object or group ids to take out of their top-level group (a group id frees all its
    /// members). `a/b` becomes `b`.
    pub ids: IdList,
}

/// Grupo de primer nivel de una ruta.
fn top(group: &str) -> Option<&str> {
    group.split('/').find(|s| !s.is_empty())
}

pub fn group(b: &mut Batch, p: &GroupOp) -> ToolResult<Effects> {
    check_id(&p.name)?;
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    if b.ids.contains(&p.name) || b.doc.objects.iter().any(|o| o.id == p.name) {
        fail!(
            "The group name '{}' is already the id of an object. Pick another name.",
            p.name
        );
    }
    let selected: HashSet<usize> = idx.iter().copied().collect();
    let outside = b
        .doc
        .objects
        .iter()
        .enumerate()
        .filter(|(i, o)| {
            !selected.contains(i) && o.group.as_deref().and_then(top) == Some(p.name.as_str())
        })
        .count();
    if outside > 0 {
        fail!(
            "The group '{}' already exists with {outside} object(s) that are not in ids. Pick another name, or add '{}' to ids to merge it.",
            p.name,
            p.name
        );
    }
    let mut changed = Vec::new();
    for &i in &idx {
        let o = &mut b.doc.objects[i];
        let new = match o.group.as_deref().and_then(|g| g.split_once('/')) {
            Some((_, rest)) if !rest.is_empty() => format!("{}/{rest}", p.name),
            _ => p.name.clone(),
        };
        if o.group.as_deref() != Some(new.as_str()) {
            o.group = Some(new);
            changed.push(o.id.clone());
        }
    }
    let notes = if changed.is_empty() {
        vec![format!(
            "Those objects were already in the group '{}'; nothing changed.",
            p.name
        )]
    } else {
        Vec::new()
    };
    Ok(Effects {
        changed,
        notes,
        ..Effects::default()
    })
}

pub fn ungroup(b: &mut Batch, p: &UngroupOp) -> ToolResult<Effects> {
    let idx = b.mutable_targets(&p.ids.to_vec())?;
    let mut changed = Vec::new();
    for &i in &idx {
        let o = &mut b.doc.objects[i];
        let Some(g) = o.group.as_deref() else {
            continue;
        };
        o.group = g
            .split_once('/')
            .map(|(_, rest)| rest.to_string())
            .filter(|r| !r.is_empty());
        changed.push(o.id.clone());
    }
    let notes = if changed.is_empty() {
        vec!["None of those objects was in a group; nothing changed.".to_string()]
    } else {
        Vec::new()
    };
    Ok(Effects {
        changed,
        notes,
        ..Effects::default()
    })
}
