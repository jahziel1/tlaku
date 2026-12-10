//! Formas básicas como curvas Bézier (mm, Y hacia arriba) y ayudas de geometría.

use tlaku_core::Point;
use tlaku_core::bezpath::{BezPath, PathSeg};

/// Constante de la aproximación de un cuarto de círculo con una cúbica.
const KAPPA: f64 = 0.552_284_749_830_793_4;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

pub fn rect(x0: f64, y0: f64, w: f64, h: f64) -> BezPath {
    let (x1, y1) = (x0 + w, y0 + h);
    BezPath(vec![
        PathSeg::MoveTo { to: p(x0, y0) },
        PathSeg::LineTo { to: p(x1, y0) },
        PathSeg::LineTo { to: p(x1, y1) },
        PathSeg::LineTo { to: p(x0, y1) },
        PathSeg::Close,
    ])
}

/// Rectángulo de esquinas redondeadas de radio `r` (`0 < r <= min(w, h) / 2`).
pub fn rounded_rect(x0: f64, y0: f64, w: f64, h: f64, r: f64) -> BezPath {
    let (x1, y1) = (x0 + w, y0 + h);
    let k = r * KAPPA;
    let mut s = vec![PathSeg::MoveTo { to: p(x0 + r, y0) }];
    s.push(PathSeg::LineTo { to: p(x1 - r, y0) });
    s.push(PathSeg::CubicTo {
        ctrl1: p(x1 - r + k, y0),
        ctrl2: p(x1, y0 + r - k),
        to: p(x1, y0 + r),
    });
    s.push(PathSeg::LineTo { to: p(x1, y1 - r) });
    s.push(PathSeg::CubicTo {
        ctrl1: p(x1, y1 - r + k),
        ctrl2: p(x1 - r + k, y1),
        to: p(x1 - r, y1),
    });
    s.push(PathSeg::LineTo { to: p(x0 + r, y1) });
    s.push(PathSeg::CubicTo {
        ctrl1: p(x0 + r - k, y1),
        ctrl2: p(x0, y1 - r + k),
        to: p(x0, y1 - r),
    });
    s.push(PathSeg::LineTo { to: p(x0, y0 + r) });
    s.push(PathSeg::CubicTo {
        ctrl1: p(x0, y0 + r - k),
        ctrl2: p(x0 + r - k, y0),
        to: p(x0 + r, y0),
    });
    s.push(PathSeg::Close);
    BezPath(s)
}

/// Elipse (o círculo con `rx == ry`) con cuatro cúbicas, empezando a la derecha, antihoraria.
pub fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> BezPath {
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    BezPath(vec![
        PathSeg::MoveTo { to: p(cx + rx, cy) },
        PathSeg::CubicTo {
            ctrl1: p(cx + rx, cy + ky),
            ctrl2: p(cx + kx, cy + ry),
            to: p(cx, cy + ry),
        },
        PathSeg::CubicTo {
            ctrl1: p(cx - kx, cy + ry),
            ctrl2: p(cx - rx, cy + ky),
            to: p(cx - rx, cy),
        },
        PathSeg::CubicTo {
            ctrl1: p(cx - rx, cy - ky),
            ctrl2: p(cx - kx, cy - ry),
            to: p(cx, cy - ry),
        },
        PathSeg::CubicTo {
            ctrl1: p(cx + kx, cy - ry),
            ctrl2: p(cx + rx, cy - ky),
            to: p(cx + rx, cy),
        },
        PathSeg::Close,
    ])
}

/// Polígono (o polilínea abierta) por sus vértices.
pub fn polygon(points: &[[f64; 2]], closed: bool) -> BezPath {
    let mut s = Vec::with_capacity(points.len() + 1);
    for (i, q) in points.iter().enumerate() {
        let to = p(q[0], q[1]);
        s.push(if i == 0 {
            PathSeg::MoveTo { to }
        } else {
            PathSeg::LineTo { to }
        });
    }
    if closed {
        s.push(PathSeg::Close);
    }
    BezPath(s)
}

/// Polígono regular de `sides` lados inscrito en una circunferencia de radio `r`, con el primer
/// vértice arriba.
pub fn regular_polygon(cx: f64, cy: f64, r: f64, sides: u32) -> BezPath {
    let pts: Vec<[f64; 2]> = (0..sides)
        .map(|k| {
            let a = std::f64::consts::FRAC_PI_2
                + f64::from(k) * std::f64::consts::TAU / f64::from(sides);
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect();
    polygon(&pts, true)
}

/// Datos de trayectoria SVG (`d`) a curvas. Las coordenadas se toman como mm con Y hacia arriba.
pub fn from_svg_path_data(d: &str) -> Result<BezPath, String> {
    use svgtypes::{SimplePathSegment as S, SimplifyingPathParser};
    let mut segs = Vec::new();
    for item in SimplifyingPathParser::from(d) {
        let seg = item.map_err(|e| format!("invalid path data: {e}"))?;
        segs.push(match seg {
            S::MoveTo { x, y } => PathSeg::MoveTo { to: p(x, y) },
            S::LineTo { x, y } => PathSeg::LineTo { to: p(x, y) },
            S::Quadratic { x1, y1, x, y } => PathSeg::QuadTo {
                ctrl: p(x1, y1),
                to: p(x, y),
            },
            S::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => PathSeg::CubicTo {
                ctrl1: p(x1, y1),
                ctrl2: p(x2, y2),
                to: p(x, y),
            },
            S::ClosePath => PathSeg::Close,
        });
    }
    if segs.len() < 2 {
        return Err(
            "the path data has no drawing commands (need at least a move and one line or curve)"
                .into(),
        );
    }
    Ok(BezPath(segs))
}

pub fn translate_path(path: &BezPath, dx: f64, dy: f64) -> BezPath {
    path.map_points(|q| Point::new(q.x + dx, q.y + dy))
}
