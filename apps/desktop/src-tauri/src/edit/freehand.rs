//! Comando `freehand_fit`: del trazo a mano (lápiz, ratón o dedo) a un camino limpio de línea
//! central. El cálculo es de `tlaku_geom::fit_freehand`; aquí solo se convierten los tipos.
//!
//! - `points`: los puntos del trazo en mm de documento (Y hacia arriba), ya suavizados por la
//!   interfaz. La presión del lápiz no viaja: no afecta a la geometría.
//! - `neighbors`: objetos del dibujo a cuyos extremos se puede unir el trazo (solo cuentan sus
//!   caminos abiertos; se aplanan con sus transformaciones). Vacío si no se quiere unir.
//! - `options`: tolerancia (mm, la calcula la interfaz según el zoom), tolerancia de cierre y de
//!   unión (0 = apagado) y ajuste a ángulos de 0/45/90°.
//!
//! Devuelve `null` si el trazo es un punto (nada que agregar).

use serde::{Deserialize, Serialize};
use tlaku_core::{Point, Polyline};
use tlaku_doc::{BezPath, DesignObject, ObjectKind};
use tlaku_geom::{FreehandOptions, fit_freehand};

/// Error máximo (mm) al aplanar los vecinos para buscar sus extremos.
const FLATTEN_MM: f64 = 0.01;

/// Opciones del contrato (todas en mm salvo `snap_angles`).
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct FreehandFitOptions {
    pub tolerance: f64,
    #[serde(default)]
    pub close_tolerance: f64,
    #[serde(default)]
    pub join_tolerance: f64,
    #[serde(default)]
    pub snap_angles: bool,
}

/// Camino ajustado y qué pasó con sus extremos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FreehandFit {
    pub path: BezPath,
    pub closed: bool,
    pub joined_start: bool,
    pub joined_end: bool,
    pub nodes: usize,
}

/// Núcleo del comando (sin Tauri).
pub fn fit(
    points: &[[f64; 2]],
    neighbors: &[DesignObject],
    options: FreehandFitOptions,
) -> Option<FreehandFit> {
    let pts: Vec<Point> = points.iter().map(|p| Point::new(p[0], p[1])).collect();
    let open: Vec<Polyline> = if options.join_tolerance > 0.0 {
        neighbors
            .iter()
            .filter(|o| !matches!(o.kind, ObjectKind::Image(_)))
            .flat_map(|o| o.polylines_with(FLATTEN_MM))
            .filter(|p| !p.closed)
            .collect()
    } else {
        Vec::new()
    };
    let r = fit_freehand(
        &pts,
        &open,
        &FreehandOptions {
            tolerance: options.tolerance,
            close_tolerance: options.close_tolerance,
            join_tolerance: options.join_tolerance,
            snap_angles: options.snap_angles,
        },
    )?;
    Some(FreehandFit {
        path: r.path,
        closed: r.closed,
        joined_start: r.joined_start,
        joined_end: r.joined_end,
        nodes: r.nodes,
    })
}

/// Ajusta un trazo a mano a un camino limpio (ver la nota del módulo).
#[tauri::command(rename_all = "snake_case")]
pub async fn freehand_fit(
    points: Vec<[f64; 2]>,
    neighbors: Vec<DesignObject>,
    options: FreehandFitOptions,
) -> Result<Option<FreehandFit>, String> {
    tauri::async_runtime::spawn_blocking(move || fit(&points, &neighbors, options))
        .await
        .map_err(crate::edit::task_interrupted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlaku_core::Rgb;
    use tlaku_doc::{VectorObject, affine};

    fn opts() -> FreehandFitOptions {
        FreehandFitOptions {
            tolerance: 0.1,
            close_tolerance: 0.0,
            join_tolerance: 0.0,
            snap_angles: false,
        }
    }

    fn circle_points(closed_gap: f64) -> Vec<[f64; 2]> {
        let sweep = 360.0 - closed_gap;
        (0..120)
            .map(|i| {
                let a = (sweep * i as f64 / 119.0).to_radians();
                [30.0 + 15.0 * a.cos(), 30.0 + 15.0 * a.sin()]
            })
            .collect()
    }

    fn open_line(id: &str, a: [f64; 2], b: [f64; 2]) -> DesignObject {
        let poly = Polyline {
            points: vec![Point::new(a[0], a[1]), Point::new(b[0], b[1])],
            closed: false,
        };
        DesignObject {
            id: id.into(),
            layer: Rgb(255, 0, 0),
            transform: affine::IDENTITY,
            kind: ObjectKind::Vector(VectorObject::new(vec![BezPath::from(&poly)])),
            locked: false,
            hidden: false,
            group: None,
            priority: None,
            power_scale: None,
            shape: None,
            start: None,
            manual_tabs: Vec::new(),
            array: None,
        }
    }

    #[test]
    fn a_loop_closes_and_a_dot_is_ignored() {
        let o = FreehandFitOptions {
            close_tolerance: 2.0,
            ..opts()
        };
        let r = fit(&circle_points(2.0), &[], o).expect("trazo");
        assert!(r.closed && r.nodes <= 8);
        assert!(fit(&[[1.0, 1.0], [1.0, 1.0]], &[], opts()).is_none());
    }

    #[test]
    fn joins_to_the_open_end_of_a_neighbor_object() {
        let line: Vec<[f64; 2]> = (0..60).map(|i| [10.0 + i as f64 * 0.5, 10.0]).collect();
        let neighbor = open_line("a", [40.2, 10.2], [60.0, 10.2]);
        let o = FreehandFitOptions {
            join_tolerance: 1.0,
            ..opts()
        };
        let r = fit(&line, std::slice::from_ref(&neighbor), o).unwrap();
        assert!(r.joined_end && !r.joined_start);
        // Sin tolerancia de unión no mira a los vecinos.
        let r = fit(&line, &[neighbor], opts()).unwrap();
        assert!(!r.joined_end);
    }

    #[test]
    fn options_arrive_with_defaults_in_json() {
        let o: FreehandFitOptions = serde_json::from_str(r#"{"tolerance": 0.2}"#).unwrap();
        assert!(o.close_tolerance == 0.0 && !o.snap_angles);
    }
}
