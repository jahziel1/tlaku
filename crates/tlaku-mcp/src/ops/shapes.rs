//! `add_shape`: primitivas y datos de trayectoria SVG.

use super::{Batch, Effects, geom, new_object, positive};
use crate::error::ToolResult;
use crate::fail;
use crate::layers::{LayerRef, layer_or_default};
use schemars::JsonSchema;
use serde::Deserialize;
use tlaku_core::bezpath::BezPath;
use tlaku_doc::{ObjectKind, VectorObject};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    /// Needs w_mm, h_mm. `at` is the bottom-left corner unless anchor is "center".
    Rect,
    /// Needs w_mm, h_mm, r_mm (corner radius, at most half of the smaller side).
    RoundedRect,
    /// Needs d_mm (diameter). `at` is the center unless anchor is "bottom_left".
    Circle,
    /// Needs w_mm, h_mm (full axes). `at` is the center unless anchor is "bottom_left".
    Ellipse,
    /// Either points (vertices, closed unless closed=false) or sides + d_mm (regular polygon
    /// with that circumscribed diameter, first vertex up; `at` is the center).
    Polygon,
    /// Needs d: SVG path data written directly in mm with Y pointing UP (the document
    /// convention). Arcs and relative commands are fine. For SVG-style Y-down artwork use
    /// the import_svg op instead.
    Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    BottomLeft,
    Center,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AddShape {
    /// Id for the new object (letters, digits, `_`, `-`, `.`, up to 64). Omit to let the server
    /// choose one (`rect_1`, `circle_1`...); the response always lists the ids created.
    pub id: Option<String>,
    pub shape: ShapeKind,
    /// Layer name, `#rrggbb` color or index. Created if it does not exist. Default: the first
    /// layer of the document.
    pub layer: Option<LayerRef>,
    /// Position `[x, y]` in mm of the anchor point (default `[0, 0]`). For polygon with `points`
    /// and for path it is an offset added to every coordinate.
    pub at: Option<[f64; 2]>,
    /// Which point of the shape `at` refers to. Default: `bottom_left` for rect and
    /// rounded_rect, `center` for circle, ellipse and regular polygons.
    pub anchor: Option<Anchor>,
    /// Width in mm (rect, rounded_rect, ellipse).
    pub w_mm: Option<f64>,
    /// Height in mm (rect, rounded_rect, ellipse).
    pub h_mm: Option<f64>,
    /// Corner radius in mm (rounded_rect).
    pub r_mm: Option<f64>,
    /// Diameter in mm (circle; regular polygon).
    pub d_mm: Option<f64>,
    /// Number of sides, 3 to 256 (regular polygon).
    pub sides: Option<u32>,
    /// Vertices `[[x, y], ...]` in mm (polygon, at least 2; at least 3 if closed).
    pub points: Option<Vec<[f64; 2]>>,
    /// Polygon with `points`: `false` leaves an open polyline. Default `true`.
    pub closed: Option<bool>,
    /// SVG path data (path).
    pub d: Option<String>,
}

fn pt(v: Option<[f64; 2]>) -> ToolResult<[f64; 2]> {
    let v = v.unwrap_or([0.0, 0.0]);
    if !v[0].is_finite() || !v[1].is_finite() {
        fail!("at must be two finite numbers [x, y] in mm.");
    }
    Ok(v)
}

pub fn add_shape(b: &mut Batch, p: &AddShape) -> ToolResult<Effects> {
    let at = pt(p.at)?;
    let anchor = |default: Anchor| p.anchor.unwrap_or(default);
    let shape = p.shape;

    // Campos que esta forma no usa: se rechazan en vez de ignorarlos en silencio.
    let used: &[&str] = match shape {
        ShapeKind::Rect => &["w_mm", "h_mm"],
        ShapeKind::RoundedRect => &["w_mm", "h_mm", "r_mm"],
        ShapeKind::Circle => &["d_mm"],
        ShapeKind::Ellipse => &["w_mm", "h_mm"],
        ShapeKind::Polygon => &["points", "closed", "sides", "d_mm"],
        ShapeKind::Path => &["d"],
    };
    let given = [
        ("w_mm", p.w_mm.is_some()),
        ("h_mm", p.h_mm.is_some()),
        ("r_mm", p.r_mm.is_some()),
        ("d_mm", p.d_mm.is_some()),
        ("sides", p.sides.is_some()),
        ("points", p.points.is_some()),
        ("closed", p.closed.is_some()),
        ("d", p.d.is_some()),
    ];
    for (name, set) in given {
        if set && !used.contains(&name) {
            fail!(
                "A {} does not use '{name}'. Fields for it: {}.",
                shape_name(shape),
                used.join(", ")
            );
        }
    }

    let path: BezPath = match shape {
        ShapeKind::Rect => {
            let w = positive("w_mm", p.w_mm, "for a rect")?;
            let h = positive("h_mm", p.h_mm, "for a rect")?;
            let (x, y) = corner(at, anchor(Anchor::BottomLeft), w, h);
            geom::rect(x, y, w, h)
        }
        ShapeKind::RoundedRect => {
            let w = positive("w_mm", p.w_mm, "for a rounded_rect")?;
            let h = positive("h_mm", p.h_mm, "for a rounded_rect")?;
            let Some(r) = p.r_mm else {
                fail!("r_mm (corner radius) is required for a rounded_rect.");
            };
            let max = w.min(h) / 2.0;
            if !r.is_finite() || r < 0.0 || r > max + 1e-9 {
                fail!(
                    "r_mm must be between 0 and {max} mm (half of the smaller side {w} x {h}); got {r}."
                );
            }
            let (x, y) = corner(at, anchor(Anchor::BottomLeft), w, h);
            if r < 1e-9 {
                geom::rect(x, y, w, h)
            } else {
                geom::rounded_rect(x, y, w, h, r)
            }
        }
        ShapeKind::Circle => {
            let d = positive("d_mm", p.d_mm, "for a circle (diameter)")?;
            let (cx, cy) = center(at, anchor(Anchor::Center), d, d);
            geom::ellipse(cx, cy, d / 2.0, d / 2.0)
        }
        ShapeKind::Ellipse => {
            let w = positive("w_mm", p.w_mm, "for an ellipse")?;
            let h = positive("h_mm", p.h_mm, "for an ellipse")?;
            let (cx, cy) = center(at, anchor(Anchor::Center), w, h);
            geom::ellipse(cx, cy, w / 2.0, h / 2.0)
        }
        ShapeKind::Polygon => match (&p.points, p.sides) {
            (Some(points), None) => {
                if p.d_mm.is_some() {
                    fail!("A polygon uses either points or sides + d_mm, not both.");
                }
                let closed = p.closed.unwrap_or(true);
                if points.len() < if closed { 3 } else { 2 } || points.len() > 100_000 {
                    fail!(
                        "points needs {} to 100000 vertices (got {}).",
                        if closed { 3 } else { 2 },
                        points.len()
                    );
                }
                if points
                    .iter()
                    .any(|q| !q[0].is_finite() || !q[1].is_finite())
                {
                    fail!("points must contain finite numbers.");
                }
                let moved: Vec<[f64; 2]> = points
                    .iter()
                    .map(|q| [q[0] + at[0], q[1] + at[1]])
                    .collect();
                geom::polygon(&moved, closed)
            }
            (None, Some(sides)) => {
                if !(3..=256).contains(&sides) {
                    fail!("sides must be between 3 and 256 (got {sides}).");
                }
                let d = positive(
                    "d_mm",
                    p.d_mm,
                    "for a regular polygon (circumscribed diameter)",
                )?;
                let (cx, cy) = center(at, anchor(Anchor::Center), d, d);
                geom::regular_polygon(cx, cy, d / 2.0, sides)
            }
            (Some(_), Some(_)) => fail!("A polygon uses either points or sides + d_mm, not both."),
            (None, None) => fail!(
                "A polygon needs points ([[x, y], ...]) or sides + d_mm for a regular polygon."
            ),
        },
        ShapeKind::Path => {
            let Some(d) = &p.d else {
                fail!("d (SVG path data) is required for a path.");
            };
            if d.len() > 200_000 {
                fail!(
                    "The path data is too long ({} characters, limit 200000).",
                    d.len()
                );
            }
            let path = geom::from_svg_path_data(d).map_err(|e| {
                crate::error::ToolError::new(format!("{e}. Example: \"M 0 0 L 10 0 L 10 10 Z\"."))
            })?;
            geom::translate_path(&path, at[0], at[1])
        }
    };

    let layer = layer_or_default(&mut b.doc, p.layer.as_ref())?;
    let id = b.claim_id(p.id.as_deref(), shape_name(shape))?;
    b.push(new_object(
        id.clone(),
        layer,
        ObjectKind::Vector(VectorObject::new(vec![path])),
    ));
    Ok(Effects {
        created: vec![id],
        ..Effects::default()
    })
}

fn shape_name(s: ShapeKind) -> &'static str {
    match s {
        ShapeKind::Rect => "rect",
        ShapeKind::RoundedRect => "rounded_rect",
        ShapeKind::Circle => "circle",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::Polygon => "polygon",
        ShapeKind::Path => "path",
    }
}

/// Esquina inferior izquierda de una caja `w x h` cuyo ancla está en `at`.
fn corner(at: [f64; 2], anchor: Anchor, w: f64, h: f64) -> (f64, f64) {
    match anchor {
        Anchor::BottomLeft => (at[0], at[1]),
        Anchor::Center => (at[0] - w / 2.0, at[1] - h / 2.0),
    }
}

/// Centro de una caja `w x h` cuyo ancla está en `at`.
fn center(at: [f64; 2], anchor: Anchor, w: f64, h: f64) -> (f64, f64) {
    match anchor {
        Anchor::Center => (at[0], at[1]),
        Anchor::BottomLeft => (at[0] + w / 2.0, at[1] + h / 2.0),
    }
}
