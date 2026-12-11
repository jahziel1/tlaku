//! Modo stencil del calco por tonos (`tlaku_trace_image` con `levels` y `stencil`).
//!
//! Cada banda sale como una **plantilla**: la hoja (la caja común de todas las bandas más un
//! margen) menos la banda. Se arma como un solo objeto de contornos par-impar (el rectángulo de la
//! hoja y los contornos de la banda: lo que la banda cubre pasa a ser hueco), y de ahí:
//!
//! 1. `remove_small` quita huecos e islas más chicos que `min_strip_mm` (migajas del calco);
//! 2. una apertura morfológica del material (encoger `min_strip_mm / 2` y volver a inflar) quita las
//!    tiras más finas que `min_strip_mm`; redondea de paso las esquinas del material con ese radio;
//! 3. `bridges` une cada isla suelta (el centro de una «O») a la hoja con puentes de
//!    `bridge_width_mm`.
//!
//! Las operaciones son las mismas de `tlaku_apply_ops` (`clean.rs`, `bridges.rs`), no una copia.

use super::bridges::{self, BridgesOp};
use super::clean::{self, RemoveSmallOp, set_world_paths, world_subpaths};
use super::{Batch, IdList};
use crate::error::ToolResult;
use tlaku_core::bezpath::BezPath;
use tlaku_core::{Point, Polyline};
use tlaku_geom::Join;

/// Parámetros ya validados del modo stencil.
#[derive(Debug, Clone, Copy)]
pub struct StencilParams {
    /// Margen de hoja alrededor de la caja común (mm, > 0).
    pub margin_mm: f64,
    /// Ancho de cada puente (mm); 0 = sin puentes.
    pub bridge_width_mm: f64,
    /// Tiras de material más finas que esto se limpian (mm); 0 = no se limpia.
    pub min_strip_mm: f64,
}

/// Convierte el objeto `id` (los contornos de una banda, en coordenadas de cualquier
/// transformación) en la plantilla de esa banda sobre la hoja `sheet = [x0, y0, x1, y1]` (mm del
/// documento). Devuelve las notas de la limpieza (vacías si no hubo nada que decir).
pub fn make_stencil(
    b: &mut Batch,
    id: &str,
    sheet: [f64; 4],
    p: &StencilParams,
) -> ToolResult<Vec<String>> {
    let mut notes = Vec::new();
    let Some(i) = b.doc.objects.iter().position(|o| o.id == id) else {
        return Ok(notes);
    };
    let Some(mut paths) = world_subpaths(&b.doc.objects[i]) else {
        return Ok(notes);
    };
    let rect = Polyline {
        points: vec![
            Point::new(sheet[0], sheet[1]),
            Point::new(sheet[2], sheet[1]),
            Point::new(sheet[2], sheet[3]),
            Point::new(sheet[0], sheet[3]),
        ],
        closed: true,
    };
    paths.insert(0, BezPath::from(&rect));
    set_world_paths(&mut b.doc.objects[i], paths);
    let ids = IdList::One(id.to_string());

    if p.min_strip_mm > 0.0 {
        let fx = clean::remove_small(
            b,
            &RemoveSmallOp {
                ids: ids.clone(),
                min_area_mm2: None,
                min_size_mm: Some(p.min_strip_mm),
                what: None,
            },
        )?;
        notes.extend(
            fx.notes
                .into_iter()
                .filter(|n| !n.contains("nothing below")),
        );
        // Apertura: las tiras de material más angostas que `min_strip_mm` desaparecen.
        let r = p.min_strip_mm / 2.0;
        let polys: Vec<Polyline> = b.doc.objects[i]
            .polylines_with(super::FLATTEN_MM)
            .into_iter()
            .filter(|q| q.closed)
            .collect();
        let tol = (r / 20.0).clamp(0.002, 0.01);
        let eroded = tlaku_geom::offset(&polys, -r, Join::Round, tol);
        let opened = if eroded.is_empty() {
            Vec::new()
        } else {
            tlaku_geom::offset(&eroded, r, Join::Round, tol)
        };
        if opened.is_empty() {
            notes.push(format!(
                "'{id}': every strip is thinner than min_strip_mm ({} mm); left as it is (lower min_strip_mm).",
                p.min_strip_mm
            ));
        } else {
            let before: f64 = region_area(&polys);
            let after: f64 = region_area(&opened);
            set_world_paths(
                &mut b.doc.objects[i],
                opened.iter().map(BezPath::from).collect(),
            );
            if before - after > 1e-6 {
                notes.push(format!(
                    "'{id}': thin strips under {} mm cleaned ({:.1} mm2 of material removed).",
                    p.min_strip_mm,
                    before - after
                ));
            }
        }
    }
    if p.bridge_width_mm > 0.0 {
        let fx = bridges::bridges(
            b,
            &BridgesOp {
                ids,
                width_mm: p.bridge_width_mm,
                min_per_island: None,
                angle_deg: None,
            },
        )?;
        notes.extend(fx.notes);
    }
    Ok(notes)
}

/// Área del material de una región par-impar (contornos cerrados).
fn region_area(polys: &[Polyline]) -> f64 {
    crate::measure::area_perimeter(polys).1.unwrap_or(0.0)
}
