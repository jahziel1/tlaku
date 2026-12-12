//! Comparación de dos máscaras (el diseño rasterizado y la referencia binarizada) en la misma
//! rejilla de píxeles (`tlaku_compare_with_reference`).
//!
//! Funciones puras: IoU, lo que sobra y lo que falta, el desglose por casillas de una rejilla de
//! N x N y la imagen de diferencias. La fila 0 de las máscaras es la de arriba; el píxel (ix, iy)
//! tiene su centro en `x = x0 + (ix + 0,5) / ppm`, `y = y1 - (iy + 0,5) / ppm` (mm, Y arriba).

use tiny_skia::Pixmap;
use tlaku_core::Rgb;

/// Qué parte de la imagen se calcó (para repetirla al comparar).
#[derive(Debug, Clone, PartialEq)]
pub enum TraceRegion {
    /// `[x, y, w, h]` en píxeles del archivo.
    Rect([u32; 4]),
    /// Polígono (o elipse ya convertida) en píxeles del archivo.
    Polygon(Vec<[f64; 2]>),
}

/// Con qué reglas se calcó una capa con `tlaku_trace_image`: así `tlaku_compare_with_reference`
/// binariza la referencia igual que el calco, en vez de usar un umbral sugerido distinto.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceMemo {
    pub layer: Rgb,
    /// Nombre de la imagen de origen (el mismo que da `image_source`).
    pub source: String,
    /// Tamaño en píxeles del archivo de origen.
    pub image_px: [u32; 2],
    pub threshold: f64,
    pub invert: bool,
    /// Con `levels`: intervalo de luminancia `[desde, hasta)` de la banda (0 a 1; `hasta` >= 1 = sin tope).
    pub band: Option<[f64; 2]>,
    /// La capa lleva la plantilla (hoja menos la banda).
    pub stencil: bool,
    /// Con `image_frame_mm`: `[x, y, ancho]` de la imagen entera en mm.
    pub frame_mm: Option<[f64; 3]>,
    pub region: Option<TraceRegion>,
}

/// Cuántos recuerdos de calco guarda un documento (uno por capa; el último de cada capa gana).
pub const MAX_TRACE_MEMOS: usize = 64;

impl TraceMemo {
    /// Guarda este recuerdo en la lista, reemplazando el anterior de la misma capa.
    pub fn remember(self, list: &mut Vec<TraceMemo>) {
        list.retain(|m| m.layer != self.layer);
        list.push(self);
        if list.len() > MAX_TRACE_MEMOS {
            list.remove(0);
        }
    }
}

/// Rejilla de píxeles y su lugar en el documento.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// Zona que cubre la rejilla `[x0, y0, x1, y1]` en mm.
    pub view: [f64; 4],
    pub px_per_mm: f64,
}

impl Frame {
    /// Centro del píxel `(ix, iy)` en mm.
    pub fn center(&self, ix: usize, iy: usize) -> (f64, f64) {
        (
            self.view[0] + (ix as f64 + 0.5) / self.px_per_mm,
            self.view[3] - (iy as f64 + 0.5) / self.px_per_mm,
        )
    }
}

#[derive(Debug, Clone)]
pub struct Cell {
    /// Fila (0 = arriba) y columna (0 = izquierda).
    pub row: usize,
    pub col: usize,
    /// `[x_min, y_min, x_max, y_max]` en mm.
    pub bbox_mm: [f64; 4],
    pub design_mm2: f64,
    pub reference_mm2: f64,
    /// Diseño donde la referencia no tiene nada.
    pub extra_mm2: f64,
    /// Referencia que el diseño no cubre.
    pub missing_mm2: f64,
    /// `None` si la casilla está vacía en las dos.
    pub iou: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Comparison {
    pub design_mm2: f64,
    pub reference_mm2: f64,
    pub intersection_mm2: f64,
    /// Intersección sobre unión (1 = idénticos, 0 = disjuntos).
    pub iou: f64,
    pub extra_mm2: f64,
    pub missing_mm2: f64,
    pub cells: Vec<Cell>,
}

/// Compara las máscaras. `cmp_box` (`[x0, y0, x1, y1]` mm) es la zona que se reparte en `n` x `n`
/// casillas; los píxeles fuera de ella cuentan en los totales pero en ninguna casilla.
pub fn compare_masks(
    design: &[bool],
    reference: &[bool],
    frame: &Frame,
    cmp_box: [f64; 4],
    n: usize,
) -> Comparison {
    let n = n.max(1);
    let px_mm2 = 1.0 / (frame.px_per_mm * frame.px_per_mm);
    let (bw, bh) = (cmp_box[2] - cmp_box[0], cmp_box[3] - cmp_box[1]);
    // (diseño, referencia, ambos) por casilla.
    let mut counts = vec![[0u64; 3]; n * n];
    let (mut d_tot, mut r_tot, mut both_tot) = (0u64, 0u64, 0u64);
    for iy in 0..frame.height {
        for ix in 0..frame.width {
            let i = iy * frame.width + ix;
            let (d, r) = (design[i], reference[i]);
            if !d && !r {
                continue;
            }
            d_tot += u64::from(d);
            r_tot += u64::from(r);
            both_tot += u64::from(d && r);
            let (x, y) = frame.center(ix, iy);
            if bw <= 0.0 || bh <= 0.0 {
                continue;
            }
            let (fx, fy) = ((x - cmp_box[0]) / bw, (cmp_box[3] - y) / bh);
            if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
                continue;
            }
            let (col, row) = ((fx * n as f64) as usize, (fy * n as f64) as usize);
            let c = &mut counts[row.min(n - 1) * n + col.min(n - 1)];
            c[0] += u64::from(d);
            c[1] += u64::from(r);
            c[2] += u64::from(d && r);
        }
    }
    let mut cells = Vec::with_capacity(n * n);
    for row in 0..n {
        for col in 0..n {
            let [d, r, both] = counts[row * n + col];
            let union = d + r - both;
            cells.push(Cell {
                row,
                col,
                bbox_mm: [
                    cmp_box[0] + bw * col as f64 / n as f64,
                    cmp_box[3] - bh * (row + 1) as f64 / n as f64,
                    cmp_box[0] + bw * (col + 1) as f64 / n as f64,
                    cmp_box[3] - bh * row as f64 / n as f64,
                ],
                design_mm2: d as f64 * px_mm2,
                reference_mm2: r as f64 * px_mm2,
                extra_mm2: (d - both) as f64 * px_mm2,
                missing_mm2: (r - both) as f64 * px_mm2,
                iou: (union > 0).then(|| both as f64 / union as f64),
            });
        }
    }
    let union = d_tot + r_tot - both_tot;
    Comparison {
        design_mm2: d_tot as f64 * px_mm2,
        reference_mm2: r_tot as f64 * px_mm2,
        intersection_mm2: both_tot as f64 * px_mm2,
        iou: if union > 0 {
            both_tot as f64 / union as f64
        } else {
            0.0
        },
        extra_mm2: (d_tot - both_tot) as f64 * px_mm2,
        missing_mm2: (r_tot - both_tot) as f64 * px_mm2,
        cells,
    }
}

/// PNG de diferencias: gris oscuro donde coinciden, rojo donde el diseño sobra, azul donde falta
/// y blanco donde no hay nada en ninguno; las líneas de la rejilla de casillas en gris claro.
pub fn diff_png(
    design: &[bool],
    reference: &[bool],
    frame: &Frame,
    cmp_box: [f64; 4],
    n: usize,
) -> Result<Vec<u8>, String> {
    let mut pm =
        Pixmap::new(frame.width as u32, frame.height as u32).ok_or("Cannot allocate the image.")?;
    let data = pm.data_mut();
    for (i, px) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let rgb: [u8; 3] = match (design[i], reference[i]) {
            (true, true) => [70, 70, 70],
            (true, false) => [225, 60, 60],
            (false, true) => [60, 110, 230],
            (false, false) => [255, 255, 255],
        };
        *px = [rgb[0], rgb[1], rgb[2], 255];
    }
    // Líneas de la rejilla de casillas.
    let to_px = |x: f64, y: f64| {
        (
            (x - frame.view[0]) * frame.px_per_mm,
            (frame.view[3] - y) * frame.px_per_mm,
        )
    };
    let mut put = |x: i64, y: i64| {
        if x >= 0 && y >= 0 && (x as usize) < frame.width && (y as usize) < frame.height {
            let o = (y as usize * frame.width + x as usize) * 4;
            if data[o..o + 3] == [255, 255, 255] {
                data[o..o + 3].copy_from_slice(&[205, 210, 218]);
            }
        }
    };
    for k in 0..=n {
        let x = cmp_box[0] + (cmp_box[2] - cmp_box[0]) * k as f64 / n as f64;
        let y = cmp_box[3] - (cmp_box[3] - cmp_box[1]) * k as f64 / n as f64;
        let (px, _) = to_px(x, cmp_box[1]);
        let (_, py) = to_px(cmp_box[0], y);
        for t in 0..frame.height as i64 {
            put(px.round() as i64, t);
        }
        for t in 0..frame.width as i64 {
            put(t, py.round() as i64);
        }
    }
    pm.encode_png()
        .map_err(|e| format!("PNG encoding failed: {e}"))
}

/// Caja de la tinta de una máscara `w` x `h`, sin contar las motas: las piezas conexas (vecinas
/// en cruz) de menos de `max(4, tinta / 1000)` píxeles no extienden la caja. Si lo que queda no es
/// al menos la mitad de la tinta, cuenta todo. Devuelve `([x0, y0, x1, y1], motas ignoradas)` con
/// el máximo exclusivo, o `None` si no hay tinta.
pub fn ink_box(ink: &[bool], w: usize, h: usize) -> Option<([usize; 4], usize)> {
    debug_assert_eq!(ink.len(), w * h);
    let total = ink.iter().filter(|v| **v).count();
    if total == 0 {
        return None;
    }
    let min_area = (total / 1000).max(4);
    let mut seen = vec![false; w * h];
    let mut stack: Vec<usize> = Vec::new();
    let mut kept_box = [usize::MAX, usize::MAX, 0, 0];
    let mut all_box = kept_box;
    let (mut kept_area, mut specks) = (0usize, 0usize);
    for start in 0..w * h {
        if !ink[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut area = 0usize;
        let mut b = [usize::MAX, usize::MAX, 0, 0];
        while let Some(i) = stack.pop() {
            area += 1;
            let (x, y) = (i % w, i / w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            let mut push = |j: usize| {
                if ink[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1);
            }
            if x + 1 < w {
                push(i + 1);
            }
            if y > 0 {
                push(i - w);
            }
            if y + 1 < h {
                push(i + w);
            }
        }
        all_box = [
            all_box[0].min(b[0]),
            all_box[1].min(b[1]),
            all_box[2].max(b[2]),
            all_box[3].max(b[3]),
        ];
        if area >= min_area {
            kept_area += area;
            kept_box = [
                kept_box[0].min(b[0]),
                kept_box[1].min(b[1]),
                kept_box[2].max(b[2]),
                kept_box[3].max(b[3]),
            ];
        } else {
            specks += 1;
        }
    }
    if kept_area * 2 < total {
        return Some((all_box, 0));
    }
    Some((kept_box, specks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_box_ignores_far_specks_but_keeps_stippling() {
        let (w, h) = (200, 100);
        let mut m = vec![false; w * h];
        for y in 20..80 {
            for x in 30..150 {
                m[y * w + x] = true;
            }
        }
        // Una mota de 2 x 2 lejos.
        for (x, y) in [(190, 2), (191, 2), (190, 3), (191, 3)] {
            m[y * w + x] = true;
        }
        let (b, specks) = ink_box(&m, w, h).unwrap();
        assert_eq!(b, [30, 20, 150, 80]);
        assert_eq!(specks, 1);
        assert!(ink_box(&[false; 10], 5, 2).is_none());
        // Puntillismo: muchos puntos de 2 x 2 y ninguna pieza grande: cuenta todo.
        let mut dots = vec![false; w * h];
        for gx in 0..10 {
            for gy in 0..5 {
                let (x, y) = (5 + gx * 20, 5 + gy * 20);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    dots[(y + dy) * w + x + dx] = true;
                }
            }
        }
        let (b, specks) = ink_box(&dots, w, h).unwrap();
        assert_eq!((b[0], b[1], b[2], b[3], specks), (5, 5, 187, 87, 0));
    }

    /// Rejilla de 100 x 100 px a 1 px/mm con el origen abajo a la izquierda.
    fn frame() -> Frame {
        Frame {
            width: 100,
            height: 100,
            view: [0.0, 0.0, 100.0, 100.0],
            px_per_mm: 1.0,
        }
    }

    /// Rectángulo `[x0, y0, x1, y1]` en mm.
    fn rect(f: &Frame, r: [f64; 4]) -> Vec<bool> {
        (0..f.width * f.height)
            .map(|i| {
                let (x, y) = f.center(i % f.width, i / f.width);
                x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
            })
            .collect()
    }

    #[test]
    fn identical_masks_have_iou_one() {
        let f = frame();
        let a = rect(&f, [20.0, 20.0, 60.0, 50.0]);
        let c = compare_masks(&a, &a, &f, [20.0, 20.0, 60.0, 50.0], 3);
        assert_eq!(c.iou, 1.0);
        assert_eq!(c.extra_mm2, 0.0);
        assert_eq!(c.missing_mm2, 0.0);
        assert_eq!(c.design_mm2, 1200.0);
        assert!(c.cells.iter().all(|k| k.iou == Some(1.0)));
    }

    #[test]
    fn disjoint_masks_have_iou_zero() {
        let f = frame();
        let a = rect(&f, [0.0, 0.0, 30.0, 30.0]);
        let b = rect(&f, [60.0, 60.0, 90.0, 90.0]);
        let c = compare_masks(&a, &b, &f, [0.0, 0.0, 90.0, 90.0], 3);
        assert_eq!(c.iou, 0.0);
        assert_eq!(c.intersection_mm2, 0.0);
        assert_eq!(c.extra_mm2, 900.0);
        assert_eq!(c.missing_mm2, 900.0);
    }

    #[test]
    fn a_half_shifted_rectangle_gives_one_third() {
        let f = frame();
        // 20 x 10 desplazado la mitad de su ancho: intersección 10 x 10, unión 300.
        let a = rect(&f, [10.0, 10.0, 30.0, 20.0]);
        let b = rect(&f, [20.0, 10.0, 40.0, 20.0]);
        let c = compare_masks(&a, &b, &f, [10.0, 10.0, 40.0, 20.0], 3);
        assert!((c.iou - 1.0 / 3.0).abs() < 1e-9, "{}", c.iou);
        assert_eq!(c.extra_mm2, 100.0);
        assert_eq!(c.missing_mm2, 100.0);
        // Con 3 columnas de 10 mm: izquierda solo el diseño, centro los dos, derecha solo la referencia.
        let mid = c
            .cells
            .iter()
            .filter(|k| k.col == 1 && k.iou.is_some())
            .count();
        assert!(mid >= 1);
        let left: f64 = c
            .cells
            .iter()
            .filter(|k| k.col == 0)
            .map(|k| k.extra_mm2)
            .sum();
        let right: f64 = c
            .cells
            .iter()
            .filter(|k| k.col == 2)
            .map(|k| k.missing_mm2)
            .sum();
        assert_eq!((left, right), (100.0, 100.0));
    }

    #[test]
    fn cells_run_from_the_top_row_and_report_their_box() {
        let f = frame();
        // Solo el diseño, en la parte alta de la caja.
        let a = rect(&f, [0.0, 70.0, 90.0, 90.0]);
        let b = vec![false; f.width * f.height];
        let c = compare_masks(&a, &b, &f, [0.0, 0.0, 90.0, 90.0], 3);
        let top = &c.cells[0];
        assert_eq!((top.row, top.col), (0, 0));
        assert_eq!(top.bbox_mm, [0.0, 60.0, 30.0, 90.0]);
        assert!(top.extra_mm2 > 0.0);
        let bottom: f64 = c.cells[6..].iter().map(|k| k.design_mm2).sum();
        assert_eq!(bottom, 0.0);
    }

    #[test]
    fn diff_image_has_the_frame_size() {
        let f = frame();
        let a = rect(&f, [0.0, 0.0, 50.0, 50.0]);
        let b = rect(&f, [25.0, 25.0, 75.0, 75.0]);
        let png = diff_png(&a, &b, &f, [0.0, 0.0, 75.0, 75.0], 3).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }
}
