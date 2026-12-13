//! Vista del diseño como PNG pequeño para que el agente "vea" lo que hizo.
//!
//! Dibuja con `tiny-skia` (el mismo motor del exportador PNG de `tlaku-export`), pero con lo que
//! el exportador no ofrece: una región cualquiera del documento, un tamaño máximo en píxeles, una
//! cuadrícula y el contorno de la cama. Cada capa sale con su color; las de relleno, además, con
//! un tinte translúcido. Las imágenes raster se dibujan debajo del vector, con su recuadro; si la capa
//! es de imagen, con el brillo, contraste, gamma e inversión de la capa (sin tramado).

use crate::describe::r3;
use std::collections::HashSet;
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, SpreadMode, Stroke,
    Transform,
};
use tlaku_core::{Polyline, Rgb};
use tlaku_doc::{DesignObject, Document, LayerMode, ObjectKind};

/// Lee una imagen raster por su ruta.
pub type ImageLoader<'a> = dyn Fn(&str) -> Result<image::DynamicImage, String> + 'a;

pub struct RenderRequest<'a> {
    pub doc: &'a Document,
    /// Solo estos objetos (índices en `doc.objects`); `None` = todos.
    pub only: Option<&'a HashSet<usize>>,
    /// Zona a mostrar `[x0, y0, x1, y1]` en mm.
    pub view: [f64; 4],
    /// Lado mayor del PNG en píxeles.
    pub max_px: u32,
    pub grid: bool,
    /// Cama `[ancho, alto]` para dibujar su contorno.
    pub bed_mm: Option<[f64; 2]>,
    /// Cómo leer una imagen raster por su ruta (solo carpetas permitidas); `None` o un fallo =
    /// solo el recuadro.
    pub load_image: Option<&'a ImageLoader<'a>>,
    /// Solo las capas con estos colores; `None` = todas.
    pub layers: Option<&'a [Rgb]>,
    /// Dibujar las capas de imagen con el tramado real de la capa (modo, intervalo, ajustes) en
    /// vez de en grises suaves.
    pub dither: bool,
    /// Pintar cada objeto con un color propio (paleta fija, relleno claro y contorno) en vez del
    /// color de su capa. Las imágenes no cambian.
    pub by_object: bool,
    /// Poner un número en un punto interior de cada objeto dibujado (1, 2, 3... en el orden del
    /// documento); `Rendered::labels` dice qué id lleva cada número.
    pub labels: bool,
}

/// Paleta fija de `color_by: object` (tonos bien separados; el objeto `i` usa `i % len`).
pub const OBJECT_PALETTE: [Rgb; 12] = [
    Rgb(230, 25, 75),
    Rgb(60, 120, 216),
    Rgb(60, 180, 75),
    Rgb(245, 130, 48),
    Rgb(145, 30, 180),
    Rgb(0, 160, 170),
    Rgb(200, 160, 0),
    Rgb(240, 50, 230),
    Rgb(128, 90, 40),
    Rgb(100, 140, 0),
    Rgb(0, 0, 128),
    Rgb(128, 128, 128),
];

/// Cuántos objetos se listan con su color en `Rendered::object_colors`.
pub const MAX_OBJECT_COLORS: usize = 60;
/// Cuántos objetos se numeran con `labels`.
pub const MAX_LABELS: usize = 300;

pub struct Rendered {
    pub png: Vec<u8>,
    pub width_px: u32,
    pub height_px: u32,
    pub px_per_mm: f64,
    /// Objetos dibujados (visibles y dentro de la zona).
    pub visible: usize,
    /// Separación de la cuadrícula en mm, si se dibujó.
    pub grid_mm: Option<f64>,
    /// Capas con objetos en la vista: `(nombre, color)`.
    pub layers: Vec<(String, String)>,
    /// Imágenes dibujadas.
    pub images_drawn: usize,
    /// Con `by_object`: `(id, #rrggbb)` de cada objeto dibujado (los primeros `MAX_OBJECT_COLORS`).
    pub object_colors: Vec<(String, String)>,
    /// Con `by_object`: objetos dibujados que no caben en `object_colors`.
    pub object_colors_more: usize,
    /// Con `labels`: el id de cada número dibujado (el número `n` es `labels[n - 1]`).
    pub labels: Vec<String>,
    /// Con `labels`: objetos dibujados sin número (pasan de `MAX_LABELS`).
    pub labels_more: usize,
    /// Avisos (p. ej. una imagen que no se pudo leer y salió solo como recuadro).
    pub warnings: Vec<String>,
}

const NICE_STEPS: [f64; 13] = [
    0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0,
];

fn nice_step(span: f64) -> f64 {
    let raw = span / 8.0;
    NICE_STEPS
        .iter()
        .copied()
        .find(|s| *s >= raw)
        .unwrap_or(NICE_STEPS[NICE_STEPS.len() - 1])
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

fn layer_color(c: Rgb, alpha: u8) -> Color {
    // El blanco o casi blanco no se vería sobre el fondo blanco.
    let luma = 0.299 * f64::from(c.0) + 0.587 * f64::from(c.1) + 0.114 * f64::from(c.2);
    let (r, g, b) = if luma > 235.0 {
        (170, 170, 170)
    } else {
        (c.0, c.1, c.2)
    };
    Color::from_rgba8(r, g, b, alpha)
}

fn add_polylines(pb: &mut PathBuilder, polys: &[Polyline], closed_only: bool) {
    for p in polys {
        if p.points.len() < 2 || (closed_only && !p.closed) {
            continue;
        }
        for (i, q) in p.points.iter().enumerate() {
            if i == 0 {
                pb.move_to(q.x as f32, q.y as f32);
            } else {
                pb.line_to(q.x as f32, q.y as f32);
            }
        }
        if p.closed {
            pb.close();
        }
    }
}

fn line(pixmap: &mut Pixmap, a: [f64; 2], b: [f64; 2], color: Color, width_mm: f64, t: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(a[0] as f32, a[1] as f32);
    pb.line_to(b[0] as f32, b[1] as f32);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: width_mm as f32,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint(color), &stroke, t, None);
    }
}

fn overlaps(b: &tlaku_core::Bounds, v: &[f64; 4]) -> bool {
    b.max.x >= v[0] && b.min.x <= v[2] && b.max.y >= v[1] && b.min.y <= v[3]
}

fn is_drawn(doc: &Document, o: &DesignObject) -> bool {
    !o.hidden && doc.layer(o.layer).is_none_or(|l| l.visible)
}

/// ¿Entra la capa del objeto en el filtro de capas de la vista?
fn in_layers(req: &RenderRequest, o: &DesignObject) -> bool {
    req.layers.is_none_or(|ls| ls.contains(&o.layer))
}

pub fn render(req: &RenderRequest) -> Result<Rendered, String> {
    let [x0, y0, x1, y1] = req.view;
    let (vw, vh) = (x1 - x0, y1 - y0);
    if !(vw.is_finite() && vh.is_finite() && vw > 0.0 && vh > 0.0) {
        return Err("The view has no area.".to_string());
    }
    let max_px = f64::from(req.max_px.clamp(32, 4096));
    let scale = max_px / vw.max(vh);
    let (w, h) = ((vw * scale).ceil().max(1.0), (vh * scale).ceil().max(1.0));
    let mut pixmap = Pixmap::new(w as u32, h as u32).ok_or("Cannot allocate the image.")?;
    pixmap.fill(Color::WHITE);
    // Documento (mm, Y arriba) a píxeles (Y abajo).
    let t = Transform::from_row(
        scale as f32,
        0.0,
        0.0,
        -scale as f32,
        (-x0 * scale) as f32,
        (y1 * scale) as f32,
    );
    let px_mm = 1.0 / scale;

    let mut grid_mm = None;
    if req.grid {
        let step = nice_step(vw.max(vh));
        grid_mm = Some(step);
        let light = Color::from_rgba8(225, 228, 232, 255);
        let axis = Color::from_rgba8(170, 176, 186, 255);
        let mut x = (x0 / step).ceil() * step;
        while x <= x1 + 1e-9 {
            let c = if x.abs() < 1e-9 { axis } else { light };
            line(&mut pixmap, [x, y0], [x, y1], c, px_mm, t);
            x += step;
        }
        let mut y = (y0 / step).ceil() * step;
        while y <= y1 + 1e-9 {
            let c = if y.abs() < 1e-9 { axis } else { light };
            line(&mut pixmap, [x0, y], [x1, y], c, px_mm, t);
            y += step;
        }
    }
    if let Some([bw, bh]) = req.bed_mm {
        let c = Color::from_rgba8(120, 130, 145, 255);
        for (a, b) in [
            ([0.0, 0.0], [bw, 0.0]),
            ([bw, 0.0], [bw, bh]),
            ([bw, bh], [0.0, bh]),
            ([0.0, bh], [0.0, 0.0]),
        ] {
            line(&mut pixmap, a, b, c, 1.5 * px_mm, t);
        }
    }

    let tolerance = (0.5 * px_mm).max(0.005);
    let stroke_mm = (0.2_f64).max(1.5 * px_mm);
    let mut visible = 0usize;
    let mut layers: Vec<(String, String)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut images_drawn = 0usize;
    let mut object_colors: Vec<(String, String)> = Vec::new();
    let mut object_colors_more = 0usize;
    // Etiquetas por dibujar al final, encima de todo: (id, punto en mm).
    let mut labels: Vec<(String, [f64; 2])> = Vec::new();
    let mut labels_more = 0usize;
    // Las imágenes van debajo de todo lo demás.
    if let Some(load) = req.load_image {
        for (i, o) in req.doc.objects.iter().enumerate() {
            let ObjectKind::Image(img) = &o.kind else {
                continue;
            };
            if req.only.is_some_and(|s| !s.contains(&i))
                || !is_drawn(req.doc, o)
                || !in_layers(req, o)
            {
                continue;
            }
            if !o.bounds().is_some_and(|b| overlaps(&b, &req.view)) {
                continue;
            }
            let resolved = req
                .doc
                .layer(o.layer)
                .filter(|l| l.mode == LayerMode::Image)
                .and_then(|l| tlaku_pipeline::resolve_image(l).ok());
            let adjust = resolved.as_ref().map(|r| r.adjust);
            let screen = resolved
                .as_ref()
                .filter(|_| req.dither)
                .map(|r| (r.mode, r.interval_mm));
            match draw_image(&mut pixmap, o, img, &load, adjust, screen, scale, [x0, y1]) {
                Ok(note) => {
                    images_drawn += 1;
                    if let Some(n) = note {
                        warnings.push(format!("Image '{}': {n}", o.id));
                    }
                }
                Err(e) => {
                    warnings.push(format!("Image '{}' is drawn only as its frame: {e}", o.id))
                }
            }
        }
    }
    for (i, o) in req.doc.objects.iter().enumerate() {
        if req.only.is_some_and(|s| !s.contains(&i)) || !is_drawn(req.doc, o) || !in_layers(req, o)
        {
            continue;
        }
        let Some(bounds) = o.bounds() else { continue };
        if !overlaps(&bounds, &req.view) {
            continue;
        }
        let polys = match &o.kind {
            ObjectKind::Image(_) => o
                .curves()
                .iter()
                .flat_map(|c| c.flatten(tolerance))
                .collect(),
            _ => o.polylines_with(tolerance),
        };
        let is_image = matches!(o.kind, ObjectKind::Image(_));
        let by_object = req.by_object && !is_image;
        let color = if is_image {
            Rgb(128, 128, 128)
        } else if by_object {
            OBJECT_PALETTE[i % OBJECT_PALETTE.len()]
        } else {
            o.layer
        };
        let fill = by_object
            || (req
                .doc
                .layer(o.layer)
                .is_some_and(|l| l.mode == LayerMode::Fill)
                && !is_image);
        if fill {
            let mut pb = PathBuilder::new();
            add_polylines(&mut pb, &polys, true);
            if let Some(path) = pb.finish() {
                pixmap.fill_path(
                    &path,
                    &paint(layer_color(color, if by_object { 90 } else { 70 })),
                    FillRule::EvenOdd,
                    t,
                    None,
                );
            }
        }
        let mut pb = PathBuilder::new();
        add_polylines(&mut pb, &polys, false);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: stroke_mm as f32,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &paint(layer_color(color, 255)), &stroke, t, None);
        }
        visible += 1;
        let name = crate::describe::layer_name(req.doc, o.layer);
        let entry = (name, o.layer.to_string());
        if !layers.contains(&entry) {
            layers.push(entry);
        }
        if req.labels {
            if labels.len() < MAX_LABELS {
                labels.push((o.id.clone(), label_point(&polys, &bounds)));
            } else {
                labels_more += 1;
            }
        }
        if by_object {
            if object_colors.len() < MAX_OBJECT_COLORS {
                object_colors.push((o.id.clone(), color.to_string()));
            } else {
                object_colors_more += 1;
            }
        }
    }

    // Números: cuadros en píxeles (sin la transformación del documento).
    let s = (max_px / 500.0).round().clamp(2.0, 4.0) as i64;
    for (n, (_, at)) in labels.iter().enumerate() {
        let cx = ((at[0] - x0) * scale).round() as i64;
        let cy = ((y1 - at[1]) * scale).round() as i64;
        crate::digits::draw(cx, cy, &(n + 1).to_string(), s, |x, y, side, c| {
            if let Some(r) =
                tiny_skia::Rect::from_xywh(x as f32, y as f32, side as f32, side as f32)
            {
                let mut p = paint(Color::from_rgba8(c[0], c[1], c[2], 255));
                p.anti_alias = false;
                pixmap.fill_rect(r, &p, Transform::identity(), None);
            }
        });
    }

    let png = pixmap
        .encode_png()
        .map_err(|e| format!("PNG encoding failed: {e}"))?;
    Ok(Rendered {
        png,
        width_px: w as u32,
        height_px: h as u32,
        px_per_mm: r3(scale),
        visible,
        grid_mm,
        layers,
        images_drawn,
        object_colors,
        object_colors_more,
        labels: labels.into_iter().map(|(id, _)| id).collect(),
        labels_more,
        warnings,
    })
}

/// Un punto bien adentro del objeto para su número: de una rejilla sobre su caja, el punto
/// interior (regla par-impar de los contornos cerrados) más lejos del borde. Sin contornos
/// cerrados, o si ningún punto cae adentro, el centro de la caja.
fn label_point(polys: &[Polyline], b: &tlaku_core::Bounds) -> [f64; 2] {
    const N: usize = 16;
    let center = [(b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0];
    let closed: Vec<&Polyline> = polys
        .iter()
        .filter(|p| p.closed && p.points.len() >= 3)
        .collect();
    if closed.is_empty() {
        return center;
    }
    let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let mut best: Option<(f64, [f64; 2])> = None;
    for i in 0..N {
        for j in 0..N {
            let p = tlaku_core::Point::new(
                b.min.x + w * (i as f64 + 0.5) / N as f64,
                b.min.y + h * (j as f64 + 0.5) / N as f64,
            );
            let inside = closed
                .iter()
                .filter(|c| tlaku_geom::point_in_polygon(p, &c.points))
                .count()
                % 2
                == 1;
            if !inside {
                continue;
            }
            let d = closed
                .iter()
                .flat_map(|c| {
                    let n = c.points.len();
                    (0..n).map(move |k| seg_dist(p, c.points[k], c.points[(k + 1) % n]))
                })
                .fold(f64::MAX, f64::min);
            if best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, [p.x, p.y]));
            }
        }
    }
    best.map_or(center, |(_, p)| p)
}

fn seg_dist(p: tlaku_core::Point, a: tlaku_core::Point, b: tlaku_core::Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((p.x - a.x - t * dx).powi(2) + (p.y - a.y - t * dy).powi(2)).sqrt()
}

/// Dibuja una imagen raster en su sitio. Se reduce al tamaño con que se verá (no se decodifica
/// ni se pinta más de lo que cabe en el PNG). `adjust` aplica brillo, contraste, gamma e inversión
/// de la capa de imagen y deja la imagen en grises (como se grabaría). Con `screen` (modo e
/// intervalo de la capa) se dibuja el tramado: el motor de grabado, a la rejilla de la capa o, si
/// el PNG no la resuelve, a la más fina que cabe (así cada punto sale con su tono de gris real).
/// Devuelve una nota si el tramado salió más grueso que el real.
#[allow(clippy::too_many_arguments)]
fn draw_image(
    pixmap: &mut Pixmap,
    obj: &DesignObject,
    img: &tlaku_doc::ImageObject,
    load: &ImageLoader<'_>,
    adjust: Option<tlaku_raster::ImageAdjust>,
    screen: Option<(tlaku_raster::RasterMode, f64)>,
    scale: f64,
    origin: [f64; 2],
) -> Result<Option<String>, String> {
    let loaded = load(&img.source_path)?;
    let [w, h] = img.size_mm;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err("it has no valid size".to_string());
    }
    // Lado en píxeles de salida (con la escala del objeto).
    let t = &obj.transform;
    let out_w = (w * t[0].hypot(t[1]) * scale).ceil().clamp(1.0, 4096.0) as u32;
    let out_h = (h * t[2].hypot(t[3]) * scale).ceil().clamp(1.0, 4096.0) as u32;
    let mut note = None;
    let dither = match (screen, adjust) {
        (Some((mode, interval)), Some(a)) => {
            let (pw_mm, ph_mm) = (w * t[0].hypot(t[1]), h * t[2].hypot(t[3]));
            // Rejilla de la capa, o la más fina que el PNG distingue (un punto por píxel).
            let eff = interval
                .max(1.0 / scale)
                .max(pw_mm / 4096.0)
                .max(ph_mm / 4096.0);
            if eff > interval * (1.0 + 1e-9) {
                note = Some(format!(
                    "dithering drawn on a {} mm grid (the layer engraves at {} mm); zoom in with region_mm to see the real dots.",
                    r3(eff),
                    r3(interval)
                ));
            }
            Some((mode, eff, pw_mm, ph_mm, a))
        }
        _ => None,
    };
    if let Some((mode, eff, pw_mm, ph_mm, a)) = dither {
        let cols = (pw_mm / eff).round().max(1.0) as u32;
        let rows = (ph_mm / eff).round().max(1.0) as u32;
        let source = (loaded.width(), loaded.height());
        let small = if source.0 > cols || source.1 > rows {
            loaded.resize_exact(
                cols.min(source.0),
                rows.min(source.1),
                image::imageops::FilterType::Triangle,
            )
        } else {
            loaded
        };
        // Los radios de realce y de quitar motas se dan en píxeles de la imagen original.
        let factor = ((f64::from(source.0) * f64::from(source.1))
            / (f64::from(cols) * f64::from(rows)))
        .sqrt()
        .max(1.0);
        let adj = tlaku_raster::ImageAdjust {
            enhance_radius_px: (f64::from(a.enhance_radius_px) / factor) as f32,
            denoise_px: if a.denoise_px > 0 {
                (f64::from(a.denoise_px) / factor).ceil().max(1.0) as u32
            } else {
                0
            },
            ..a
        };
        let gray = tlaku_raster::gray::from_dynamic(&small, tlaku_raster::Luma::Rec709);
        let opts = tlaku_raster::ProcessOptions {
            adjust: adj,
            sampling: tlaku_raster::Sampling::Interval(eff),
            mode,
            serpentine: true,
        };
        let bitmap = tlaku_raster::process(&gray, pw_mm, ph_mm, &opts)?;
        let mut out = image::RgbaImage::new(bitmap.width as u32, bitmap.height as u32);
        // Potencia 0..1 (0 = apagado = papel); el punto grabado se ve negro.
        for (px, v) in out.pixels_mut().zip(&bitmap.data) {
            let c = ((1.0 - v.clamp(0.0, 1.0)) * 255.0).round() as u8;
            *px = image::Rgba([c, c, c, 255]);
        }
        return paint_picture(pixmap, obj, img, out, scale, origin, true).map(|()| note);
    }
    let small = if loaded.width() > out_w || loaded.height() > out_h {
        loaded.resize_exact(
            out_w.min(loaded.width()),
            out_h.min(loaded.height()),
            image::imageops::FilterType::Triangle,
        )
    } else {
        loaded
    };
    let rgba = match adjust {
        Some(a) => {
            let adj = tlaku_raster::ImageAdjust {
                enhance_radius_px: 0.0,
                enhance_amount: 0.0,
                denoise_px: 0,
                ..a
            };
            let gray = tlaku_raster::gray::from_dynamic(&small, tlaku_raster::Luma::Rec709);
            let g = adj.apply(&gray);
            let mut out = image::RgbaImage::new(g.width as u32, g.height as u32);
            for (px, v) in out.pixels_mut().zip(&g.data) {
                let c = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                *px = image::Rgba([c, c, c, 255]);
            }
            out
        }
        None => small.to_rgba8(),
    };
    paint_picture(pixmap, obj, img, rgba, scale, origin, false).map(|()| note)
}

/// Pinta `rgba` (la imagen ya lista, fila 0 arriba) sobre el recuadro del objeto. Con `sharp` sin
/// suavizar al ampliar (cada punto del tramado se queda como punto).
fn paint_picture(
    pixmap: &mut Pixmap,
    obj: &DesignObject,
    img: &tlaku_doc::ImageObject,
    rgba: image::RgbaImage,
    scale: f64,
    origin: [f64; 2],
    sharp: bool,
) -> Result<(), String> {
    let [w, h] = img.size_mm;
    let t = &obj.transform;
    let (pw, ph) = (rgba.width(), rgba.height());
    let mut tex = Pixmap::new(pw, ph).ok_or("cannot allocate the picture")?;
    for (dst, src) in tex.pixels_mut().iter_mut().zip(rgba.pixels()) {
        let [r, g, b, a] = src.0;
        *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    // Píxel de la imagen (Y abajo) -> mm locales (Y arriba) -> documento -> píxeles de la vista.
    let local_from_px: tlaku_doc::affine::Transform =
        [w / f64::from(pw), 0.0, 0.0, -h / f64::from(ph), 0.0, h];
    let doc_from_px = tlaku_doc::affine::compose(t, &local_from_px);
    let out_from_doc: tlaku_doc::affine::Transform = [
        scale,
        0.0,
        0.0,
        -scale,
        -origin[0] * scale,
        origin[1] * scale,
    ];
    let m = tlaku_doc::affine::compose(&out_from_doc, &doc_from_px);
    let transform = Transform::from_row(
        m[0] as f32,
        m[1] as f32,
        m[2] as f32,
        m[3] as f32,
        m[4] as f32,
        m[5] as f32,
    );
    let paint = Paint {
        shader: Pattern::new(
            tex.as_ref(),
            SpreadMode::Pad,
            if sharp {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
            1.0,
            Transform::identity(),
        ),
        ..Paint::default()
    };
    let rect = tiny_skia::Rect::from_xywh(0.0, 0.0, pw as f32, ph as f32).ok_or("empty picture")?;
    pixmap.fill_path(
        &PathBuilder::from_rect(rect),
        &paint,
        FillRule::Winding,
        transform,
        None,
    );
    Ok(())
}

/// Vista del calco: la imagen original (aclarada) con los contornos y el relleno del calco en rojo.
///
/// `size_mm` es el tamaño con que se calcó; `max_px` el lado mayor del PNG; `fill` rellena los
/// contornos (no tiene sentido con líneas centrales abiertas).
pub fn trace_overlay(
    original: &image::DynamicImage,
    paths: &[tlaku_core::bezpath::BezPath],
    size_mm: [f64; 2],
    max_px: u32,
    fill: bool,
) -> Result<Vec<u8>, String> {
    let scale = f64::from(max_px.clamp(32, 4096)) / size_mm[0].max(size_mm[1]);
    let (w, h) = (
        (size_mm[0] * scale).ceil().max(1.0) as u32,
        (size_mm[1] * scale).ceil().max(1.0) as u32,
    );
    let small = original
        .resize_exact(w, h, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut pixmap = Pixmap::new(w, h).ok_or("Cannot allocate the image.")?;
    // Sobre blanco y aclarada al 40 % para que el rojo se distinga.
    let (rgba, _) = pixmap.data_mut().as_chunks_mut::<4>();
    for (dst, src) in rgba.iter_mut().zip(small.pixels()) {
        let a = f32::from(src.0[3]) / 255.0;
        for (d, s) in dst.iter_mut().zip(src.0).take(3) {
            let on_white = f32::from(s) * a + 255.0 * (1.0 - a);
            *d = (on_white * 0.6 + 255.0 * 0.4).round().clamp(0.0, 255.0) as u8;
        }
        dst[3] = 255;
    }
    let t = Transform::from_row(
        scale as f32,
        0.0,
        0.0,
        -scale as f32,
        0.0,
        (size_mm[1] * scale) as f32,
    );
    let px_mm = 1.0 / scale;
    let mut pb = PathBuilder::new();
    for p in paths {
        add_polylines(&mut pb, &p.flatten((0.4 * px_mm).max(0.002)), false);
    }
    if let Some(path) = pb.finish() {
        if fill {
            pixmap.fill_path(
                &path,
                &paint(Color::from_rgba8(220, 0, 0, 60)),
                FillRule::EvenOdd,
                t,
                None,
            );
        }
        let stroke = Stroke {
            width: (1.5 * px_mm) as f32,
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &path,
            &paint(Color::from_rgba8(220, 0, 0, 255)),
            &stroke,
            t,
            None,
        );
    }
    pixmap
        .encode_png()
        .map_err(|e| format!("PNG encoding failed: {e}"))
}

/// Qué capas cuentan como "el diseño" al compararlo con una referencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskLayers {
    /// Capas de corte (modo línea).
    Cut,
    /// Capas de grabado (modo relleno).
    Engrave,
    /// Las dos.
    All,
}

pub struct MaskRequest<'a> {
    pub doc: &'a Document,
    /// Solo estos objetos (índices en `doc.objects`); `None` = todos.
    pub only: Option<&'a HashSet<usize>>,
    pub layers: MaskLayers,
    /// Zona `[x0, y0, x1, y1]` en mm y tamaño de la rejilla en píxeles.
    pub view: [f64; 4],
    pub width: u32,
    pub height: u32,
}

/// Contornos cerrados que aportan material al diseño: `(cortes, grabados)`. Los cortes forman una
/// sola región por la regla par-impar (un círculo dentro de un contorno es un agujero aunque sea
/// otro objeto); cada objeto grabado se rellena por su cuenta. También devuelve cuántos contornos
/// abiertos se ignoraron.
pub fn design_shapes(
    doc: &Document,
    only: Option<&HashSet<usize>>,
    layers: MaskLayers,
    tolerance_mm: f64,
) -> (Vec<Polyline>, Vec<Vec<Polyline>>, usize) {
    let mut cut: Vec<Polyline> = Vec::new();
    let mut engrave: Vec<Vec<Polyline>> = Vec::new();
    let mut open = 0usize;
    for (i, o) in doc.objects.iter().enumerate() {
        if only.is_some_and(|s| !s.contains(&i)) || !is_drawn(doc, o) {
            continue;
        }
        if !matches!(o.kind, ObjectKind::Vector(_) | ObjectKind::Text(_)) {
            continue;
        }
        let Some(layer) = doc.layer(o.layer) else {
            continue;
        };
        let wants_cut = layer.mode == LayerMode::Line && layers != MaskLayers::Engrave;
        let wants_engrave = layer.mode == LayerMode::Fill && layers != MaskLayers::Cut;
        if !wants_cut && !wants_engrave {
            continue;
        }
        let (closed, not_closed): (Vec<Polyline>, Vec<Polyline>) = o
            .polylines_with(tolerance_mm)
            .into_iter()
            .partition(|p| p.closed && p.points.len() >= 3);
        open += not_closed.iter().filter(|p| p.points.len() >= 2).count();
        if wants_cut {
            cut.extend(closed);
        } else {
            engrave.push(closed);
        }
    }
    (cut, engrave, open)
}

/// Rasteriza el material del diseño en una rejilla de `width` x `height` píxeles (fila 0 arriba):
/// `true` donde hay pieza. Usa el mismo `tiny-skia` que la vista, con borde suave que se corta a
/// la mitad de la cobertura.
pub fn rasterize_mask(req: &MaskRequest) -> Result<Vec<bool>, String> {
    let [x0, y0, x1, y1] = req.view;
    let (vw, vh) = (x1 - x0, y1 - y0);
    if !(vw.is_finite() && vh.is_finite() && vw > 0.0 && vh > 0.0) {
        return Err("The view has no area.".to_string());
    }
    let mut pixmap = Pixmap::new(req.width, req.height).ok_or("Cannot allocate the image.")?;
    let (sx, sy) = (f64::from(req.width) / vw, f64::from(req.height) / vh);
    let t = Transform::from_row(
        sx as f32,
        0.0,
        0.0,
        -sy as f32,
        (-x0 * sx) as f32,
        (y1 * sy) as f32,
    );
    let tolerance = (0.25 / sx.max(sy)).max(0.002);
    let (cut, engrave, _) = design_shapes(req.doc, req.only, req.layers, tolerance);
    let black = paint(Color::BLACK);
    let mut fill = |polys: &[Polyline]| {
        let mut pb = PathBuilder::new();
        add_polylines(&mut pb, polys, true);
        if let Some(path) = pb.finish() {
            pixmap.fill_path(&path, &black, FillRule::EvenOdd, t, None);
        }
    };
    fill(&cut);
    for shape in &engrave {
        fill(shape);
    }
    Ok(pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[3] >= 128)
        .collect())
}
