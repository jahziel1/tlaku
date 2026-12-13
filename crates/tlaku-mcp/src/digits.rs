//! Números en una imagen con una fuente de puntos de 5 x 7, sin dependencias: los usan la vista
//! previa de `tlaku_segment_image` y las etiquetas de `tlaku_render_view`.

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

/// Dibuja `text` (solo dígitos; lo demás se salta) centrado en `(cx, cy)` píxeles, con cuadros
/// de `s` píxeles: primero el contorno negro y encima los dígitos blancos. `put(x, y, lado, rgb)`
/// pinta un cuadro.
pub fn draw(cx: i64, cy: i64, text: &str, s: i64, mut put: impl FnMut(i64, i64, i64, [u8; 3])) {
    let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_digit).collect();
    let n = digits.len() as i64;
    let width = n * 6 * s - s;
    let (x0, y0) = (cx - width / 2, cy - 7 * s / 2);
    let o = (s / 2).max(1);
    for (pass, color) in [(0, [0, 0, 0]), (1, [255, 255, 255])] {
        for (i, ch) in digits.iter().enumerate() {
            let glyph = &GLYPHS[usize::from(ch - b'0')];
            let gx = x0 + i as i64 * 6 * s;
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if bits >> (4 - col) & 1 == 0 {
                        continue;
                    }
                    let (px, py) = (gx + col * s, y0 + row as i64 * s);
                    let grow = if pass == 0 { o } else { 0 };
                    put(px - grow, py - grow, s + 2 * grow, color);
                }
            }
        }
    }
}
