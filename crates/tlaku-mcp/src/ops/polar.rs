//! `polar_array`: copias reales alrededor de un centro («Matriz circular» de la app).
//!
//! Las transformaciones de las copias salen de la misma regla que los arreglos virtuales de un
//! objeto (`DesignObject::virtual_copies`, `VirtualArray::Circular`): con 360° o más se reparte sin
//! repetir la original; con menos, incluye ambos extremos del arco. Aquí se aplica a un **bloque**
//! (todos los ids juntos): se calcula con un objeto de prueba que ocupa la caja del bloque, y cada
//! transformación se compone con la de cada objeto.

use super::modify::check_pair;
use super::{Batch, Effects, IdList, check_id};
use crate::error::ToolResult;
use crate::fail;
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_core::bezpath::BezPath;
use tlaku_core::{Point, Polyline};
use tlaku_doc::{DesignObject, ObjectKind, VectorObject, VirtualArray, affine};

/// Copias como máximo (el mismo tope que los arreglos de la app).
const MAX_COUNT: u32 = 500;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PolarArrayOp {
    /// Object or group ids to repeat; they are treated as one block (like transform).
    pub ids: IdList,
    /// Total number of pieces around the circle, the original included (2 to 500): count 8 adds
    /// 7 copies.
    pub count: u32,
    /// Center `[x, y]` in mm to rotate around. Default: the center of the box of everything in the
    /// document; if that is the center of these objects themselves, give center_mm (the copies
    /// would land on top of each other).
    pub center_mm: Option<[f64; 2]>,
    /// Total angle in degrees (counter-clockwise). Default 360 (a full circle, evenly spaced). With
    /// less than 360 the first and last pieces sit at both ends of the arc.
    pub angle_deg: Option<f64>,
    /// Turn every copy with the arrangement (default true, like petals). With false each copy
    /// keeps its orientation and only moves along the circle.
    pub rotate_copies: Option<bool>,
    /// Group id for the copies (the original is not in it). Default `<first id>_polar`.
    pub id: Option<String>,
}

pub fn polar_array(b: &mut Batch, p: &PolarArrayOp) -> ToolResult<Effects> {
    if !(2..=MAX_COUNT).contains(&p.count) {
        fail!(
            "count must be between 2 and {MAX_COUNT} (got {}). It counts the original too.",
            p.count
        );
    }
    let sweep = p.angle_deg.unwrap_or(360.0);
    if !sweep.is_finite() || sweep == 0.0 || sweep.abs() > 100_000.0 {
        fail!("angle_deg must be a non-zero finite number of degrees (got {sweep}).");
    }
    let rotate = p.rotate_copies.unwrap_or(true);
    let idx = b.targets(&p.ids.to_vec())?;
    let Some(block) = idx
        .iter()
        .filter_map(|i| b.doc.objects[*i].bounds())
        .reduce(tlaku_doc::union)
    else {
        fail!("The objects have no shape to repeat (empty or images without size).");
    };
    let own = [
        (block.min.x + block.max.x) / 2.0,
        (block.min.y + block.max.y) / 2.0,
    ];
    let center = match p.center_mm {
        Some(c) => check_pair("center_mm", c)?,
        None => {
            let all = b.doc.bounds().unwrap_or(block);
            let c = [(all.min.x + all.max.x) / 2.0, (all.min.y + all.max.y) / 2.0];
            if (c[0] - own[0]).hypot(c[1] - own[1]) < 0.01 {
                fail!(
                    "The center of the document is the center of these objects, so the copies would land on top of each other. \
                     Give center_mm: the point to rotate around, in mm (for example the center of the circle the petals surround)."
                );
            }
            c
        }
    };
    let group = match &p.id {
        Some(g) => {
            check_id(g)?;
            g.clone()
        }
        None => format!("{}_polar", b.doc.objects[idx[0]].id),
    };
    if b.doc
        .objects
        .iter()
        .any(|o| o.id == group || o.group.as_deref() == Some(group.as_str()))
    {
        fail!("'{group}' is already the id of an object or group. Pick another id.");
    }
    // Objeto de prueba con la caja del bloque: de él salen las transformaciones de las copias.
    let rect = Polyline {
        points: vec![
            Point::new(block.min.x, block.min.y),
            Point::new(block.max.x, block.min.y),
            Point::new(block.max.x, block.max.y),
            Point::new(block.min.x, block.max.y),
        ],
        closed: true,
    };
    let mut probe: DesignObject = b.doc.objects[idx[0]].clone();
    probe.kind = ObjectKind::Vector(VectorObject::new(vec![BezPath::from(&rect)]));
    probe.transform = affine::IDENTITY;
    probe.array = Some(VirtualArray::Circular {
        count: p.count,
        center,
        sweep_deg: sweep,
        rotate,
    });
    let copies = probe
        .virtual_copies()
        .map_err(crate::error::ToolError::new)?;
    let sources: Vec<DesignObject> = idx.iter().map(|i| b.doc.objects[*i].clone()).collect();
    let mut created = Vec::new();
    for t in &copies {
        for src in &sources {
            let mut o = src.clone();
            o.id = b.fresh_id(&format!("{}_polar", src.id));
            o.transform = affine::compose(t, &o.transform);
            o.locked = false;
            o.group = Some(group.clone());
            created.push(o.id.clone());
            b.push(o);
        }
    }
    let first = created.first().cloned().unwrap_or_default();
    let last = created.last().cloned().unwrap_or_default();
    Ok(Effects {
        notes: vec![format!(
            "{} copies ({first}..{last}) around [{:.2}, {:.2}] mm in group '{group}' (use ids [\"{group}\"] to move or delete them together); the original stays where it was.",
            copies.len(),
            center[0],
            center[1]
        )],
        created,
        ..Effects::default()
    })
}
