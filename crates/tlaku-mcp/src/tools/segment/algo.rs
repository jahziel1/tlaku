//! La lógica pura de `tlaku_segment_image`: color perceptual (Lab), k-means determinista,
//! limpieza de islas (filtro de mayoría y fusión de regiones pequeñas) y estadísticas por grupo.
//! No toca archivos ni el servidor: trabaja con una rejilla de píxeles RGB y un mapa de etiquetas.

/// Una característica por píxel: `[L, a, b, y]` (`y` = posición vertical ya ponderada).
type Feature = [f32; 4];

/// Un píxel RGB de 8 bits.
pub(super) type Rgb = [u8; 3];

/// Semilla fija: la misma imagen y los mismos ajustes dan siempre los mismos grupos.
const SEED: u64 = 0x7A6C_6B75_5E65_6D31;
/// Puntos que usa el k-means para ajustar los centros (luego se asignan todos los píxeles).
const SAMPLE: usize = 200_000;
const MAX_ITERATIONS: usize = 40;
/// Rondas máximas de fusión de regiones pequeñas.
const MERGE_ROUNDS: usize = 12;

struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Número en `[0, 1)`.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lut() -> [f32; 256] {
    let mut l = [0.0; 256];
    for (i, v) in l.iter_mut().enumerate() {
        *v = srgb_to_linear(i as u8);
    }
    l
}

/// sRGB (D65) a CIE Lab.
fn rgb_to_lab(p: Rgb, lut: &[f32; 256]) -> [f32; 3] {
    let (r, g, b) = (
        lut[usize::from(p[0])],
        lut[usize::from(p[1])],
        lut[usize::from(p[2])],
    );
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    let f = |t: f32| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Características de cada píxel. `y_weight` = 1 hace que la altura de la imagen valga lo mismo
/// que todo el rango de luminosidad (100 unidades de Lab).
fn features(pixels: &[Rgb], w: usize, h: usize, y_weight: f64) -> Vec<Feature> {
    let lut = lut();
    let scale = (y_weight * 100.0) as f32 / h.max(1) as f32;
    pixels
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let [l, a, b] = rgb_to_lab(p, &lut);
            [l, a, b, (i / w) as f32 * scale]
        })
        .collect()
}

fn dist2(a: &Feature, b: &Feature) -> f32 {
    let mut d = 0.0;
    for i in 0..4 {
        let t = a[i] - b[i];
        d += t * t;
    }
    d
}

fn nearest(p: &Feature, centers: &[Feature]) -> usize {
    let mut best = 0;
    let mut best_d = f32::MAX;
    for (i, c) in centers.iter().enumerate() {
        let d = dist2(p, c);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}

/// K-means con inicio k-means++ y semilla fija. Devuelve una etiqueta por punto (`< k`). Si la
/// imagen tiene menos colores distintos que `k`, salen menos grupos.
fn kmeans(points: &[Feature], k: usize) -> Vec<u8> {
    let n = points.len();
    let stride = n.div_ceil(SAMPLE).max(1);
    let sample: Vec<Feature> = points.iter().step_by(stride).copied().collect();
    let mut rng = SplitMix(SEED);

    // k-means++: cada centro nuevo se elige con probabilidad proporcional a su distancia².
    let mut centers: Vec<Feature> = vec![sample[(rng.next() % sample.len() as u64) as usize]];
    let mut d2: Vec<f32> = sample.iter().map(|p| dist2(p, &centers[0])).collect();
    while centers.len() < k {
        let total: f64 = d2.iter().map(|&d| f64::from(d)).sum();
        if total <= 1e-9 {
            break;
        }
        let target = rng.unit() * total;
        let mut acc = 0.0;
        let mut pick = sample.len() - 1;
        for (i, &d) in d2.iter().enumerate() {
            acc += f64::from(d);
            if acc >= target && d > 0.0 {
                pick = i;
                break;
            }
        }
        let c = sample[pick];
        for (d, p) in d2.iter_mut().zip(&sample) {
            *d = d.min(dist2(p, &c));
        }
        centers.push(c);
    }

    // Lloyd sobre la muestra.
    let mut labels = vec![u8::MAX; sample.len()];
    for _ in 0..MAX_ITERATIONS {
        let mut changed = 0usize;
        for (l, p) in labels.iter_mut().zip(&sample) {
            let c = nearest(p, &centers) as u8;
            if *l != c {
                *l = c;
                changed += 1;
            }
        }
        let mut sums = vec![[0f64; 4]; centers.len()];
        let mut counts = vec![0usize; centers.len()];
        for (l, p) in labels.iter().zip(&sample) {
            let s = &mut sums[usize::from(*l)];
            for i in 0..4 {
                s[i] += f64::from(p[i]);
            }
            counts[usize::from(*l)] += 1;
        }
        for (i, c) in centers.iter_mut().enumerate() {
            if counts[i] > 0 {
                for j in 0..4 {
                    c[j] = (sums[i][j] / counts[i] as f64) as f32;
                }
            }
        }
        if changed == 0 {
            break;
        }
    }
    points.iter().map(|p| nearest(p, &centers) as u8).collect()
}

/// Filtro de mayoría de radio `r`: cada píxel toma la etiqueta más frecuente de su ventana
/// (la suya si empata). Quita puntos sueltos y alisa los bordes.
fn mode_filter(labels: &[u8], w: usize, h: usize, r: usize, k: usize) -> Vec<u8> {
    if r == 0 {
        return labels.to_vec();
    }
    let mut out = labels.to_vec();
    let mut hist = vec![0u32; k];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r).min(h - 1));
        hist.iter_mut().for_each(|v| *v = 0);
        let add = |hist: &mut [u32], x: usize, up: bool| {
            for yy in y0..=y1 {
                let l = usize::from(labels[yy * w + x]);
                if up {
                    hist[l] += 1;
                } else {
                    hist[l] -= 1;
                }
            }
        };
        for x in 0..=r.min(w - 1) {
            add(&mut hist, x, true);
        }
        for x in 0..w {
            let own = usize::from(labels[y * w + x]);
            let mut best = own;
            for (l, &c) in hist.iter().enumerate() {
                if c > hist[best] {
                    best = l;
                }
            }
            out[y * w + x] = best as u8;
            if x + r + 1 < w {
                add(&mut hist, x + r + 1, true);
            }
            if x >= r {
                add(&mut hist, x - r, false);
            }
        }
    }
    out
}

/// Componentes conexas (4 vecinos) de igual etiqueta. Devuelve el id de componente por píxel y
/// el área de cada una.
fn components(labels: &[u8], w: usize, h: usize) -> (Vec<u32>, Vec<u32>) {
    let mut comp = vec![u32::MAX; labels.len()];
    let mut areas: Vec<u32> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    for start in 0..labels.len() {
        if comp[start] != u32::MAX {
            continue;
        }
        let id = areas.len() as u32;
        let label = labels[start];
        comp[start] = id;
        stack.push(start as u32);
        let mut area = 0u32;
        while let Some(p) = stack.pop() {
            area += 1;
            let p = p as usize;
            let (x, y) = (p % w, p / w);
            let mut visit = |q: usize| {
                if comp[q] == u32::MAX && labels[q] == label {
                    comp[q] = id;
                    stack.push(q as u32);
                }
            };
            if x > 0 {
                visit(p - 1);
            }
            if x + 1 < w {
                visit(p + 1);
            }
            if y > 0 {
                visit(p - w);
            }
            if y + 1 < h {
                visit(p + w);
            }
        }
        areas.push(area);
    }
    (comp, areas)
}

/// Fusiona cada región de menos de `min_area` píxeles con el vecino con el que comparte más
/// borde. Repite hasta que no queden (o se acaben las rondas).
fn merge_small(labels: &mut [u8], w: usize, h: usize, min_area: usize) {
    if min_area <= 1 {
        return;
    }
    for _ in 0..MERGE_ROUNDS {
        let (comp, areas) = components(labels, w, h);
        let mut small: Vec<u32> = (0..areas.len() as u32)
            .filter(|&c| (areas[c as usize] as usize) < min_area)
            .collect();
        if small.is_empty() || small.len() == areas.len() {
            return;
        }
        small.sort_by_key(|&c| (areas[c as usize], c));
        let mut index = vec![usize::MAX; areas.len()];
        for (i, &c) in small.iter().enumerate() {
            index[c as usize] = i;
        }
        let mut members: Vec<Vec<u32>> = vec![Vec::new(); small.len()];
        for (p, &c) in comp.iter().enumerate() {
            let i = index[c as usize];
            if i != usize::MAX {
                members[i].push(p as u32);
            }
        }
        let mut changed = false;
        for pixels in &members {
            let own = labels[pixels[0] as usize];
            let mut border = [0u32; 256];
            for &p in pixels {
                let p = p as usize;
                let (x, y) = (p % w, p / w);
                let mut count = |q: usize| {
                    let l = labels[q];
                    if l != own {
                        border[usize::from(l)] += 1;
                    }
                };
                if x > 0 {
                    count(p - 1);
                }
                if x + 1 < w {
                    count(p + 1);
                }
                if y > 0 {
                    count(p - w);
                }
                if y + 1 < h {
                    count(p + w);
                }
            }
            let mut best: Option<usize> = None;
            for (l, &c) in border.iter().enumerate() {
                if c > 0 && best.is_none_or(|b| c > border[b]) {
                    best = Some(l);
                }
            }
            if let Some(b) = best {
                for &p in pixels {
                    labels[p as usize] = b as u8;
                }
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

/// Un grupo de color ya medido (en la rejilla de análisis).
#[derive(Debug, Clone)]
pub(super) struct Group {
    /// Etiqueta en el mapa antes de renumerar.
    pub label: u8,
    pub pixels: usize,
    /// Color medio sRGB.
    pub color: Rgb,
    /// Caja `[x0, y0, x1, y1]` en la rejilla (x1/y1 excluidos).
    pub bbox: [usize; 4],
    /// Fila media (0 = arriba).
    pub mean_row: f64,
}

#[derive(Clone, Copy)]
struct Acc {
    n: usize,
    sum: [f64; 3],
    bbox: [usize; 4],
    rows: f64,
}

/// Mide los grupos que quedan (con al menos un píxel) y los ordena de arriba abajo por altura
/// media (el 0 es el más alto de la imagen). Reescribe las etiquetas con ese orden.
fn measure_and_renumber(labels: &mut [u8], pixels: &[Rgb], w: usize) -> Vec<Group> {
    let mut acc: Vec<Option<Acc>> = vec![None; 256];
    for (i, &l) in labels.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let e = acc[usize::from(l)].get_or_insert(Acc {
            n: 0,
            sum: [0.0; 3],
            bbox: [x, y, x + 1, y + 1],
            rows: 0.0,
        });
        e.n += 1;
        for (sum, &v) in e.sum.iter_mut().zip(&pixels[i]) {
            *sum += f64::from(v);
        }
        e.bbox = [
            e.bbox[0].min(x),
            e.bbox[1].min(y),
            e.bbox[2].max(x + 1),
            e.bbox[3].max(y + 1),
        ];
        e.rows += y as f64;
    }
    let mut groups: Vec<Group> = acc
        .iter()
        .enumerate()
        .filter_map(|(l, e)| {
            let e = (*e)?;
            let nf = e.n as f64;
            Some(Group {
                label: l as u8,
                pixels: e.n,
                color: [0, 1, 2].map(|c| (e.sum[c] / nf).round() as u8),
                bbox: e.bbox,
                mean_row: e.rows / nf,
            })
        })
        .collect();
    groups.sort_by(|a, b| {
        a.mean_row
            .total_cmp(&b.mean_row)
            .then(a.label.cmp(&b.label))
    });
    let mut map = [0u8; 256];
    for (i, g) in groups.iter().enumerate() {
        map[usize::from(g.label)] = i as u8;
    }
    for l in labels.iter_mut() {
        *l = map[usize::from(*l)];
    }
    groups
}

/// Segmenta una rejilla RGB de `w` x `h`: devuelve las etiquetas (0-based, ya ordenadas de
/// arriba abajo) y los grupos medidos en ese mismo orden.
pub(super) fn segment(
    pixels: &[Rgb],
    w: usize,
    h: usize,
    k: usize,
    y_weight: f64,
    smooth_px: usize,
    min_region_px: usize,
) -> (Vec<u8>, Vec<Group>) {
    let feats = features(pixels, w, h, y_weight);
    let mut labels = kmeans(&feats, k.clamp(1, 255));
    drop(feats);
    let used = usize::from(labels.iter().copied().max().unwrap_or(0)) + 1;
    labels = mode_filter(&labels, w, h, smooth_px, used);
    merge_small(&mut labels, w, h, min_region_px);
    let groups = measure_and_renumber(&mut labels, pixels, w);
    (labels, groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb_grid(w: usize, h: usize, f: impl Fn(usize, usize) -> Rgb) -> Vec<Rgb> {
        (0..w * h).map(|i| f(i % w, i / w)).collect()
    }

    #[test]
    fn lab_of_white_black_and_gray() {
        let l = lut();
        let white = rgb_to_lab([255, 255, 255], &l);
        assert!((white[0] - 100.0).abs() < 0.1 && white[1].abs() < 0.1 && white[2].abs() < 0.1);
        assert!(rgb_to_lab([0, 0, 0], &l)[0].abs() < 0.1);
        let mid = rgb_to_lab([119, 119, 119], &l);
        assert!((mid[0] - 50.0).abs() < 1.0, "{mid:?}");
    }

    #[test]
    fn two_flat_colors_split_exactly_and_are_ordered_top_down() {
        let px = rgb_grid(20, 20, |_, y| if y < 8 { [0, 0, 200] } else { [200, 0, 0] });
        let (labels, groups) = segment(&px, 20, 20, 2, 0.0, 0, 0);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].pixels, 160);
        assert_eq!(groups[0].color, [0, 0, 200]);
        assert_eq!(groups[1].bbox, [0, 8, 20, 20]);
        assert!(labels[..160].iter().all(|&l| l == 0));
        assert!(labels[160..].iter().all(|&l| l == 1));
    }

    #[test]
    fn mode_filter_removes_a_lone_pixel_and_merge_removes_a_small_island() {
        let mut labels = vec![0u8; 15 * 15];
        labels[7 * 15 + 7] = 1;
        let out = mode_filter(&labels, 15, 15, 1, 2);
        assert!(out.iter().all(|&l| l == 0));
        // Una isla de 3 x 3 sobrevive al filtro de radio 1 pero no a la fusión.
        let mut labels = vec![0u8; 15 * 15];
        for y in 5..8 {
            for x in 5..8 {
                labels[y * 15 + x] = 1;
            }
        }
        merge_small(&mut labels, 15, 15, 10);
        assert!(labels.iter().all(|&l| l == 0));
    }

    #[test]
    fn kmeans_is_deterministic() {
        let px = rgb_grid(40, 40, |x, y| {
            [(x * 6) as u8, (y * 6) as u8, ((x * y) % 200) as u8]
        });
        let a = segment(&px, 40, 40, 5, 0.2, 1, 4);
        let b = segment(&px, 40, 40, 5, 0.2, 1, 4);
        assert_eq!(a.0, b.0);
    }

    #[test]
    fn fewer_distinct_colors_than_clusters_gives_fewer_groups() {
        let px = rgb_grid(
            10,
            10,
            |x, _| if x < 5 { [10, 10, 10] } else { [240, 240, 240] },
        );
        let (_, groups) = segment(&px, 10, 10, 8, 0.0, 0, 0);
        assert_eq!(groups.len(), 2);
    }
}
