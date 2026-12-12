//! Análisis de una imagen para decidir cómo llevarla a una pieza (`tlaku_inspect_image`).
//!
//! Todo es función pura sobre una imagen ya decodificada: histograma de luminancia, umbral de Otsu
//! (estable: con un histograma de dos picos limpios cae a la mitad del hueco), número aproximado de
//! colores, transparencia y una clasificación orientativa (silueta para cortar, dibujo de línea,
//! foto para grabar). La luminancia es la del calcador (`tlaku-trace`): Rec. 601 con el alfa
//! compuesto sobre blanco; así el umbral que se sugiere aquí es el que se le pasa a
//! `tlaku_trace_image`.

use image::{DynamicImage, RgbaImage};
use tlaku_raster::Luma;
use tlaku_raster::gray::from_dynamic;

/// Lado mayor (px) de la copia sobre la que se mide.
pub const ANALYSIS_MAX_PX: u32 = 768;
/// Lado mayor (px) de la miniatura opcional.
pub const THUMBNAIL_PX: u32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Una forma llena sobre un fondo liso: se calca para cortar.
    Silhouette,
    /// Trazos delgados: se calca para grabar (cortarlos rara vez sirve).
    LineArt,
    /// Tonos continuos: se graba como imagen raster, no se calca.
    Photo,
    /// Casi dos tonos pero con muchos grises: se puede calcar, con cuidado.
    Mixed,
    /// Sin contraste.
    Blank,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Silhouette => "silhouette",
            Kind::LineArt => "line_art",
            Kind::Photo => "photo",
            Kind::Mixed => "mixed",
            Kind::Blank => "blank",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Analysis {
    pub has_alpha: bool,
    /// Fracción de píxeles casi transparentes (alfa < 128).
    pub transparent_fraction: f64,
    /// Luminancia media 0..1 (alfa sobre blanco).
    pub mean_luma: f64,
    /// Fracción de píxeles en cada octavo de luminancia, de oscuro a claro.
    pub histogram: [f64; 8],
    /// Umbral 0..1 listo para `tlaku_trace_image`.
    pub threshold: f64,
    /// 0..1: qué tan separados están los dos grupos de tonos (1 = blanco y negro puros).
    pub separation: f64,
    /// Fracción de píxeles con tonos intermedios (0,15 a 0,85).
    pub mid_fraction: f64,
    /// El fondo (el borde de la imagen) es oscuro: lo que se calca es lo claro.
    pub invert: bool,
    pub approx_colors: usize,
    /// Los colores que más pesan: `(#rrggbb, fracción)`.
    pub dominant_colors: Vec<(String, f64)>,
    /// Fracción de la imagen que es "tinta" con el umbral y la inversión sugeridos.
    pub ink_fraction: f64,
    /// Manchas de tinta separadas y no diminutas.
    pub components: usize,
    /// Grosor medio de la tinta como fracción del lado mayor.
    pub stroke_ratio: f64,
    /// Grosor típico del trazo en píxeles de la imagen que se analizó (la que recibe `analyze`),
    /// medido con la transformada de distancia; 0 si no hay tinta.
    pub stroke_width_px: f64,
    /// Es arte de líneas de grosor parejo: conviene calcar con `mode: "centerline"`.
    pub centerline: bool,
    /// Contenido claro sobre transparente: compuesto sobre blanco casi no se ve.
    pub light_on_transparent: bool,
    pub kind: Kind,
    /// `high`, `medium` o `low`.
    pub confidence: &'static str,
    pub reason: String,
}

/// Luminancia 0..255 por píxel (alfa sobre blanco), igual que el calcador.
fn lum_u8(g: &tlaku_raster::GrayF32) -> Vec<u8> {
    g.data
        .iter()
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

/// Umbral de Otsu sobre un histograma de 256 niveles. Devuelve `(t, separación)`: son "oscuros" los
/// niveles `<= t`. Si varios niveles empatan (un histograma de dos picos limpios deja todo el hueco
/// con la misma varianza), toma el del medio del hueco.
pub fn otsu(hist: &[u64; 256]) -> (f64, f64) {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return (127.0, 0.0);
    }
    let n = total as f64;
    let sum_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, c)| i as f64 * *c as f64)
        .sum();
    let mean_all = sum_all / n;
    let var_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, c)| (i as f64 - mean_all).powi(2) * *c as f64)
        .sum::<f64>()
        / n;
    let (mut w0, mut sum0) = (0.0_f64, 0.0_f64);
    let mut best = -1.0_f64;
    let mut sigma = Vec::with_capacity(256);
    for (i, c) in hist.iter().enumerate() {
        w0 += *c as f64;
        sum0 += i as f64 * *c as f64;
        let w1 = n - w0;
        let s = if w0 > 0.0 && w1 > 0.0 {
            let (m0, m1) = (sum0 / w0, (sum_all - sum0) / w1);
            w0 * w1 * (m0 - m1).powi(2) / (n * n)
        } else {
            0.0
        };
        best = best.max(s);
        sigma.push(s);
    }
    if best <= 0.0 {
        return (127.0, 0.0);
    }
    let tied: Vec<usize> = sigma
        .iter()
        .enumerate()
        .filter(|(_, s)| **s >= best * (1.0 - 1e-9))
        .map(|(i, _)| i)
        .collect();
    let t = (tied[0] + tied[tied.len() - 1]) as f64 / 2.0;
    (t, if var_all > 0.0 { best / var_all } else { 0.0 })
}

/// Manchas de tinta (vecindad en cruz) con al menos `min_area` píxeles, y los píxeles de borde
/// (tinta con algún vecino que no lo es, sin contar el borde de la imagen).
fn ink_stats(ink: &[bool], w: usize, h: usize, min_area: usize) -> (usize, usize) {
    let mut seen = vec![false; ink.len()];
    let mut stack = Vec::new();
    let mut components = 0;
    for start in 0..ink.len() {
        if seen[start] || !ink[start] {
            continue;
        }
        let mut area = 0usize;
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            area += 1;
            let (x, y) = (i % w, i / w);
            let mut visit = |n: usize| {
                if ink[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if area >= min_area {
            components += 1;
        }
    }
    let mut edge = 0usize;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !ink[i] {
                continue;
            }
            let open = (x > 0 && !ink[i - 1])
                || (x + 1 < w && !ink[i + 1])
                || (y > 0 && !ink[i - w])
                || (y + 1 < h && !ink[i + w]);
            if open {
                edge += 1;
            }
        }
    }
    (components, edge)
}

/// Copia reducida (lado mayor `ANALYSIS_MAX_PX`) de la imagen.
pub fn downscale(img: &DynamicImage, max_px: u32) -> DynamicImage {
    if img.width().max(img.height()) <= max_px {
        img.clone()
    } else {
        img.resize(max_px, max_px, image::imageops::FilterType::Triangle)
    }
}

/// Mide una imagen. `img` es la imagen completa (se reduce aquí).
pub fn analyze(img: &DynamicImage) -> Analysis {
    let small = downscale(img, ANALYSIS_MAX_PX);
    let (w, h) = (small.width() as usize, small.height() as usize);
    let n = (w * h).max(1);
    let rgba: RgbaImage = small.to_rgba8();
    let gray = from_dynamic(&small, Luma::Rec601);
    let lum = lum_u8(&gray);

    // Transparencia y colores (solo de lo que se ve).
    let mut transparent = 0usize;
    let mut color_bins: std::collections::HashMap<u16, usize> = std::collections::HashMap::new();
    let mut opaque = 0usize;
    let mut opaque_lum_sum = 0.0_f64;
    for (p, l) in rgba.pixels().zip(&lum) {
        let [r, g, b, a] = p.0;
        if a < 128 {
            transparent += 1;
            continue;
        }
        opaque += 1;
        opaque_lum_sum += f64::from(*l) / 255.0;
        let key = (u16::from(r >> 4) << 8) | (u16::from(g >> 4) << 4) | u16::from(b >> 4);
        *color_bins.entry(key).or_default() += 1;
    }
    let transparent_fraction = transparent as f64 / n as f64;
    // Transparencia de verdad: un PNG con canal alfa pero todo opaco no cuenta.
    let has_alpha = img.color().has_alpha() && rgba.pixels().any(|p| p.0[3] < 255);
    let light_on_transparent = has_alpha
        && transparent_fraction > 0.1
        && opaque > 0
        && opaque_lum_sum / opaque as f64 > 0.85;
    let min_share = (opaque as f64 * 0.001).ceil().max(1.0) as usize;
    let approx_colors = color_bins.values().filter(|c| **c >= min_share).count();
    let palette_90 = palette_cover(color_bins.values().copied(), transparent, n);
    let flat_fraction = flat_fraction(&rgba, w, h);
    let mut dom: Vec<(u16, usize)> = color_bins.into_iter().collect();
    dom.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let dominant_colors = dom
        .iter()
        .take(4)
        .map(|(k, c)| {
            // Centro del cubo de 16 niveles.
            let ch = |v: u16| (v * 16 + 8).min(255) as u8;
            (
                format!(
                    "#{:02x}{:02x}{:02x}",
                    ch(k >> 8),
                    ch((k >> 4) & 15),
                    ch(k & 15)
                ),
                round3(*c as f64 / opaque.max(1) as f64),
            )
        })
        .collect();

    // Histograma, Otsu y fracciones.
    let mut hist = [0u64; 256];
    for l in &lum {
        hist[*l as usize] += 1;
    }
    let mut octave = [0.0_f64; 8];
    for (i, c) in hist.iter().enumerate() {
        octave[i / 32] += *c as f64 / n as f64;
    }
    let mean_luma = lum.iter().map(|l| f64::from(*l)).sum::<f64>() / n as f64 / 255.0;
    let (t, separation) = otsu(&hist);
    let threshold = ((t + 1.0) / 255.0).clamp(0.0, 1.0);
    let dark_fraction = lum.iter().filter(|l| f64::from(**l) <= t).count() as f64 / n as f64;
    let mid = lum
        .iter()
        .filter(|l| (0.15..=0.85).contains(&(f64::from(**l) / 255.0)))
        .count();
    let mid_fraction = mid as f64 / n as f64;
    // Fondo claro: la parte de la imagen que es casi blanca (lámina, hoja escaneada).
    let light_fraction = lum.iter().filter(|l| **l >= 230).count() as f64 / n as f64;

    // ¿El fondo es oscuro? Se mira el borde: una silueta negra que ocupa casi todo el cuadro no es
    // un fondo oscuro.
    let mut border = 0usize;
    let mut border_dark = 0usize;
    for y in 0..h {
        for x in 0..w {
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                border += 1;
                if f64::from(lum[y * w + x]) <= t {
                    border_dark += 1;
                }
            }
        }
    }
    // Hace falta además que lo oscuro sea una parte apreciable: un marco o una rejilla de líneas
    // negras que tocan el borde no son un fondo oscuro.
    let invert = border > 0 && border_dark * 10 > border * 7 && dark_fraction > 0.2;

    // Tinta con ese umbral y esa inversión.
    let ink: Vec<bool> = lum.iter().map(|l| (f64::from(*l) <= t) != invert).collect();
    let ink_area = ink.iter().filter(|b| **b).count();
    let ink_fraction = ink_area as f64 / n as f64;
    let min_area = (n / 5000).max(4);
    let (components, edge) = ink_stats(&ink, w, h, min_area);
    let stroke_ratio = if edge > 0 {
        (2.0 * ink_area as f64 / edge as f64) / w.max(h) as f64
    } else {
        0.0
    };

    let line = stroke_profile(&ink, w, h);

    let contrast = {
        let (mut s0, mut c0, mut s1, mut c1) = (0.0, 0.0, 0.0, 0.0);
        for (i, c) in hist.iter().enumerate() {
            if (i as f64) <= t {
                s0 += i as f64 * *c as f64;
                c0 += *c as f64;
            } else {
                s1 += i as f64 * *c as f64;
                c1 += *c as f64;
            }
        }
        if c0 > 0.0 && c1 > 0.0 {
            (s1 / c1 - s0 / c0) / 255.0
        } else {
            0.0
        }
    };

    let (kind, confidence, reason) = classify(&Measures {
        contrast,
        separation,
        mid_fraction,
        light_fraction,
        approx_colors,
        palette_90,
        flat_fraction,
        ink_fraction,
        components,
        stroke_ratio,
        light_on_transparent,
    });
    // Solo un dibujo de dos tonos (o casi) puede ser arte de líneas: una foto, una silueta o una
    // imagen vacía nunca llevan línea central.
    let centerline = matches!(kind, Kind::LineArt | Kind::Mixed)
        && line.suits_centerline(w.max(h), ink_fraction);
    // Grosor en píxeles de la imagen que recibió `analyze` (no de la copia reducida).
    let scale = f64::from(img.width().max(img.height())) / w.max(h) as f64;

    Analysis {
        has_alpha,
        transparent_fraction: round3(transparent_fraction),
        mean_luma: round3(mean_luma),
        histogram: octave.map(round3),
        threshold: round3(threshold),
        separation: round3(separation),
        mid_fraction: round3(mid_fraction),
        invert,
        approx_colors,
        dominant_colors,
        ink_fraction: round3(ink_fraction),
        components,
        stroke_ratio: round3(stroke_ratio),
        stroke_width_px: round3(line.width_px * scale),
        centerline,
        light_on_transparent,
        kind,
        confidence,
        reason,
    }
}

/// Grosor de los trazos de una máscara de tinta, medido con una transformada de distancia.
///
/// Criterio para sugerir la línea central (`suits_centerline`): un dibujo de líneas tiene
/// trazos delgados de grosor más o menos parejo, y eso se ve en la distancia de cada píxel de
/// tinta al fondo más cercano. En el eje de un trazo esa distancia es la mitad de su grosor, así
/// que la mediana de la distancia sobre los píxeles "cresta" (máximos locales, el eje) da el
/// grosor típico. Se sugiere la línea central si, a la vez:
///  1. el grosor típico es de hasta el 2 % del lado mayor (trazos delgados);
///  2. el grosor casi no varía: el percentil 90 de las crestas no pasa del doble de la mediana
///     (una firma o un boceto con trazos de grosor parejo; un logotipo con trazos y bloques no);
///  3. casi no hay zonas rellenas: menos del 10 % de la tinta queda a más de 1,5 veces la
///     semianchura típica del fondo (un círculo lleno, una silueta o un rótulo en negrita no pasan);
///  4. la tinta cubre poco de la imagen (hasta el 25 %).
struct StrokeProfile {
    /// Grosor típico en píxeles de la copia analizada (0 sin tinta).
    width_px: f64,
    /// Percentil 90 de la semianchura en las crestas, en píxeles.
    p90_half: f64,
    /// Fracción de la tinta lejos del fondo (zonas rellenas).
    fat_fraction: f64,
    ridges: usize,
}

impl StrokeProfile {
    fn suits_centerline(&self, long_side: usize, ink_fraction: f64) -> bool {
        // Un trazo de menos de un píxel de eje ya no tiene "centro" que medir: hace falta un
        // mínimo de crestas para fiarse de la mediana.
        if self.ridges < 20 || self.width_px <= 0.0 {
            return false;
        }
        let half = self.width_px / 2.0;
        self.width_px <= 0.02 * long_side as f64
            && self.p90_half <= 2.0 * half + 0.5
            && self.fat_fraction < 0.10
            && ink_fraction <= 0.25
    }
}

/// Distancia (en píxeles, chaflán 3-4) de cada píxel de tinta al píxel de fondo más cercano; el
/// exterior de la imagen no cuenta como fondo.
fn distance_to_background(ink: &[bool], w: usize, h: usize) -> Vec<f32> {
    const INF: u32 = u32::MAX / 4;
    let mut d: Vec<u32> = ink.iter().map(|&b| if b { INF } else { 0 }).collect();
    let at = |d: &[u32], x: isize, y: isize| -> u32 {
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            INF
        } else {
            d[y as usize * w + x as usize]
        }
    };
    // Pasada hacia delante y hacia atrás con la máscara 3-4.
    for y in 0..h as isize {
        for x in 0..w as isize {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let m = (at(&d, x - 1, y) + 3)
                .min(at(&d, x, y - 1) + 3)
                .min(at(&d, x - 1, y - 1) + 4)
                .min(at(&d, x + 1, y - 1) + 4);
            d[i] = d[i].min(m);
        }
    }
    for y in (0..h as isize).rev() {
        for x in (0..w as isize).rev() {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let m = (at(&d, x + 1, y) + 3)
                .min(at(&d, x, y + 1) + 3)
                .min(at(&d, x + 1, y + 1) + 4)
                .min(at(&d, x - 1, y + 1) + 4);
            d[i] = d[i].min(m);
        }
    }
    // Si no hay nada de fondo, la distancia no significa nada: se deja en 0.
    d.iter()
        .map(|&v| if v >= INF { 0.0 } else { v as f32 / 3.0 })
        .collect()
}

fn stroke_profile(ink: &[bool], w: usize, h: usize) -> StrokeProfile {
    let dist = distance_to_background(ink, w, h);
    let mut ridge_half: Vec<f32> = Vec::new();
    let mut ink_dist: Vec<f32> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let v = dist[i];
            if !ink[i] || v <= 0.0 {
                continue;
            }
            ink_dist.push(v);
            // Cresta: ningún vecino (8) está más lejos del fondo.
            let mut is_ridge = true;
            'n: for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if (dx, dy) == (0, 0)
                        || nx < 0
                        || ny < 0
                        || nx >= w as isize
                        || ny >= h as isize
                    {
                        continue;
                    }
                    if dist[ny as usize * w + nx as usize] > v + 1e-3 {
                        is_ridge = false;
                        break 'n;
                    }
                }
            }
            if is_ridge {
                ridge_half.push(v);
            }
        }
    }
    if ridge_half.is_empty() {
        return StrokeProfile {
            width_px: 0.0,
            p90_half: 0.0,
            fat_fraction: 0.0,
            ridges: 0,
        };
    }
    ridge_half.sort_by(f32::total_cmp);
    let median = f64::from(ridge_half[ridge_half.len() / 2]);
    let p90 = f64::from(ridge_half[(ridge_half.len() * 9 / 10).min(ridge_half.len() - 1)]);
    let far = 1.5 * median + 1.0;
    let fat = ink_dist.iter().filter(|v| f64::from(**v) > far).count();
    StrokeProfile {
        // Un trazo de ancho W tiene distancia W/2 en el eje (píxeles pares) o (W+1)/2 (impares):
        // 2 x distancia queda a lo sumo un píxel por encima del grosor real.
        width_px: 2.0 * median,
        p90_half: p90,
        fat_fraction: fat as f64 / ink_dist.len() as f64,
        ridges: ridge_half.len(),
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Hasta cuántos colores pueden cubrir el 90 % de la imagen para que cuente como de colores planos.
const FLAT_PALETTE_MAX: usize = 8;
/// Fracción mínima de píxeles planos para que cuente como de zonas lisas.
const FLAT_FRACTION_MIN: f64 = 0.85;

struct Measures {
    contrast: f64,
    separation: f64,
    mid_fraction: f64,
    /// Parte de la imagen casi blanca.
    light_fraction: f64,
    approx_colors: usize,
    /// Cuántos colores (de 16 niveles por canal) hacen falta para cubrir el 90 % de los píxeles.
    palette_90: usize,
    /// Fracción de píxeles cuyo vecino de la derecha y el de abajo casi no cambian de color.
    flat_fraction: f64,
    ink_fraction: f64,
    components: usize,
    stroke_ratio: f64,
    light_on_transparent: bool,
}

/// Cuántos colores distintos bastan para el 90 % de los píxeles (lo transparente cuenta como un
/// color más): un escudo o un logotipo de pocos colores planos necesita pocos; un degradado, una
/// foto o el ruido necesitan muchos.
fn palette_cover(bins: impl Iterator<Item = usize>, transparent: usize, total: usize) -> usize {
    let mut counts: Vec<usize> = bins.collect();
    if transparent > 0 {
        counts.push(transparent);
    }
    counts.sort_unstable_by(|a, b| b.cmp(a));
    let need = (total as f64 * 0.9).ceil() as usize;
    let (mut acc, mut k) = (0usize, 0usize);
    for c in counts {
        acc += c;
        k += 1;
        if acc >= need {
            break;
        }
    }
    k
}

/// Fracción de píxeles "planos": ni su vecino de la derecha ni el de abajo difieren más de
/// `FLAT_STEP` en ningún canal (dos píxeles casi transparentes cuentan como iguales). Los bordes
/// suavizados de un emblema son una fracción pequeña; el ruido casi no tiene píxeles planos.
fn flat_fraction(rgba: &RgbaImage, w: usize, h: usize) -> f64 {
    const FLAT_STEP: i32 = 10;
    let raw = rgba.as_raw();
    let px = |x: usize, y: usize| &raw[(y * w + x) * 4..(y * w + x) * 4 + 4];
    let same = |a: &[u8], b: &[u8]| {
        if a[3] < 128 && b[3] < 128 {
            return true;
        }
        a.iter()
            .zip(b)
            .all(|(p, q)| (i32::from(*p) - i32::from(*q)).abs() <= FLAT_STEP)
    };
    let mut flat = 0usize;
    for y in 0..h {
        for x in 0..w {
            let p = px(x, y);
            let right = x + 1 >= w || same(p, px(x + 1, y));
            let down = y + 1 >= h || same(p, px(x, y + 1));
            if right && down {
                flat += 1;
            }
        }
    }
    flat as f64 / (w * h).max(1) as f64
}

fn classify(m: &Measures) -> (Kind, &'static str, String) {
    if m.contrast < 0.08 || m.ink_fraction < 0.0005 || m.ink_fraction > 0.9995 {
        let extra = if m.light_on_transparent {
            " The artwork is light on a transparent background, which counts as white: recolor it dark first."
        } else {
            ""
        };
        return (
            Kind::Blank,
            "high",
            format!(
                "The image has almost no contrast (difference between the two tone groups {:.2}).{extra}",
                m.contrast
            ),
        );
    }
    if m.components > 300 {
        return (
            Kind::Photo,
            "medium",
            format!(
                "{} separate specks at the suggested threshold: it looks like a halftone or dithered picture, so engrave it as a raster instead of tracing it.",
                m.components
            ),
        );
    }
    // Una ilustración a color sobre fondo claro (una lámina) tiene muchos tonos medios, pero son
    // colores planos con un fondo bien separado: no es una foto de tonos continuos.
    if (0.30..=0.45).contains(&m.mid_fraction)
        && m.separation >= 0.85
        && m.light_fraction >= 0.5
        && m.approx_colors < 40
    {
        return (
            Kind::Mixed,
            "low",
            format!(
                "A toned or colored illustration on a light background ({:.0}% of the image is near white, about {} colors). \
                 The suggested threshold separates the whole artwork from the background; to keep its inner tones trace by \
                 tones with levels (for example [0.35, 0.6]), or engrave it as a raster to keep the shading.",
                m.light_fraction * 100.0,
                m.approx_colors
            ),
        );
    }
    // Pocos colores planos (un escudo, un emblema, un logotipo a color): los grises intermedios
    // vienen de colores claros y de bordes suavizados, no de tonos continuos. No es una foto.
    if m.palette_90 <= FLAT_PALETTE_MAX
        && m.flat_fraction >= FLAT_FRACTION_MIN
        && (m.mid_fraction > 0.15 || m.separation < 0.75)
    {
        return (
            Kind::Mixed,
            "medium",
            format!(
                "Flat-color artwork: about {} colors cover 90% of the pixels and {:.0}% of the image is smooth areas (a crest, emblem or color logo), not a photo. \
                 To cut or engrave it in tones trace with levels (for example [0.35, 0.6]); one single threshold merges the colors. \
                 For one color at a time trace a region_px or region_polygon_px of each.",
                m.palette_90,
                m.flat_fraction * 100.0
            ),
        );
    }
    if m.mid_fraction > 0.30 || m.separation < 0.55 {
        let high = m.mid_fraction > 0.45 || m.approx_colors >= 40;
        return (
            Kind::Photo,
            if high { "high" } else { "medium" },
            format!(
                "{:.0}% of the pixels are mid-tones and about {} colors: continuous tones, best engraved as a raster image.",
                m.mid_fraction * 100.0,
                m.approx_colors
            ),
        );
    }
    if m.mid_fraction > 0.15 || m.separation < 0.75 {
        return (
            Kind::Mixed,
            "low",
            format!(
                "Mostly two tones but {:.0}% mid-tones (soft edges or a gradient). Tracing works if the soft part is not important; otherwise engrave it as a raster.",
                m.mid_fraction * 100.0
            ),
        );
    }
    if m.stroke_ratio < 0.015 {
        (
            Kind::LineArt,
            if m.stroke_ratio < 0.01 {
                "high"
            } else {
                "medium"
            },
            format!(
                "Two clean tones and thin strokes (about {:.1}% of the long side): a line drawing. Trace it to engrave the strokes; cutting them needs strokes wider than the material allows.",
                m.stroke_ratio * 100.0
            ),
        )
    } else {
        let many = if m.components > 6 {
            format!(
                " It has {} separate shapes: trace all of them, or one at a time with region_px.",
                m.components
            )
        } else {
            String::new()
        };
        (
            Kind::Silhouette,
            "high",
            format!(
                "Two clean tones and a solid shape covering {:.0}% of the picture: a silhouette, good to trace into a cut outline.{many}",
                m.ink_fraction * 100.0
            ),
        )
    }
}

/// PNG de la miniatura (lado mayor `THUMBNAIL_PX`).
pub fn thumbnail_png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let small = downscale(img, THUMBNAIL_PX);
    let mut out = std::io::Cursor::new(Vec::new());
    small
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("PNG encoding failed: {e}"))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn img_of(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(w, h, |x, y| Rgba(f(x, y))))
    }

    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    fn disc(x: u32, y: u32, size: u32, r: f64) -> bool {
        let c = f64::from(size) / 2.0;
        (f64::from(x) - c).hypot(f64::from(y) - c) < r
    }

    #[test]
    fn otsu_of_a_clean_two_peak_histogram_sits_in_the_middle_of_the_gap() {
        let mut hist = [0u64; 256];
        hist[10] = 500;
        hist[200] = 500;
        let (t, sep) = otsu(&hist);
        assert!((t - 104.5).abs() < 1.0, "{t}");
        assert!(sep > 0.99);
        // Estable: cambiar las proporciones no la mueve fuera del hueco.
        hist[10] = 900;
        let (t2, _) = otsu(&hist);
        assert!((10.0..200.0).contains(&t2));
    }

    #[test]
    fn suggested_threshold_is_stable_under_small_noise() {
        // Un círculo negro sobre blanco, con un ruido de unos pocos niveles.
        let clean = img_of(
            200,
            200,
            |x, y| if disc(x, y, 200, 70.0) { BLACK } else { WHITE },
        );
        let noisy = img_of(200, 200, |x, y| {
            let n = ((x * 7 + y * 13) % 9) as u8;
            if disc(x, y, 200, 70.0) {
                [n, n, n, 255]
            } else {
                [255 - n, 255 - n, 255 - n, 255]
            }
        });
        let (a, b) = (analyze(&clean), analyze(&noisy));
        assert!((a.threshold - 0.5).abs() < 0.1, "{}", a.threshold);
        assert!(
            (a.threshold - b.threshold).abs() < 0.05,
            "{} vs {}",
            a.threshold,
            b.threshold
        );
        assert!(!a.invert);
    }

    #[test]
    fn a_solid_disc_is_a_silhouette_with_one_shape() {
        let a = analyze(&img_of(300, 300, |x, y| {
            if disc(x, y, 300, 110.0) { BLACK } else { WHITE }
        }));
        assert_eq!(a.kind, Kind::Silhouette, "{}", a.reason);
        assert_eq!(a.components, 1);
        assert!(a.approx_colors <= 4, "{}", a.approx_colors);
        assert!(!a.has_alpha || a.transparent_fraction == 0.0);
    }

    #[test]
    fn thin_strokes_are_line_art() {
        // Una rejilla de líneas de 3 px sobre 400.
        let a = analyze(&img_of(400, 400, |x, y| {
            if x % 80 < 3 || y % 80 < 3 {
                BLACK
            } else {
                WHITE
            }
        }));
        assert_eq!(a.kind, Kind::LineArt, "{}", a.reason);
    }

    #[test]
    fn a_smooth_gradient_is_a_photo() {
        let a = analyze(&img_of(256, 256, |x, y| {
            let v = ((x + y) / 2) as u8;
            [x as u8, y as u8, v, 255]
        }));
        assert_eq!(a.kind, Kind::Photo, "{}", a.reason);
        assert!(a.approx_colors > 20);
    }

    #[test]
    fn a_light_shape_on_a_dark_background_asks_for_invert() {
        let a = analyze(&img_of(200, 200, |x, y| {
            if disc(x, y, 200, 60.0) { WHITE } else { BLACK }
        }));
        assert!(a.invert);
        assert_eq!(a.kind, Kind::Silhouette);
    }

    #[test]
    fn a_black_shape_filling_the_frame_is_not_a_dark_background() {
        // Cuadrado negro que ocupa el 80 % del cuadro: el borde es blanco.
        let a = analyze(&img_of(200, 200, |x, y| {
            if (20..180).contains(&x) && (20..180).contains(&y) {
                BLACK
            } else {
                WHITE
            }
        }));
        assert!(!a.invert);
    }

    #[test]
    fn transparency_is_detected() {
        let a = analyze(&img_of(100, 100, |x, y| {
            if disc(x, y, 100, 30.0) {
                [0, 0, 0, 255]
            } else {
                [0, 0, 0, 0]
            }
        }));
        assert!(a.has_alpha);
        assert!(a.transparent_fraction > 0.6, "{}", a.transparent_fraction);
        assert_eq!(a.kind, Kind::Silhouette);
        // Claro sobre transparente: casi no se ve.
        let b = analyze(&img_of(100, 100, |x, y| {
            if disc(x, y, 100, 30.0) {
                WHITE
            } else {
                [255, 255, 255, 0]
            }
        }));
        assert!(b.light_on_transparent);
        assert_eq!(b.kind, Kind::Blank);
    }

    #[test]
    fn a_flat_image_is_blank() {
        let a = analyze(&img_of(50, 50, |_, _| [200, 200, 200, 255]));
        assert_eq!(a.kind, Kind::Blank);
    }

    /// Lámina ilustrada a color sobre fondo blanco: manchas de color medio con contorno oscuro fino.
    fn plate(x: u32, y: u32) -> [u8; 4] {
        const COLORS: [[u8; 3]; 5] = [
            [196, 120, 90],
            [90, 150, 170],
            [210, 180, 90],
            [140, 110, 160],
            [120, 170, 110],
        ];
        for i in 0..12u32 {
            let (cx, cy) = (
                60.0 + f64::from(i % 4) * 90.0,
                60.0 + f64::from(i / 4) * 120.0,
            );
            let d = (f64::from(x) - cx).hypot(f64::from(y) - cy);
            if d < 40.0 {
                if d > 38.0 {
                    return [30, 30, 30, 255];
                }
                // Sombreado suave dentro del color.
                let k = 0.8 + 0.2 * (d / 40.0);
                let c = COLORS[(i % 5) as usize].map(|v| (f64::from(v) * k) as u8);
                return [c[0], c[1], c[2], 255];
            }
        }
        WHITE
    }

    #[test]
    fn a_colored_plate_on_white_is_not_called_a_photo() {
        let a = analyze(&img_of(400, 400, plate));
        assert_eq!(a.kind, Kind::Mixed, "{}", a.reason);
        assert!(a.reason.contains("levels"), "{}", a.reason);
        assert!(!a.invert);
        // Con una foto de verdad (tonos continuos por toda la imagen) sigue siendo foto.
        let photo = analyze(&img_of(256, 256, |x, y| {
            let v = (((x + y) / 2) as u8).min(200);
            [v, v / 2 + 30, 255 - v, 255]
        }));
        assert_eq!(photo.kind, Kind::Photo, "{}", photo.reason);
    }

    /// Mezcla `a` y `b` con `t` entre 0 y 1.
    fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 4] {
        let c = |i: usize| (f64::from(a[i]) * (1.0 - t) + f64::from(b[i]) * t).round() as u8;
        [c(0), c(1), c(2), 255]
    }

    /// Emblema plano: un campo azul y cinco colores lisos en círculos concéntricos, con los
    /// bordes suavizados (mezcla en 2 px), como un escudo reducido.
    fn emblem(x: u32, y: u32) -> [u8; 4] {
        // El campo llena el cuadro: sin fondo blanco, como un escudo recortado.
        const FIELD: [u8; 3] = [30, 60, 160];
        const RINGS: [(f64, [u8; 3]); 5] = [
            (170.0, [200, 30, 40]),
            (130.0, [240, 240, 235]),
            (95.0, [30, 60, 160]),
            (60.0, [235, 190, 40]),
            (25.0, [40, 40, 40]),
        ];
        let d = (f64::from(x) - 200.0).hypot(f64::from(y) - 200.0);
        let mut color = FIELD;
        for (r, c) in RINGS {
            // 0 fuera del anillo, 1 dentro, con 2 px de transición.
            let t = ((r + 1.0 - d) / 2.0).clamp(0.0, 1.0);
            if t > 0.0 {
                color = {
                    let m = mix(color, c, t);
                    [m[0], m[1], m[2]]
                };
            }
        }
        [color[0], color[1], color[2], 255]
    }

    #[test]
    fn a_flat_color_emblem_is_not_called_a_photo() {
        let a = analyze(&img_of(400, 400, emblem));
        assert_ne!(a.kind, Kind::Photo, "{}", a.reason);
        assert_eq!(a.kind, Kind::Mixed, "{}", a.reason);
        assert!(a.reason.contains("Flat-color"), "{}", a.reason);
        assert!(a.reason.contains("levels"), "{}", a.reason);
    }

    #[test]
    fn gradients_and_noise_are_still_photos() {
        let gradient = analyze(&img_of(300, 300, |x, y| {
            let v = (f64::from(x + y) / 600.0 * 255.0) as u8;
            [v, v, v, 255]
        }));
        assert_eq!(gradient.kind, Kind::Photo, "{}", gradient.reason);
        // Ruido: cada píxel con un color casi al azar (hash entero).
        let noise = analyze(&img_of(300, 300, |x, y| {
            let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
            h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
            h ^= h >> 16;
            [h as u8, (h >> 8) as u8, (h >> 16) as u8, 255]
        }));
        assert_eq!(noise.kind, Kind::Photo, "{}", noise.reason);
    }

    /// Línea de `thick` px entre dos puntos (para dibujos de líneas sintéticos).
    fn near_segment(x: u32, y: u32, a: (f64, f64), b: (f64, f64), thick: f64) -> bool {
        let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (px - (a.0 + t * dx)).hypot(py - (a.1 + t * dy)) <= thick / 2.0
    }

    #[test]
    fn a_two_pixel_line_drawing_suggests_centerline() {
        // Una estrella y una onda dibujadas con trazos de 2 px sobre 400 x 400.
        let star = [
            (200.0, 40.0),
            (260.0, 360.0),
            (50.0, 150.0),
            (350.0, 150.0),
            (140.0, 360.0),
            (200.0, 40.0),
        ];
        let a = analyze(&img_of(400, 400, |x, y| {
            let on_star = star.windows(2).any(|s| near_segment(x, y, s[0], s[1], 2.0));
            let wave = (f64::from(x) / 30.0).sin() * 20.0 + 380.0;
            if on_star || (f64::from(y) - wave).abs() < 1.0 {
                BLACK
            } else {
                WHITE
            }
        }));
        assert!(a.centerline, "{a:?}");
        assert!(
            (1.0..=5.0).contains(&a.stroke_width_px),
            "{}",
            a.stroke_width_px
        );
    }

    #[test]
    fn antialiased_pencil_lines_on_a_big_image_suggest_centerline() {
        // Trazo suave de 3 px (bordes con grises) sobre 600 x 600.
        let a = analyze(&img_of(600, 600, |x, y| {
            let d = (f64::from(y) - (300.0 + 80.0 * (f64::from(x) / 90.0).sin())).abs();
            let v = ((d - 1.0) / 1.0).clamp(0.0, 1.0);
            let g = (255.0 * v) as u8;
            [g, g, g, 255]
        }));
        assert!(a.centerline, "{} {:?}", a.reason, a.kind);
    }

    #[test]
    fn solid_shapes_and_gradients_do_not_suggest_centerline() {
        // Círculo relleno.
        let disc_img = analyze(&img_of(300, 300, |x, y| {
            if disc(x, y, 300, 110.0) { BLACK } else { WHITE }
        }));
        assert!(!disc_img.centerline);
        // Logotipo: un anillo grueso, un bloque y un triángulo lleno.
        let logo = analyze(&img_of(400, 400, |x, y| {
            let ring = {
                let d = (f64::from(x) - 120.0).hypot(f64::from(y) - 120.0);
                (50.0..90.0).contains(&d)
            };
            let block = (230..360).contains(&x) && (60..180).contains(&y);
            let tri =
                y > 250 && y < 370 && x > 60 && f64::from(x) < 60.0 + f64::from(y - 250) * 2.0;
            if ring || block || tri { BLACK } else { WHITE }
        }));
        assert!(!logo.centerline, "{:?}", logo.reason);
        // Degradado.
        let grad = analyze(&img_of(256, 256, |x, y| {
            let v = ((x + y) / 2) as u8;
            [x as u8, y as u8, v, 255]
        }));
        assert!(!grad.centerline);
        // Líneas finas más un bloque relleno: el bloque basta para no sugerirla.
        let mixed = analyze(&img_of(400, 400, |x, y| {
            let block = (40..200).contains(&x) && (40..200).contains(&y);
            if block || x % 60 < 2 || y % 60 < 2 {
                BLACK
            } else {
                WHITE
            }
        }));
        assert!(!mixed.centerline, "{}", mixed.reason);
        // Trazos gruesos (un rótulo en negrita de 30 px sobre 400).
        let bold = analyze(&img_of(400, 400, |x, y| {
            if near_segment(x, y, (40.0, 100.0), (360.0, 300.0), 30.0) {
                BLACK
            } else {
                WHITE
            }
        }));
        assert!(!bold.centerline);
    }
}
