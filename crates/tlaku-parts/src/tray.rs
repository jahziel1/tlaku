//! Bandejas y cajones.
//!
//! # Diseño
//!
//! El cuerpo es la caja abierta de [`crate::boxes`] (cinco paneles con dientes, la misma regla de
//! aristas y de holgura), de modo que el encaje de los dientes es el ya probado en 3D allí. Este
//! módulo añade encima:
//!
//! - **Asas.** En la bandeja, dos recortes redondeados en los laterales izquierdo y derecho: una
//!   muesca abierta en el borde superior (`notch`) o un ojal en forma de píldora (`hole`). Se
//!   centran en el lateral, que en un tramo central del borde superior es recto, así que no tocan
//!   los dientes de las esquinas.
//! - **Cajón.** El cuerpo más un frente liso más grande (`front_overlap_mm` de más por cada lado y
//!   por arriba y abajo), que se pega por fuera del frente del cuerpo y tapa el hueco. El asa va
//!   en el frente y, para que se pueda meter el dedo, el mismo recorte atraviesa la pared frontal
//!   del cuerpo que queda detrás.
//! - **Caja exterior (`drawer_case`).** Una caja abierta por el frente, con el interior del
//!   cajón más `drawer_clearance_mm` por cada lado y de fondo. Se arma con la misma caja abierta
//!   de dientes, con los ejes cambiados (su «tapa abierta» es el hueco del cajón), así que sus
//!   uniones son las mismas que las de cualquier caja.
//!
//! - **Divisores.** `dividers_x`/`dividers_y` láminas dentro del cuerpo, las mismas de la caja
//!   ([`crate::boxes`]): pestañas en ranuras de las paredes y de la base, o sueltas, con cruces de
//!   media madera. Las ranuras de las paredes no pueden caer en el hueco de un asa: si chocan, se
//!   avisa con un error en el asa.
//! - **Guías (`guides = rails`, solo con caja exterior).** Cada lado del cajón lleva una
//!   *corredera* (tira de grosor `T`, `guide_height_mm` de alto, pegada a la cara exterior del
//!   lateral, centrada en altura) que corre en un *canal* de la caja exterior formado por dos
//!   *rieles* (tiras iguales pegadas a la cara interior del lateral de la caja, con
//!   `guide_height_mm + guide_clearance_mm` de canal entre ellas, centrado en la misma altura).
//!   Corredera y riel sobresalen `T` desde sus paredes y entran el uno en el otro en altura, así
//!   que el interior de la caja exterior se ensancha `2T` por las guías y el juego lateral
//!   `drawer_clearance_mm` queda entre cada riel y la pared del cajón y entre cada corredera y la
//!   pared de la caja.
//!
//! Las medidas son del cuerpo (el cajón sin su frente). La geometría es nominal: el kerf lo
//! compensa la capa.

use crate::boxes::{BoxParams, Dims, DividerJoint, build_all, build_panels, divider_parts};
use crate::error::PartsError;
use crate::part::{Generated, Part};
use crate::rectilinear::{Rect, rect_minus_rects, signed_area};
use crate::registry::ParamSpec;
use serde::{Deserialize, Serialize};
use tlaku_core::{Point, Polyline};
use tlaku_i18n::tr;

/// Qué se genera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayKind {
    /// Bandeja abierta.
    Tray,
    /// Cajón: cuerpo y frente grande.
    Drawer,
    /// Cajón y la caja exterior que lo contiene.
    DrawerCase,
}

/// Forma del asa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handle {
    None,
    /// Muesca redondeada abierta en el borde superior.
    Notch,
    /// Ojal en forma de píldora.
    Hole,
}

/// Guías del cajón dentro de la caja exterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Guides {
    None,
    /// Correderas pegadas al cajón que corren en canales de rieles pegados a la caja exterior.
    Rails,
}

/// Parámetros de la bandeja o el cajón.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrayParams {
    pub kind: TrayKind,
    pub dims: Dims,
    pub width_mm: f64,
    pub depth_mm: f64,
    pub height_mm: f64,
    pub thickness_mm: f64,
    /// Ancho de diente pedido (se ajusta a un número impar de celdas iguales).
    pub finger_mm: f64,
    /// Ranura menos diente.
    pub fit_mm: f64,
    pub handle: Handle,
    /// Ancho del asa.
    pub handle_width_mm: f64,
    /// Hondo de la muesca o alto del ojal.
    pub handle_depth_mm: f64,
    /// Cuánto sobresale el frente del cajón del cuerpo por cada lado.
    pub front_overlap_mm: f64,
    /// Juego entre el cajón y la caja exterior, por cada lado y de fondo.
    pub drawer_clearance_mm: f64,
    /// Divisores perpendiculares a X dentro del cuerpo.
    pub dividers_x: i32,
    /// Divisores perpendiculares a Y.
    pub dividers_y: i32,
    /// Anchos de los primeros compartimentos en X (vacío = iguales).
    pub divider_widths_x: String,
    pub divider_widths_y: String,
    pub divider_joint: DividerJoint,
    /// Juego de los divisores sueltos.
    pub divider_clearance_mm: f64,
    /// Guías del cajón (solo con caja exterior).
    pub guides: Guides,
    /// Alto de las correderas y de cada riel.
    pub guide_height_mm: f64,
    /// Juego del canal sobre la corredera (alto del canal = alto de la corredera + esto).
    pub guide_clearance_mm: f64,
}

impl Default for TrayParams {
    fn default() -> Self {
        Self {
            kind: TrayKind::Tray,
            dims: Dims::Outer,
            width_mm: 120.0,
            depth_mm: 90.0,
            height_mm: 30.0,
            thickness_mm: 3.0,
            finger_mm: 10.0,
            fit_mm: 0.0,
            handle: Handle::None,
            handle_width_mm: 30.0,
            handle_depth_mm: 12.0,
            front_overlap_mm: 6.0,
            drawer_clearance_mm: 0.5,
            dividers_x: 0,
            dividers_y: 0,
            divider_widths_x: String::new(),
            divider_widths_y: String::new(),
            divider_joint: DividerJoint::Tabs,
            divider_clearance_mm: 0.1,
            guides: Guides::None,
            guide_height_mm: 6.0,
            guide_clearance_mm: 0.4,
        }
    }
}

/// Material mínimo (mm) que debe quedar entre un recorte y los dientes o el borde.
const MIN_WEB_MM: f64 = 3.0;

fn range(field: &str, v: f64, lo: f64, hi: f64) -> Option<PartsError> {
    (!(lo..=hi).contains(&v) || v.is_nan())
        .then(|| PartsError::field(field, tr!("parts.tray.range", min = lo, max = hi)))
}

impl TrayParams {
    /// La caja abierta de dientes que es el cuerpo.
    fn body(&self) -> BoxParams {
        BoxParams {
            kind: crate::boxes::BoxKind::Open,
            dims: self.dims,
            width_mm: self.width_mm,
            depth_mm: self.depth_mm,
            height_mm: self.height_mm,
            thickness_mm: self.thickness_mm,
            finger_mm: self.finger_mm,
            fit_mm: self.fit_mm,
            dividers_x: self.dividers_x,
            dividers_y: self.dividers_y,
            divider_widths_x: self.divider_widths_x.clone(),
            divider_widths_y: self.divider_widths_y.clone(),
            divider_joint: self.divider_joint,
            divider_clearance_mm: self.divider_clearance_mm,
            ..BoxParams::default()
        }
    }

    /// Lo que se ensancha el interior de la caja exterior por las guías (un grosor por lado).
    fn guide_extra(&self) -> f64 {
        if self.guides == Guides::Rails && self.kind == TrayKind::DrawerCase {
            self.thickness_mm
        } else {
            0.0
        }
    }

    fn validate(&self) -> Result<(), PartsError> {
        let checks = [
            range("handle_width_mm", self.handle_width_mm, 5.0, 300.0),
            range("handle_depth_mm", self.handle_depth_mm, 3.0, 100.0),
            range("front_overlap_mm", self.front_overlap_mm, 0.0, 30.0),
            range("drawer_clearance_mm", self.drawer_clearance_mm, 0.0, 5.0),
            range("guide_height_mm", self.guide_height_mm, 2.0, 30.0),
            range("guide_clearance_mm", self.guide_clearance_mm, 0.0, 2.0),
        ];
        if let Some(e) = checks.into_iter().flatten().next() {
            return Err(e);
        }
        Ok(())
    }
}

/// Píldora de `w x h` centrada en `(cx, cy)`, en sentido horario (un agujero).
fn pill(cx: f64, cy: f64, w: f64, h: f64) -> Polyline {
    let r = w.min(h) / 2.0;
    let (ax, ay) = ((w / 2.0 - r).max(0.0), (h / 2.0 - r).max(0.0));
    let steps = 16;
    let mut pts = Vec::new();
    // Cuatro esquinas redondas, en sentido antihorario, empezando por arriba a la derecha.
    for (qx, qy, start) in [
        (ax, ay, 0.0_f64),
        (-ax, ay, 90.0),
        (-ax, -ay, 180.0),
        (ax, -ay, 270.0),
    ] {
        for k in 0..=steps {
            let a = (start + 90.0 * f64::from(k) / f64::from(steps)).to_radians();
            pts.push(Point::new(cx + qx + r * a.cos(), cy + qy + r * a.sin()));
        }
    }
    pts.reverse();
    // Si un lado recto mide cero, el último punto repite al primero.
    pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
    if let (Some(f), Some(l)) = (pts.first().copied(), pts.last().copied())
        && (f.x - l.x).abs() < 1e-9
        && (f.y - l.y).abs() < 1e-9
    {
        pts.pop();
    }
    Polyline {
        points: pts,
        closed: true,
    }
}

/// Recorte en U con el fondo redondeado, de arriba hacia abajo y de derecha a izquierda (el
/// sentido del borde superior de un contorno antihorario). `top` es la altura del borde.
fn notch_points(cx: f64, top: f64, hw: f64, hd: f64) -> Vec<Point> {
    let r = (hw / 2.0).min(hd);
    let steps = 12;
    let mut pts = vec![Point::new(cx + hw / 2.0, top)];
    // Esquina inferior derecha (de 0 a -90 grados) y luego la izquierda (de -90 a -180).
    for (ccx, from) in [(cx + hw / 2.0 - r, 0.0_f64), (cx - hw / 2.0 + r, -90.0)] {
        for k in 0..=steps {
            let a = (from - 90.0 * f64::from(k) / f64::from(steps)).to_radians();
            pts.push(Point::new(ccx + r * a.cos(), top - hd + r + r * a.sin()));
        }
    }
    pts.push(Point::new(cx - hw / 2.0, top));
    pts
}

/// Abre una muesca en el borde superior recto (`y == top`) del contorno exterior. `false` si el
/// borde no tiene un tramo recto que la contenga.
fn cut_notch(cuts: &mut [Polyline], top: f64, cx: f64, hw: f64, hd: f64) -> bool {
    let (x_hi, x_lo) = (cx + hw / 2.0, cx - hw / 2.0);
    let Some(outer) = cuts
        .iter_mut()
        .filter(|p| p.closed)
        .max_by(|a, b| signed_area(a).total_cmp(&signed_area(b)))
    else {
        return false;
    };
    let n = outer.points.len();
    let found = (0..n).find(|&i| {
        let (a, b) = (outer.points[i], outer.points[(i + 1) % n]);
        (a.y - top).abs() < 1e-9
            && (b.y - top).abs() < 1e-9
            && a.x >= x_hi - 1e-9
            && b.x <= x_lo + 1e-9
    });
    let Some(i) = found else { return false };
    let notch = notch_points(cx, top, hw, hd);
    let tail = outer.points.split_off(i + 1);
    outer.points.extend(notch);
    outer.points.extend(tail);
    outer
        .points
        .dedup_by(|a, b| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
    if outer.points.len() > 1 {
        let (f, l) = (outer.points[0], outer.points[outer.points.len() - 1]);
        if (f.x - l.x).abs() < 1e-9 && (f.y - l.y).abs() < 1e-9 {
            outer.points.pop();
        }
    }
    true
}

/// Forma de un asa: centro, altura del borde superior de la forma completa y tamaño.
struct Cutout {
    cx: f64,
    top: f64,
    hw: f64,
    hd: f64,
    hole: bool,
}

/// Recorta la forma en la pieza (`edge` es la altura de su borde superior). Para una muesca más
/// alta que el borde solo se corta la parte que cae dentro de la pieza.
fn apply_cutout(cuts: &mut Vec<Polyline>, edge: f64, c: &Cutout) -> bool {
    if c.hole {
        let cy = c.top - c.hd / 2.0;
        if cy + c.hd / 2.0 > edge {
            return false;
        }
        cuts.push(pill(c.cx, cy, c.hw, c.hd));
        true
    } else {
        let depth = c.top - c.hd;
        let inside = edge - depth;
        if inside <= 0.0 {
            return true; // la muesca no llega a la pieza
        }
        cut_notch(cuts, edge, c.cx, c.hw, inside)
    }
}

/// ¿El hueco del asa (de su fondo al borde `edge`) pisa una ranura de divisor de la pared?
fn blocked(slots: &[Rect], c: &Cutout, edge: f64) -> bool {
    let area = Rect::new(c.cx - c.hw / 2.0, c.top - c.hd, c.cx + c.hw / 2.0, edge);
    slots.iter().any(|s| s.overlaps(&area))
}

fn handle_vs_divider() -> PartsError {
    PartsError::field("handle_width_mm", tr!("parts.tray.handle_vs_divider"))
}

/// Genera las piezas de la bandeja o del cajón.
pub fn tray_parts(p: &TrayParams) -> Result<Generated, PartsError> {
    p.validate()?;
    let t = p.thickness_mm;
    let body = p.body();
    let built = build_all(&body)?;
    let (sizes, mut panels, mut warnings) = (built.sizes, built.panels, built.warnings);
    let dividers = built.dividers;
    let drawer = p.kind != TrayKind::Tray;
    let ov = p.front_overlap_mm;
    let handle_on = p.handle != Handle::None;
    let hole = p.handle == Handle::Hole;
    let (hw, hd) = (p.handle_width_mm, p.handle_depth_mm);
    // Las paredes y el frente donde cabe el asa: dientes de las esquinas, fondo y bordes.
    let mut skipped = false;
    let mut extra: Vec<Part> = Vec::new();
    let mut plate_cuts = if drawer {
        rect_minus_rects(sizes.w + 2.0 * ov, sizes.h + 2.0 * ov, &[])
    } else {
        Vec::new()
    };
    if handle_on {
        if drawer {
            let (pw, ph) = (sizes.w + 2.0 * ov, sizes.h + 2.0 * ov);
            if hw > pw - 2.0 * MIN_WEB_MM * 2.0 {
                return Err(PartsError::field(
                    "handle_width_mm",
                    tr!("parts.tray.handle_wide", max = format!("{:.1}", pw - 12.0)),
                ));
            }
            if hd > ph - 2.0 * MIN_WEB_MM * 2.0 {
                return Err(PartsError::field(
                    "handle_depth_mm",
                    tr!("parts.tray.handle_deep", max = format!("{:.1}", ph - 12.0)),
                ));
            }
            // Ojal: a una distancia del borde superior del frente; muesca: desde el borde.
            let top = if hole {
                ph - ov - (2.0 * t).max(5.0)
            } else {
                ph
            };
            let front_cut = Cutout {
                cx: pw / 2.0,
                top,
                hw,
                hd,
                hole,
            };
            apply_cutout(&mut plate_cuts, ph, &front_cut);
            // Misma abertura en la pared frontal del cuerpo, que queda detrás (coordenadas del
            // cuerpo = las del frente menos el sobrante).
            let back_cut = Cutout {
                cx: sizes.w / 2.0,
                top: top - ov,
                ..front_cut
            };
            let min_below = t + MIN_WEB_MM;
            let low = if hole {
                back_cut.top - hd
            } else {
                sizes.h - (hd - ov).max(0.0)
            };
            if low < min_below {
                return Err(PartsError::field(
                    "handle_depth_mm",
                    tr!(
                        "parts.tray.handle_deep",
                        max = format!("{:.1}", sizes.h - min_below + ov)
                    ),
                ));
            }
            if hw > sizes.w - 2.0 * (t + MIN_WEB_MM) {
                return Err(PartsError::field(
                    "handle_width_mm",
                    tr!(
                        "parts.tray.handle_wide",
                        max = format!("{:.1}", sizes.w - 2.0 * (t + MIN_WEB_MM))
                    ),
                ));
            }
            if let Some(front) = panels.iter_mut().find(|pn| pn.key() == "front") {
                if blocked(&front.slots, &back_cut, sizes.h) {
                    return Err(handle_vs_divider());
                }
                skipped |= !apply_cutout(&mut front.cuts, sizes.h, &back_cut);
            }
        } else {
            // Bandeja: laterales izquierdo y derecho, cuyo borde superior es recto entre los
            // dientes de las esquinas.
            let side_len = sizes.d;
            let max_w = side_len - 2.0 * (t + MIN_WEB_MM);
            if hw > max_w {
                return Err(PartsError::field(
                    "handle_width_mm",
                    tr!("parts.tray.handle_wide", max = format!("{max_w:.1}")),
                ));
            }
            let top = if hole {
                sizes.h - (2.0 * t).max(5.0)
            } else {
                sizes.h
            };
            let max_d = if hole {
                top - t - MIN_WEB_MM
            } else {
                sizes.h - t - MIN_WEB_MM
            };
            if hd > max_d {
                return Err(PartsError::field(
                    "handle_depth_mm",
                    tr!("parts.tray.handle_deep", max = format!("{max_d:.1}")),
                ));
            }
            let cut = Cutout {
                cx: side_len / 2.0,
                top,
                hw,
                hd,
                hole,
            };
            for pn in panels
                .iter_mut()
                .filter(|pn| pn.key() == "left" || pn.key() == "right")
            {
                if blocked(&pn.slots, &cut, sizes.h) {
                    return Err(handle_vs_divider());
                }
                skipped |= !apply_cutout(&mut pn.cuts, sizes.h, &cut);
            }
        }
        if skipped {
            warnings.push(tr!("parts.tray.handle_skipped"));
        }
    }

    if drawer {
        extra.push(Part::new(
            "drawer_front",
            tr!("parts.tray.name.front"),
            plate_cuts,
            Vec::new(),
        ));
    }
    let mut parts: Vec<Part> = panels
        .into_iter()
        .map(|panel| {
            let name = panel.name();
            Part::new(panel.key(), name, panel.cuts, panel.engraves)
        })
        .collect();
    parts.extend(extra);
    parts.extend(divider_parts(dividers));

    if p.fit_mm != 0.0 {
        warnings.push(tr!("parts.box.fit_vs_kerf"));
    }
    if drawer {
        warnings.push(tr!(
            "parts.tray.front_glue",
            w = format!("{:.1}", sizes.w + 2.0 * ov),
            h = format!("{:.1}", sizes.h + 2.0 * ov)
        ));
    }
    if p.kind == TrayKind::DrawerCase {
        let c = p.drawer_clearance_mm;
        let guide = p.guide_extra();
        if ov - c - guide < 2.0 {
            warnings.push(tr!(
                "parts.tray.front_short",
                overlap = format!("{ov:.1}"),
                clearance = format!("{:.1}", c + guide)
            ));
        }
        let case = BoxParams {
            kind: crate::boxes::BoxKind::Open,
            dims: Dims::Inner,
            width_mm: sizes.w + 2.0 * (c + guide),
            depth_mm: sizes.h + 2.0 * c,
            height_mm: sizes.d + c,
            thickness_mm: t,
            finger_mm: p.finger_mm,
            fit_mm: p.fit_mm,
            ..BoxParams::default()
        };
        let (_, case_panels, _) =
            build_panels(&case).map_err(|e| PartsError::general(e.message))?;
        for panel in case_panels {
            // Ejes de la caja abierta -> caja exterior: su «frente» y «atrás» son la base y la
            // tapa de la caja, los laterales siguen siendo laterales y su fondo es el trasero.
            let (key, name) = match panel.key() {
                "front" => ("case_bottom", tr!("parts.tray.case.bottom")),
                "back" => ("case_top", tr!("parts.tray.case.top")),
                "left" => ("case_left", tr!("parts.tray.case.left")),
                "right" => ("case_right", tr!("parts.tray.case.right")),
                _ => ("case_back", tr!("parts.tray.case.back")),
            };
            parts.push(Part::new(key, name, panel.cuts, Vec::new()));
        }
        if p.guides == Guides::Rails {
            let (guide_parts, note) = guide_parts(p, &sizes)?;
            parts.extend(guide_parts);
            warnings.push(note);
        }
        warnings.push(tr!(
            "parts.tray.case_note",
            w = format!("{:.1}", sizes.w + 2.0 * (c + guide)),
            h = format!("{:.1}", sizes.h + 2.0 * c),
            d = format!("{:.1}", sizes.d + c),
            c = format!("{c:.1}")
        ));
    }
    Ok(Generated { parts, warnings })
}

/// Dónde van las correderas y los rieles (mm). Las alturas de los rieles se miden desde la cara
/// interior de la base de la caja exterior; la de la corredera, desde la base del cajón.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GuideLayout {
    /// Borde inferior de la corredera sobre la base del cajón.
    runner_z: f64,
    /// Bordes inferiores del riel de abajo y del de arriba, sobre la base de la caja exterior.
    lower: f64,
    upper: f64,
    /// Canal entre los dos rieles.
    gap: f64,
    runner_len: f64,
    rail_len: f64,
}

fn guide_layout(p: &TrayParams, sizes: &crate::boxes::Sizes) -> Result<GuideLayout, PartsError> {
    let (t, c) = (p.thickness_mm, p.drawer_clearance_mm);
    let (gh, gap) = (p.guide_height_mm, p.guide_height_mm + p.guide_clearance_mm);
    // Alto del interior de la caja exterior y centro del canal, que cae a media altura del cajón.
    let inner_h = sizes.h + 2.0 * c;
    let center = c + sizes.h / 2.0;
    let (lower, upper) = (center - gap / 2.0 - gh, center + gap / 2.0);
    let margin = MIN_WEB_MM - 1.0;
    if lower < margin || upper + gh > inner_h - margin {
        let max = (inner_h - 2.0 * margin - p.guide_clearance_mm) / 3.0;
        return Err(PartsError::field(
            "guide_height_mm",
            tr!(
                "parts.tray.guide_tall",
                max = format!("{:.1}", max.max(0.0))
            ),
        ));
    }
    let runner_len = sizes.d - 2.0 * t;
    if runner_len < 10.0 {
        return Err(PartsError::field(
            "guide_height_mm",
            tr!("parts.tray.guide_short"),
        ));
    }
    Ok(GuideLayout {
        runner_z: (sizes.h - gh) / 2.0,
        lower,
        upper,
        gap,
        runner_len,
        rail_len: sizes.d + c,
    })
}

/// Correderas del cajón y rieles de la caja exterior, y el aviso con dónde pegarlos.
fn guide_parts(
    p: &TrayParams,
    sizes: &crate::boxes::Sizes,
) -> Result<(Vec<Part>, String), PartsError> {
    let l = guide_layout(p, sizes)?;
    let gh = p.guide_height_mm;
    let strip = |len: f64| rect_minus_rects(len, gh, &[]);
    let mut parts = Vec::new();
    for n in 1..=2 {
        parts.push(Part::new(
            &format!("guide_runner{n}"),
            tr!("parts.tray.guide.runner", n = n),
            strip(l.runner_len),
            Vec::new(),
        ));
    }
    for n in 1..=4 {
        parts.push(Part::new(
            &format!("guide_rail{n}"),
            tr!("parts.tray.guide.rail", n = n),
            strip(l.rail_len),
            Vec::new(),
        ));
    }
    let note = tr!(
        "parts.tray.guide_note",
        runner_z = format!("{:.1}", l.runner_z),
        gap = format!("{:.1}", l.gap),
        low = format!("{:.1}", l.lower),
        high = format!("{:.1}", l.upper),
        rail_len = format!("{:.1}", l.rail_len),
        runner_len = format!("{:.1}", l.runner_len)
    );
    Ok((parts, note))
}

/// Campos del formulario.
pub fn schema() -> Vec<ParamSpec> {
    let d = TrayParams::default();
    vec![
        ParamSpec::choice("kind", "tray", &["tray", "drawer", "drawer_case"], "tray"),
        ParamSpec::choice("dims", "size", &["outer", "inner"], "outer"),
        ParamSpec::length("width_mm", "size", 1.0, 5000.0, 1.0, d.width_mm),
        ParamSpec::length("depth_mm", "size", 1.0, 5000.0, 1.0, d.depth_mm),
        ParamSpec::length("height_mm", "size", 1.0, 5000.0, 1.0, d.height_mm),
        ParamSpec::length("thickness_mm", "size", 0.5, 20.0, 0.1, d.thickness_mm),
        ParamSpec::length("finger_mm", "joints", 1.5, 200.0, 0.5, d.finger_mm),
        ParamSpec::length("fit_mm", "joints", -0.5, 1.0, 0.01, d.fit_mm),
        ParamSpec::choice("handle", "handle", &["none", "notch", "hole"], "none"),
        ParamSpec::length(
            "handle_width_mm",
            "handle",
            5.0,
            300.0,
            1.0,
            d.handle_width_mm,
        )
        .when("handle", &["notch", "hole"]),
        ParamSpec::length(
            "handle_depth_mm",
            "handle",
            3.0,
            100.0,
            1.0,
            d.handle_depth_mm,
        )
        .when("handle", &["notch", "hole"]),
        ParamSpec::length(
            "front_overlap_mm",
            "drawer",
            0.0,
            30.0,
            0.5,
            d.front_overlap_mm,
        )
        .when("kind", &["drawer", "drawer_case"]),
        ParamSpec::length(
            "drawer_clearance_mm",
            "drawer",
            0.0,
            5.0,
            0.1,
            d.drawer_clearance_mm,
        )
        .when("kind", &["drawer_case"]),
        ParamSpec::choice("guides", "drawer", &["none", "rails"], "none")
            .when("kind", &["drawer_case"]),
        ParamSpec::length(
            "guide_height_mm",
            "drawer",
            2.0,
            30.0,
            0.5,
            d.guide_height_mm,
        )
        .when("guides", &["rails"]),
        ParamSpec::length(
            "guide_clearance_mm",
            "drawer",
            0.0,
            2.0,
            0.05,
            d.guide_clearance_mm,
        )
        .when("guides", &["rails"]),
        ParamSpec::int("dividers_x", "dividers", 0, 10, d.dividers_x),
        ParamSpec::int("dividers_y", "dividers", 0, 10, d.dividers_y),
        ParamSpec::text("divider_widths_x", "dividers", &d.divider_widths_x),
        ParamSpec::text("divider_widths_y", "dividers", &d.divider_widths_y),
        ParamSpec::choice("divider_joint", "dividers", &["tabs", "loose"], "tabs"),
        ParamSpec::length(
            "divider_clearance_mm",
            "dividers",
            -0.5,
            1.0,
            0.05,
            d.divider_clearance_mm,
        )
        .when("divider_joint", &["loose"]),
    ]
}

#[cfg(test)]
mod tests;
