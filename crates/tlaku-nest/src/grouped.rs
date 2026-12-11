//! Acomodo por grupos de corte (por ejemplo, por capa): una hoja se resuelve un grupo a la vez.
//!
//! El primer grupo (el de número menor) se acomoda como si estuviera solo en la hoja. Lo que
//! queda libre se vuelve el contenedor del siguiente (la hoja menos las piezas ya colocadas,
//! con la separación que falta para que no se toquen), y así hasta el último. Cada grupo forma
//! entonces un bloque compacto, y los bloques siguen el orden de los números, que es el orden
//! en que se cortan.
//!
//! Es lo más simple que sirve: no cambia el motor ni la búsqueda (cada fase es un `solve_sheet`
//! normal sobre un contenedor de forma libre, que el motor ya admite), pero cuesta algo de
//! aprovechamiento frente a mezclar todo, porque la búsqueda ya no puede intercalar piezas de
//! grupos distintos. Dos límites: los huecos de las piezas de un grupo no los usan los grupos
//! siguientes, y un grupo que no cabe en lo libre queda sin colocar (no se mezcla a la fuerza).

use crate::leftover::{LeftoverOptions, leftover};
use crate::solve::{Prepared, solve_sheet};
use crate::{NestContainer, NestError, NestOptions, NestPiece, Outcome, Placement};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tlaku_core::{Point, Polyline};

/// Área mínima (mm²) de un trozo libre que se ofrece a los grupos siguientes.
const MIN_FREE_AREA_MM2: f64 = 1.0;
/// Tiempo mínimo de una fase, si queda tanto.
const MIN_PHASE: Duration = Duration::from_millis(300);

/// Los grupos distintos de las copias `genes`, de menor a mayor.
fn groups_of(pieces: &[NestPiece], genes: &[(usize, u32)]) -> Vec<u32> {
    let mut g: Vec<u32> = genes.iter().map(|&(p, _)| pieces[p].group).collect();
    g.sort_unstable();
    g.dedup();
    g
}

/// Contornos de una pieza colocada, en las coordenadas de la hoja.
fn placed_region(pieces: &[NestPiece], pl: &Placement) -> Vec<Polyline> {
    let t = pl.transform;
    pieces[pl.piece]
        .region
        .iter()
        .map(|p| Polyline {
            points: p
                .points
                .iter()
                .map(|q| {
                    Point::new(
                        t[0] * q.x + t[2] * q.y + t[4],
                        t[1] * q.x + t[3] * q.y + t[5],
                    )
                })
                .collect(),
            closed: p.closed,
        })
        .collect()
}

/// Lo que queda libre de `container` tras las piezas `placed`, listo para ser el contenedor del
/// grupo siguiente; `None` si no queda nada. La distancia entre una pieza nueva y una ya colocada
/// debe ser `spacing`, y el motor ya guarda `margin` de cada borde del contenedor (también de los
/// huecos que dejan las piezas): por eso a cada pieza colocada se le suma `spacing - margin`.
fn free_container(
    container: &NestContainer,
    pieces: &[NestPiece],
    placed: &[Placement],
    o: &NestOptions,
) -> Option<NestContainer> {
    let regions: Vec<Vec<Polyline>> = placed.iter().map(|pl| placed_region(pieces, pl)).collect();
    let opts = LeftoverOptions {
        clearance: (o.spacing - o.margin).max(0.0),
        min_width: 0.0,
        min_area: MIN_FREE_AREA_MM2,
    };
    let free: Vec<Polyline> = leftover(container, &regions, &opts)
        .into_iter()
        .flatten()
        .collect();
    (!free.is_empty()).then_some(NestContainer::Region(free))
}

/// Resuelve una hoja con las copias `genes`. Con un solo grupo es exactamente [`solve_sheet`];
/// con varios, una fase por grupo (ver el módulo). `budget` se reparte entre las fases según
/// cuántas copias tiene cada una. El `Outcome` que devuelve y el que ve `progress` son siempre
/// los de la hoja completa (todas las fases hasta ahora), con el aprovechamiento sobre la hoja
/// entera.
#[allow(clippy::too_many_arguments)]
pub fn solve_grouped(
    prepared: &Prepared,
    pieces: &[NestPiece],
    genes: &[(usize, u32)],
    container: &NestContainer,
    o: &NestOptions,
    stop: &AtomicBool,
    started: Instant,
    budget: Duration,
    progress: &mut dyn FnMut(&Outcome),
) -> Result<Outcome, NestError> {
    let groups = groups_of(pieces, genes);
    if groups.len() <= 1 {
        return solve_sheet(
            prepared, genes, container, o, stop, started, budget, progress,
        );
    }
    let full_area = crate::solve::make_container(container, o)?.net_area;
    let deadline = Instant::now() + budget;

    let mut placements: Vec<Placement> = Vec::new();
    let mut placed_area = 0.0;
    let mut unplaced: Vec<(usize, u32)> = Vec::new();
    let mut evaluations = 0u64;
    let mut base_rev = 0u64;
    let mut interrupted = false;
    let mut free = Some(container.clone());

    for (k, &g) in groups.iter().enumerate() {
        let part: Vec<(usize, u32)> = genes
            .iter()
            .copied()
            .filter(|&(p, _)| pieces[p].group == g)
            .collect();
        let later: Vec<(usize, u32)> = genes
            .iter()
            .copied()
            .filter(|&(p, _)| pieces[p].group > g)
            .collect();
        let Some(region) = free.take() else {
            // No queda lugar libre: lo que falta no cabe.
            unplaced.extend(part);
            continue;
        };
        if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
            interrupted = true;
            unplaced.extend(part);
            continue;
        }

        // Tiempo de la fase: su parte de lo que queda, pero no menos de `MIN_PHASE`.
        let left = deadline.saturating_duration_since(Instant::now());
        let share = part.len() as f64 / (part.len() + later.len()).max(1) as f64;
        let phase = left.mul_f64(share).max(left.min(MIN_PHASE));

        let mut last_rev = u64::MAX;
        let mut merged: Option<Outcome> = None;
        let (base_placements, base_area, base_unplaced, base_evals, rev0) = (
            placements.clone(),
            placed_area,
            unplaced.clone(),
            evaluations,
            base_rev,
        );
        let out = {
            let mut obs = |c: &Outcome| {
                if merged.is_none() || c.revision != last_rev {
                    last_rev = c.revision;
                    let mut all = base_placements.clone();
                    all.extend(c.placements.iter().cloned());
                    let mut un = base_unplaced.clone();
                    un.extend(c.unplaced.iter().copied());
                    un.extend(later.iter().copied());
                    un.sort_unstable();
                    let area = base_area + c.placed_area;
                    merged = Some(Outcome {
                        placements: all,
                        unplaced: un,
                        utilization: if full_area > 0.0 {
                            area / full_area * 100.0
                        } else {
                            0.0
                        },
                        placed_area: area,
                        container_area: full_area,
                        evaluations: 0,
                        revision: rev0 + c.revision,
                        interrupted: false,
                        elapsed: Duration::ZERO,
                    });
                }
                if let Some(m) = merged.as_mut() {
                    m.evaluations = base_evals + c.evaluations;
                    m.elapsed = started.elapsed();
                    progress(m);
                }
            };
            solve_sheet(prepared, &part, &region, o, stop, started, phase, &mut obs)?
        };
        evaluations += out.evaluations;
        base_rev += out.revision + 1;
        placed_area += out.placed_area;
        unplaced.extend(out.unplaced.iter().copied());
        placements.extend(out.placements.iter().cloned());
        interrupted |=
            out.interrupted && (stop.load(Ordering::Relaxed) || Instant::now() >= deadline);
        if k + 1 < groups.len() && !interrupted {
            free = free_container(container, pieces, &placements, o);
        }
    }
    unplaced.sort_unstable();
    unplaced.dedup();
    let utilization = if full_area > 0.0 {
        placed_area / full_area * 100.0
    } else {
        0.0
    };
    Ok(Outcome {
        placements,
        unplaced,
        utilization,
        placed_area,
        container_area: full_area,
        evaluations,
        revision: base_rev,
        interrupted,
        elapsed: started.elapsed(),
    })
}
