//! Zócalo o patas para elevar la caja.
//!
//! Se hacen apilando capas planas del grosor del material (`capas = altura / grosor`, redondeado)
//! que se pegan entre sí y debajo de la base: no llevan uniones, así que no cambian los paneles de
//! la caja. El zócalo es un marco rectangular retranqueado un grosor del borde de la base; las
//! patas son cuatro cuadrados por capa, que van en las esquinas.
//!
//! # Patas con pestañas ([`Feet::TabbedLegs`])
//!
//! Cuatro láminas de grosor `T` (una por esquina, corriendo a lo largo de X) de la altura pedida
//! con pestañas arriba que entran en ranuras de la base, sin pegamento obligatorio. Cada pata se
//! dibuja en coordenadas de cuerpo `(s, z)`: `s` a lo largo de X desde su borde izquierdo y `z`
//! desde su apoyo en el suelo; el cuerpo es `[0, ancho] x [0, alto]` y las pestañas sobresalen `T`
//! por arriba, justo el grosor de la base, así que quedan a ras. Las pestañas son las celdas
//! impares del reparto de dientes del borde superior (como en los divisores). Las ranuras miden la
//! pestaña más `fit_mm` repartido a ambos lados, y quedan a `2T` del borde exterior: entre ellas y
//! las muescas de los dientes de la base sobra un grosor de material.

use super::dividers::odd_cells;
use super::panels::{Id, Panel, V3};
use super::{BoxParams, Sizes};
use crate::error::PartsError;
use crate::part::Part;
use crate::rectilinear::{Rect, rect_minus_rects};
use serde::{Deserialize, Serialize};
use tlaku_core::{Point, Polyline};
use tlaku_i18n::tr;

/// Qué eleva la caja.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feet {
    None,
    /// Marco rectangular bajo la base.
    Plinth,
    /// Cuatro patas en las esquinas.
    Legs,
    /// Cuatro láminas con pestañas que entran en ranuras de la base.
    TabbedLegs,
}

/// Capas máximas (más de eso es una torre difícil de pegar derecha).
pub(crate) const MAX_LAYERS: usize = 10;

/// Separación entre las cuatro patas de una capa.
const LEG_GAP_MM: f64 = 5.0;

/// Número de capas que da la altura pedida.
pub(crate) fn layers(p: &BoxParams) -> usize {
    ((p.foot_height_mm / p.thickness_mm).round() as usize).max(1)
}

/// Piezas del zócalo o las patas (vacío si no hay) y sus avisos.
pub(crate) fn feet_parts(
    p: &BoxParams,
    sizes: &Sizes,
) -> Result<(Vec<Part>, Vec<String>), PartsError> {
    if matches!(p.feet, Feet::None | Feet::TabbedLegs) {
        return Ok((Vec::new(), Vec::new()));
    }
    let t = p.thickness_mm;
    let n = layers(p);
    if n > MAX_LAYERS {
        return Err(PartsError::field(
            "foot_height_mm",
            tr!("parts.box.feet.too_tall", max = MAX_LAYERS),
        ));
    }
    // Huella del zócalo: la base retranqueada un grosor por lado.
    let (w, d) = (sizes.w - 2.0 * t, sizes.d - 2.0 * t);
    if w.min(d) < 6.0 * t.min(2.0) {
        return Err(PartsError::field(
            "foot_height_mm",
            tr!("parts.box.feet.too_small"),
        ));
    }
    let rim = (4.0 * t).min(w / 3.0).min(d / 3.0);
    let mut parts = Vec::new();
    for layer in 1..=n {
        let part = match p.feet {
            Feet::Plinth => {
                let cuts = rect_minus_rects(w, d, &[Rect::new(rim, rim, w - rim, d - rim)]);
                Part::new(
                    &format!("plinth{layer}"),
                    tr!("parts.box.feet.plinth", n = layer),
                    cuts,
                    Vec::new(),
                )
            }
            _ => {
                let mut cuts: Vec<Polyline> = Vec::new();
                for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let (dx, dy) = (i * (rim + LEG_GAP_MM), j * (rim + LEG_GAP_MM));
                    for mut sq in rect_minus_rects(rim, rim, &[]) {
                        for q in &mut sq.points {
                            *q = Point::new(q.x + dx, q.y + dy);
                        }
                        cuts.push(sq);
                    }
                }
                Part::new(
                    &format!("legs{layer}"),
                    tr!("parts.box.feet.legs", n = layer),
                    cuts,
                    Vec::new(),
                )
            }
        };
        parts.push(part);
    }
    let height = format!("{:.1}", n as f64 * t);
    let warnings = vec![if p.feet == Feet::Plinth {
        tr!(
            "parts.box.feet.note_plinth",
            layers = n,
            height = height,
            inset = format!("{t:.1}")
        )
    } else {
        tr!("parts.box.feet.note_legs", layers = n, height = height)
    }];
    Ok((parts, warnings))
}

/// Una pata con pestañas ya dibujada.
#[derive(Debug, Clone)]
pub(crate) struct Leg {
    /// Número de la pata (desde 1): frontal izquierda, frontal derecha, trasera izquierda, trasera
    /// derecha.
    pub index: usize,
    /// Punto 3D del origen `(0, 0)` de las coordenadas de cuerpo (la lámina corre en +X).
    #[cfg_attr(not(test), allow(dead_code))]
    pub o: V3,
    /// Dónde empieza su grosor en Y.
    #[cfg_attr(not(test), allow(dead_code))]
    pub pos: f64,
    /// Contorno en coordenadas de cuerpo (las pestañas salen por arriba de `alto`).
    pub cuts: Vec<Polyline>,
    /// Intervalos `s` de las pestañas.
    #[cfg_attr(not(test), allow(dead_code))]
    pub tabs: Vec<(f64, f64)>,
}

impl Leg {
    pub fn key(&self) -> String {
        format!("leg{}", self.index)
    }

    pub fn name(&self) -> String {
        tr!("parts.box.feet.tab_leg", n = self.index)
    }
}

/// Ancho de cada pata con pestañas: un cuarto del espacio libre, entre un mínimo y 40 mm.
fn leg_width(sizes: &Sizes, t: f64) -> f64 {
    ((sizes.w - 4.0 * t) / 4.0).min(40.0)
}

/// Patas con pestañas; además abre sus ranuras en la base de la caja. Vacío si no se pidieron.
pub(crate) fn build_tabbed_legs(
    p: &BoxParams,
    sizes: &Sizes,
    panels: &mut [Panel],
    warnings: &mut Vec<String>,
) -> Result<Vec<Leg>, PartsError> {
    if p.feet != Feet::TabbedLegs {
        return Ok(Vec::new());
    }
    let (t, fit) = (p.thickness_mm, p.fit_mm);
    let half = fit / 2.0;
    let lw = leg_width(sizes, t);
    let too_small = lw < (3.0 * t).max(6.0) || sizes.d < 8.0 * t;
    if too_small {
        return Err(PartsError::field(
            "foot_height_mm",
            tr!("parts.box.feet.too_small"),
        ));
    }
    let height = p.foot_height_mm;
    let tabs = odd_cells(0.0, lw, p.finger_mm);
    if tabs.is_empty() {
        return Err(PartsError::field(
            "foot_height_mm",
            tr!("parts.box.feet.too_small"),
        ));
    }
    let inset = 2.0 * t;
    let xs = [inset, sizes.w - inset - lw];
    let ys = [inset, sizes.d - inset - t];
    let mut legs = Vec::new();
    // Cuerpo con las pestañas: rectángulo `[0, lw] x [0, height]` unido a cada pestaña de alto `t`.
    let holes: Vec<Rect> = {
        let mut out = Vec::new();
        let mut at = 0.0;
        for &(a, b) in &tabs {
            if a > at {
                out.push(Rect::new(at, height, a, height + t));
            }
            at = b;
        }
        if lw > at {
            out.push(Rect::new(at, height, lw, height + t));
        }
        out
    };
    let cuts = rect_minus_rects(lw, height + t, &holes);
    let Some(bottom) = panels.iter_mut().find(|pn| pn.id == Id::Bottom) else {
        return Ok(Vec::new());
    };
    let mut slots: Vec<Rect> = Vec::new();
    let mut index = 0;
    for &y in &ys {
        for &x in &xs {
            index += 1;
            for &(a, b) in &tabs {
                // Caja 3D de la ranura en la base: grosor de la pata en Y, la pestaña en X.
                let lo = [x + a - half, y - half, 0.0];
                let hi = [x + b + half, y + t + half, t];
                let (la, lb) = (bottom.local(lo), bottom.local(hi));
                slots.push(Rect::new(la.0, la.1, lb.0, lb.1));
            }
            legs.push(Leg {
                index,
                o: [x, y, -height],
                pos: y,
                cuts: cuts.clone(),
                tabs: tabs.clone(),
            });
        }
    }
    // Las ranuras no pueden pisar las de los divisores (la base ya las tiene).
    for s in &slots {
        if bottom.slots.iter().any(|o| o.overlaps(s)) {
            return Err(PartsError::field(
                "feet",
                tr!("parts.box.feet.slot_conflict"),
            ));
        }
    }
    bottom.slots.extend(slots);
    bottom.rebuild();
    warnings.push(tr!(
        "parts.box.feet.note_tabbed",
        height = format!("{height:.1}"),
        inset = format!("{inset:.1}")
    ));
    Ok(legs)
}

/// Piezas de las patas con pestañas.
pub(crate) fn leg_parts(legs: Vec<Leg>) -> Vec<Part> {
    legs.into_iter()
        .map(|l| Part::new(&l.key(), l.name(), l.cuts, Vec::new()))
        .collect()
}
