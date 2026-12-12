//! Trazado por tonos: bandas de luminancia y región no rectangular para `tlaku_trace_image`.
//!
//! El calcador (`tlaku-trace`) binariza con un solo umbral. Para sacar varias bandas de una misma
//! imagen se arma, por cada banda, una imagen en blanco y negro (tinta = los píxeles de la banda
//! dentro de la región) y se traza con el mismo calcador: todas comparten tamaño y posición.

use image::{DynamicImage, GrayImage, Luma};

/// Cuántos umbrales (`levels`) se aceptan: 7 umbrales dan 8 bandas.
pub const MAX_LEVELS: usize = 7;

/// Cómo se reparten las bandas entre las capas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stack {
    /// Cada banda solo trae su intervalo; encajan sin encimarse.
    Bands,
    /// Cada banda incluye también todo lo más oscuro: capas apiladas.
    Cumulative,
}

/// Una banda de luminancia 0..255: entran los píxeles con `lo <= luminancia < hi`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub lo: f32,
    pub hi: f32,
}

impl Band {
    /// Intervalo en 0..1 (para la respuesta).
    pub fn tone_range(&self) -> [f64; 2] {
        let r = |v: f32| (f64::from(v) / 255.0).clamp(0.0, 1.0);
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        [round(r(self.lo)), round(r(self.hi))]
    }
}

/// Comprueba los umbrales: crecientes, entre 0 y 1 (sin incluirlos) y no más de `MAX_LEVELS`.
pub fn check_levels(levels: &[f64]) -> Result<(), String> {
    if levels.is_empty() {
        return Err(
            "levels is empty: give at least one threshold, for example [0.33, 0.66].".into(),
        );
    }
    if levels.len() > MAX_LEVELS {
        return Err(format!(
            "levels has {} thresholds; at most {MAX_LEVELS} (that makes {} bands).",
            levels.len(),
            MAX_LEVELS + 1
        ));
    }
    for (i, l) in levels.iter().enumerate() {
        if !l.is_finite() || *l <= 0.0 || *l >= 1.0 {
            return Err(format!(
                "levels[{i}] = {l} must be a number above 0 and below 1 (0 is black, 1 is white)."
            ));
        }
        if i > 0 && *l <= levels[i - 1] {
            return Err(format!(
                "levels must increase: levels[{i}] = {l} is not above levels[{}] = {}.",
                i - 1,
                levels[i - 1]
            ));
        }
    }
    Ok(())
}

/// Las bandas de oscuro a claro. Con `n` umbrales hay `n + 1`; la más clara se omite con
/// `skip_lightest` (suele ser el fondo).
pub fn plan_bands(levels: &[f64], stack: Stack, skip_lightest: bool) -> Vec<Band> {
    let cut = |l: f64| (l * 255.0) as f32;
    let mut out = Vec::new();
    for i in 0..=levels.len() {
        let last = i == levels.len();
        if last && skip_lightest {
            break;
        }
        let hi = if last { f32::INFINITY } else { cut(levels[i]) };
        let lo = match stack {
            Stack::Cumulative => 0.0,
            Stack::Bands if i == 0 => 0.0,
            Stack::Bands => cut(levels[i - 1]),
        };
        out.push(Band { lo, hi });
    }
    out
}

/// Luminancia de cada píxel (0 negro, 255 blanco), con el alfa compuesto sobre blanco; la misma
/// fórmula que usa el calcador.
pub fn luma(image: &DynamicImage) -> GrayImage {
    let rgba = image.to_rgba8();
    let mut out = GrayImage::new(rgba.width(), rgba.height());
    for (x, y, p) in rgba.enumerate_pixels() {
        let [r, g, b, a] = p.0;
        let l = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        let a = f32::from(a) / 255.0;
        let v = l * a + 255.0 * (1.0 - a);
        out.put_pixel(x, y, Luma([v.round().clamp(0.0, 255.0) as u8]));
    }
    out
}

/// Desenfoque gaussiano previo (sigma en píxeles); 0 no hace nada.
pub fn blurred(gray: GrayImage, sigma: f64) -> GrayImage {
    if sigma > 0.0 {
        image::imageops::blur(&gray, sigma as f32)
    } else {
        gray
    }
}

/// Máscara de un polígono (regla par-impar) sobre una imagen de `w` x `h` píxeles: `true` donde
/// el centro del píxel cae dentro. Los puntos van en píxeles de esa imagen, Y hacia abajo.
pub fn polygon_mask(w: u32, h: u32, points: &[[f64; 2]]) -> Vec<bool> {
    let (wu, hu) = (w as usize, h as usize);
    let mut mask = vec![false; wu * hu];
    let n = points.len();
    if n < 3 {
        return mask;
    }
    let mut xs: Vec<f64> = Vec::new();
    for y in 0..hu {
        let cy = y as f64 + 0.5;
        xs.clear();
        for i in 0..n {
            let (a, b) = (points[i], points[(i + 1) % n]);
            if (a[1] <= cy) != (b[1] <= cy) {
                xs.push(a[0] + (cy - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let from = (pair[0] - 0.5).ceil().max(0.0) as usize;
            let to = ((pair[1] - 0.5).ceil().max(0.0) as usize).min(wu);
            for x in from..to {
                mask[y * wu + x] = true;
            }
        }
    }
    mask
}

/// Polígono que aproxima una elipse `[cx, cy, rx, ry]` (píxeles): 180 vértices, con un error
/// de menos de 0,0002 radios.
pub fn ellipse_polygon(e: [f64; 4]) -> Vec<[f64; 2]> {
    const N: usize = 180;
    (0..N)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / N as f64;
            [e[0] + e[2] * a.cos(), e[1] + e[3] * a.sin()]
        })
        .collect()
}

/// Comprueba una elipse `[cx, cy, rx, ry]`: números finitos y radios mayores que 0.
pub fn check_ellipse(name: &str, e: [f64; 4]) -> Result<(), String> {
    if e.iter().any(|v| !v.is_finite()) || e[2] <= 0.0 || e[3] <= 0.0 {
        return Err(format!(
            "{name} must be [cx, cy, rx, ry] in pixels of the original image (center and radii), finite, with rx and ry above 0."
        ));
    }
    Ok(())
}

/// Imagen en blanco y negro para el calcador: negro (tinta) donde la luminancia cae en la banda
/// y, si hay máscara, dentro de la región; blanco en el resto.
pub fn band_image(gray: &GrayImage, mask: Option<&[bool]>, band: &Band) -> DynamicImage {
    let w = gray.width() as usize;
    let mut out = GrayImage::from_pixel(gray.width(), gray.height(), Luma([255]));
    for (x, y, p) in gray.enumerate_pixels() {
        let l = f32::from(p.0[0]);
        let inside = mask.is_none_or(|m| m[y as usize * w + x as usize]);
        if inside && l >= band.lo && l < band.hi {
            out.put_pixel(x, y, Luma([0]));
        }
    }
    DynamicImage::ImageLuma8(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_must_increase_inside_zero_and_one() {
        assert!(check_levels(&[0.33, 0.66]).is_ok());
        assert!(check_levels(&[]).is_err());
        assert!(check_levels(&[0.5, 0.5]).is_err());
        assert!(check_levels(&[0.6, 0.3]).is_err());
        assert!(check_levels(&[0.0, 0.5]).is_err());
        assert!(check_levels(&[0.5, 1.0]).is_err());
        assert!(check_levels(&[f64::NAN]).is_err());
        assert!(check_levels(&[0.1; 8]).is_err());
    }

    #[test]
    fn bands_and_cumulative_cover_as_expected() {
        let b = plan_bands(&[0.3, 0.6], Stack::Bands, false);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0].lo, 0.0);
        assert_eq!(b[1].lo, b[0].hi);
        assert!(b[2].hi.is_infinite());
        // Sin la más clara quedan dos.
        assert_eq!(plan_bands(&[0.3, 0.6], Stack::Bands, true).len(), 2);
        // Acumulado: todas empiezan en 0.
        assert!(
            plan_bands(&[0.3, 0.6], Stack::Cumulative, false)
                .iter()
                .all(|b| b.lo == 0.0)
        );
    }

    #[test]
    fn an_ellipse_polygon_masks_the_expected_area() {
        let poly = ellipse_polygon([50.0, 40.0, 30.0, 20.0]);
        let m = polygon_mask(100, 80, &poly);
        let area = m.iter().filter(|v| **v).count() as f64;
        let exact = std::f64::consts::PI * 30.0 * 20.0;
        assert!((area - exact).abs() / exact < 0.01, "{area} vs {exact}");
        assert!(m[40 * 100 + 50] && !m[0] && !m[40 * 100 + 85]);
        assert!(check_ellipse("e", [1.0, 1.0, 0.0, 3.0]).is_err());
        assert!(check_ellipse("e", [1.0, f64::NAN, 2.0, 3.0]).is_err());
        assert!(check_ellipse("e", [1.0, 1.0, 2.0, 3.0]).is_ok());
    }

    #[test]
    fn square_polygon_masks_its_inside() {
        let m = polygon_mask(10, 10, &[[2.0, 2.0], [6.0, 2.0], [6.0, 6.0], [2.0, 6.0]]);
        assert_eq!(m.iter().filter(|v| **v).count(), 16);
        assert!(m[2 * 10 + 2] && m[5 * 10 + 5]);
        assert!(!m[6 * 10 + 6] && !m[0]);
    }
}
