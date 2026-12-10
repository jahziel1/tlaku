//! Comando `recognize_shape`: del trazo a mano a la forma limpia que quiso dibujar (recta, círculo,
//! elipse, rectángulo girado o polígono de 3 a 8 vértices). El cálculo es de
//! `tlaku_geom::recognize_shape`; aquí solo se convierten los tipos. Contrato y umbrales en
//! `docs/diseno-tablet-t4.md`.
//!
//! - `points`: los puntos del trazo en mm de documento (Y hacia arriba), como en `freehand_fit`.
//! - `options.max_rel_error`: error RMS relativo a la diagonal de la caja del trazo por encima del
//!   cual no se reconoce nada (0,06 si no viene).
//!
//! Cálculo puro y sin estado: entra en la lista blanca de la tablet. Devuelve `null` si el trazo
//! es demasiado corto o ninguna forma queda bajo el umbral.

use serde::{Deserialize, Serialize};
use tlaku_core::Point;
use tlaku_geom::{DEFAULT_MAX_REL_ERROR, RecognizeOptions, RecognizedShape, ShapeKind};

/// Opciones del contrato.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct RecognizeShapeOptions {
    pub max_rel_error: Option<f64>,
}

/// Tipo de forma, tal como viaja (`'line' | 'circle' | 'ellipse' | 'rect' | 'polygon'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecognizedKind {
    Line,
    Circle,
    Ellipse,
    Rect,
    Polygon,
}

/// La forma reconocida, con los puntos como `[x, y]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecognizedShapeDto {
    pub kind: RecognizedKind,
    pub error_mm: f64,
    pub rel_error: f64,
    pub center: [f64; 2],
    pub rx: f64,
    pub ry: f64,
    pub rotation_deg: f64,
    pub vertices: Vec<[f64; 2]>,
    pub closed: bool,
}

fn xy(p: Point) -> [f64; 2] {
    [p.x, p.y]
}

impl From<RecognizedShape> for RecognizedShapeDto {
    fn from(s: RecognizedShape) -> Self {
        Self {
            kind: match s.kind {
                ShapeKind::Line => RecognizedKind::Line,
                ShapeKind::Circle => RecognizedKind::Circle,
                ShapeKind::Ellipse => RecognizedKind::Ellipse,
                ShapeKind::Rect => RecognizedKind::Rect,
                ShapeKind::Polygon => RecognizedKind::Polygon,
            },
            error_mm: s.error_mm,
            rel_error: s.rel_error,
            center: xy(s.center),
            rx: s.rx,
            ry: s.ry,
            rotation_deg: s.rotation_deg,
            vertices: s.vertices.into_iter().map(xy).collect(),
            closed: s.closed,
        }
    }
}

/// Núcleo del comando (sin Tauri).
pub fn recognize(
    points: &[[f64; 2]],
    options: Option<RecognizeShapeOptions>,
) -> Option<RecognizedShapeDto> {
    let pts: Vec<Point> = points.iter().map(|p| Point::new(p[0], p[1])).collect();
    let opts = RecognizeOptions {
        max_rel_error: options
            .and_then(|o| o.max_rel_error)
            .unwrap_or(DEFAULT_MAX_REL_ERROR),
    };
    tlaku_geom::recognize_shape(&pts, opts).map(Into::into)
}

/// Reconoce la forma de un trazo a mano (ver la nota del módulo).
#[tauri::command(rename_all = "snake_case")]
pub async fn recognize_shape(
    points: Vec<[f64; 2]>,
    options: Option<RecognizeShapeOptions>,
) -> Result<Option<RecognizedShapeDto>, String> {
    tauri::async_runtime::spawn_blocking(move || recognize(&points, options))
        .await
        .map_err(crate::edit::task_interrupted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(n: usize, r: f64) -> Vec<[f64; 2]> {
        (0..n)
            .map(|i| {
                let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                [30.0 + r * a.cos(), 20.0 + r * a.sin()]
            })
            .collect()
    }

    #[test]
    fn a_circle_comes_back_as_a_circle_with_array_points() {
        let s = recognize(&circle(80, 12.0), None).expect("círculo");
        assert_eq!(s.kind, RecognizedKind::Circle);
        assert!((s.rx - 12.0).abs() < 0.1 && s.rx == s.ry);
        assert!((s.center[0] - 30.0).abs() < 0.1 && (s.center[1] - 20.0).abs() < 0.1);
        assert!(s.closed && s.vertices.is_empty());
    }

    #[test]
    fn the_json_matches_the_contract() {
        let s = recognize(&circle(80, 12.0), Some(RecognizeShapeOptions::default())).unwrap();
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["kind"], "circle");
        assert!(v["center"].as_array().is_some_and(|a| a.len() == 2));
        for k in [
            "error_mm",
            "rel_error",
            "rx",
            "ry",
            "rotation_deg",
            "vertices",
            "closed",
        ] {
            assert!(v.get(k).is_some(), "falta {k}: {v}");
        }
        // Un rectángulo: kind en minúsculas y vértices como pares.
        let rect: Vec<[f64; 2]> = (0..120)
            .map(|i| {
                let t = i as f64 / 120.0 * 4.0;
                let (side, f) = (t.floor() as i32, t.fract() * 40.0);
                match side {
                    0 => [10.0 + f, 10.0],
                    1 => [50.0, 10.0 + f * 0.5],
                    2 => [50.0 - f, 30.0],
                    _ => [10.0, 30.0 - f * 0.5],
                }
            })
            .collect();
        let v = serde_json::to_value(recognize(&rect, None).expect("rect")).unwrap();
        assert_eq!(v["kind"], "rect");
        assert_eq!(v["vertices"].as_array().map(Vec::len), Some(4));
        assert!(v["vertices"][0].as_array().is_some_and(|a| a.len() == 2));
    }

    #[test]
    fn options_arrive_with_defaults_in_json() {
        let o: RecognizeShapeOptions = serde_json::from_str("{}").unwrap();
        assert!(o.max_rel_error.is_none());
        let o: RecognizeShapeOptions = serde_json::from_str(r#"{"max_rel_error": 0.1}"#).unwrap();
        assert_eq!(o.max_rel_error, Some(0.1));
    }

    #[test]
    fn short_or_rough_strokes_return_none() {
        assert!(recognize(&[], None).is_none());
        assert!(recognize(&[[1.0, 1.0], [2.0, 2.0]], None).is_none());
        // Un umbral diminuto rechaza hasta un círculo con ruido.
        let rough: Vec<[f64; 2]> = circle(80, 12.0)
            .iter()
            .enumerate()
            .map(|(i, p)| [p[0] + (i % 3) as f64 * 0.8, p[1]])
            .collect();
        let tight = Some(RecognizeShapeOptions {
            max_rel_error: Some(0.001),
        });
        assert!(recognize(&rough, tight).is_none());
    }

    #[test]
    fn the_command_runs_through_the_async_runtime() {
        let out = tauri::async_runtime::block_on(recognize_shape(circle(80, 12.0), None)).unwrap();
        assert_eq!(out.map(|s| s.kind), Some(RecognizedKind::Circle));
    }
}
