//! La vista previa de `tlaku_segment_image`: cada grupo pintado con su color medio, con una
//! línea oscura entre grupos y su número encima (fuente de puntos 5 x 7, sin dependencias).

use super::algo::Group;
use image::{Rgb, RgbImage};

/// Lado largo de la vista previa: se reduce lo que pasa de aquí y se amplía lo que queda por
/// debajo del mínimo (para que los números se lean).
const MAX_SIDE: usize = 1000;
const MIN_SIDE: usize = 400;

const GLYPHS: [[u8; 7]; 10] = [
    [
        0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
    ],
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
    ],
    [
        0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
    ],
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ],
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
    ],
    [
        0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
    ],
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
    ],
];

/// Dibuja `text` (solo dígitos) centrado en `(cx, cy)`: blanco con contorno negro.
fn draw_number(img: &mut RgbImage, cx: i64, cy: i64, text: &str, s: i64) {
    let n = text.len() as i64;
    let width = n * 6 * s - s;
    let (x0, y0) = (cx - width / 2, cy - 7 * s / 2);
    let o = (s / 2).max(1);
    for (pass, color) in [(0, Rgb([0, 0, 0])), (1, Rgb([255, 255, 255]))] {
        for (i, ch) in text.bytes().enumerate() {
            let glyph = &GLYPHS[usize::from(ch - b'0')];
            let gx = x0 + i as i64 * 6 * s;
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if bits >> (4 - col) & 1 == 0 {
                        continue;
                    }
                    let (px, py) = (gx + col * s, y0 + row as i64 * s);
                    let grow = if pass == 0 { o } else { 0 };
                    fill(img, px - grow, py - grow, s + 2 * grow, color);
                }
            }
        }
    }
}

fn fill(img: &mut RgbImage, x: i64, y: i64, side: i64, color: Rgb<u8>) {
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    for yy in y.max(0)..(y + side).min(h) {
        for xx in x.max(0)..(x + side).min(w) {
            img.put_pixel(xx as u32, yy as u32, color);
        }
    }
}

/// Pinta la vista previa de un mapa de etiquetas (`w` x `h`, ya ordenadas como `groups`).
pub(super) fn render(labels: &[u8], w: usize, h: usize, groups: &[Group]) -> RgbImage {
    let long = w.max(h);
    let scale = if long > MAX_SIDE {
        MAX_SIDE as f64 / long as f64
    } else if long < MIN_SIDE {
        MIN_SIDE as f64 / long as f64
    } else {
        1.0
    };
    let pw = ((w as f64 * scale).round() as usize).max(1);
    let ph = ((h as f64 * scale).round() as usize).max(1);
    let at = |x: usize, y: usize| labels[(y * h / ph) * w + x * w / pw];
    let mut img = RgbImage::new(pw as u32, ph as u32);
    for y in 0..ph {
        for x in 0..pw {
            let l = at(x, y);
            let edge = (x + 1 < pw && at(x + 1, y) != l) || (y + 1 < ph && at(x, y + 1) != l);
            let c = groups[usize::from(l)].color;
            let f = if edge { 0.5 } else { 1.0 };
            img.put_pixel(
                x as u32,
                y as u32,
                Rgb([0, 1, 2].map(|i| (f64::from(c[i]) * f) as u8)),
            );
        }
    }

    // Un punto del grupo cerca de su centro de masa donde poner el número.
    let n = groups.len();
    let mut sum = vec![[0f64; 2]; n];
    let mut count = vec![0f64; n];
    for (i, &l) in labels.iter().enumerate() {
        let l = usize::from(l);
        sum[l][0] += (i % w) as f64;
        sum[l][1] += (i / w) as f64;
        count[l] += 1.0;
    }
    let mut anchor = vec![(f64::MAX, 0usize, 0usize); n];
    for (i, &l) in labels.iter().enumerate() {
        let l = usize::from(l);
        let (x, y) = (i % w, i / w);
        let d =
            (x as f64 - sum[l][0] / count[l]).powi(2) + (y as f64 - sum[l][1] / count[l]).powi(2);
        if d < anchor[l].0 {
            anchor[l] = (d, x, y);
        }
    }
    let s = ((pw.min(ph) / 100) as i64).clamp(2, 6);
    for (i, a) in anchor.iter().enumerate() {
        if count[i] == 0.0 {
            continue;
        }
        let cx = ((a.1 as f64 + 0.5) * pw as f64 / w as f64) as i64;
        let cy = ((a.2 as f64 + 0.5) * ph as f64 / h as f64) as i64;
        draw_number(&mut img, cx, cy, &(i + 1).to_string(), s);
    }
    img
}
