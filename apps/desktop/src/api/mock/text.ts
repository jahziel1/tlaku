import { flattenBez, polylineBez, type BezPath } from '@/lib/bezpath';
import type { LaserApi } from '../api';
import type { FontCapabilities, FontFamily, Point, TextObject, TextOutlineResult } from '../types';

type Lag = <T>(value: () => T) => Promise<T>;

/** Familias simuladas, con los estilos que tendría una fuente real. */
const FONTS: FontFamily[] = [
  { family: 'Arial', styles: ['Regular', 'Bold', 'Italic', 'Bold Italic'] },
  { family: 'Bebas Neue', styles: ['Regular'] },
  { family: 'Courier New', styles: ['Regular', 'Bold', 'Italic', 'Bold Italic'] },
  { family: 'DejaVu Sans', styles: ['Regular', 'Bold', 'Oblique', 'Bold Oblique'] },
  { family: 'Georgia', styles: ['Regular', 'Bold', 'Italic', 'Bold Italic'] },
  { family: 'Helvetica Neue', styles: ['Light', 'Regular', 'Medium', 'Bold', 'Italic'] },
  { family: 'Liberation Serif', styles: ['Regular', 'Bold', 'Italic', 'Bold Italic'] },
  { family: 'Times New Roman', styles: ['Regular', 'Bold', 'Italic', 'Bold Italic'] },
];

/** Fuentes de un trazo simuladas (en el motor real son las Hershey incluidas y las SHX importadas). */
const LINE_FONTS: FontFamily[] = [
  'Hershey Roman Simplex',
  'Hershey Roman Duplex',
  'Hershey Futura Light',
  'Hershey Script Simplex',
  'Hershey Gothic English',
].map((family) => ({ family, styles: ['Regular'], single_line: true }));

/** SHX importadas durante la sesión simulada. */
const importedShx: FontFamily[] = [];

/** La mayúscula mide esto del em en las fuentes de una línea (igual que el motor real). */
const LINE_CAP_RATIO = 0.72;

/** Proporciones de la caja de cada letra, en múltiplos del tamaño. */
const ADVANCE_EM = 0.58;
const GLYPH_W_EM = 0.42;
const GLYPH_H_EM = 0.7;

const hasStyle = (f: FontFamily, re: RegExp) => f.styles.some((s) => re.test(s));

/** Punto y dirección a `dist` mm del inicio de la polilínea (se queda en los extremos). */
function pointAt(points: Point[], dist: number): { p: Point; angle: number } {
  let rest = Math.max(0, dist);
  for (let i = 1; i < points.length; i++) {
    const [a, b] = [points[i - 1]!, points[i]!];
    const len = Math.hypot(b[0] - a[0], b[1] - a[1]);
    if (rest <= len || i === points.length - 1) {
      const k = len > 0 ? Math.min(rest, len) / len : 0;
      return { p: [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k], angle: Math.atan2(b[1] - a[1], b[0] - a[0]) };
    }
    rest -= len;
  }
  return { p: points[0] ?? [0, 0], angle: 0 };
}

/**
 * Contorno aproximado: un rectángulo por letra visible (sin kerning ni curvas), con varias
 * líneas, alineación y espaciado. Sobre un trayecto, cada rectángulo se orienta según la curva.
 * Sirve para desarrollar la interfaz en el navegador; el motor real usa la fuente de verdad.
 */
export function mockTextOutline(text: TextObject, path: BezPath | null): TextOutlineResult {
  if (!(text.size_mm > 0)) throw new Error('El tamaño del texto debe ser mayor que 0 mm');
  if (!(text.line_spacing > 0)) throw new Error('El interlineado debe ser mayor que 0');
  const wanted = text.font_family.trim().toLowerCase();
  const line = [...LINE_FONTS, ...importedShx].find((f) => f.family.toLowerCase() === wanted);
  const family = line ?? FONTS.find((f) => f.family.toLowerCase() === wanted);
  if (!family) {
    throw new Error(
      text.font_family.trim()
        ? `La fuente '${text.font_family}' no está instalada. Familias parecidas: ${FONTS.slice(0, 3).map((f) => f.family).join(', ')}`
        : 'Falta el nombre de la fuente',
    );
  }
  const warnings: string[] = [];
  if (line && (text.bold || text.italic)) {
    warnings.push(`La fuente de una línea '${line.family}' no tiene negrita ni cursiva`);
  }
  if (!line && text.italic && !hasStyle(family, /italic|oblique/i)) {
    warnings.push(`La fuente '${family.family}' no tiene cursiva; se usa la versión recta (no se genera una cursiva sintética)`);
  }
  if (!line && text.bold && !hasStyle(family, /bold|black/i)) {
    warnings.push(`La fuente '${family.family}' no tiene negrita; se usa el peso 400 (no se genera una negrita sintética)`);
  }
  if (text.on_path && !path) throw new Error('El texto está en trayecto pero no se recibió la trayectoria');

  const size = text.size_mm;
  const step = size * ADVANCE_EM + text.letter_spacing_mm;
  const lines = text.text.split(/\r?\n/);
  const flat = path ? flattenBez(path, 0.05)[0] : undefined;
  if (text.on_path && (!flat || flat.points.length < 2)) throw new Error('La trayectoria no tiene longitud');
  let pts = flat ? (flat.closed ? [...flat.points, flat.points[0]!] : flat.points) : [];
  if (text.on_path?.flip) pts = [...pts].reverse();
  const total = pts.reduce((sum, p, i) => (i ? sum + Math.hypot(p[0] - pts[i - 1]![0], p[1] - pts[i - 1]![1]) : 0), 0);

  const paths: BezPath[] = [];
  let missed = 0;
  let lineBase = 0;
  lines.forEach((line, row) => {
    const logical = [...line];
    // Derecha a izquierda: la aproximación solo invierte el orden de las letras de la línea.
    const rtl = isRtlLine(line, text.direction);
    const chars = rtl ? [...logical].reverse() : logical;
    // Desplazamiento acumulado del kerning manual antes de cada letra (en el orden de la página).
    const kern = kernOffsets(text, logical, lineBase, size, rtl);
    lineBase += logical.length + 1;
    const width = chars.length * step - text.letter_spacing_mm + (kern[chars.length - 1] ?? 0);
    const x0 = text.align === 'left' ? 0 : text.align === 'center' ? -width / 2 : -width;
    const baseline = -row * size * text.line_spacing;
    chars.forEach((ch, i) => {
      if (/\s/.test(ch)) return;
      const x = x0 + i * step + (kern[i] ?? 0);
      // Una fuente de una línea da un trazo abierto (zigzag); las demás, un rectángulo cerrado.
      const [gw, gh] = line ? [size * GLYPH_W_EM, size * LINE_CAP_RATIO] : [size * GLYPH_W_EM, size * GLYPH_H_EM];
      const corners: Point[] = line
        ? [[0, 0], [gw / 2, gh], [gw, 0]]
        : [[0, 0], [gw, 0], [gw, gh], [0, gh]];
      const closed = !line;
      if (text.on_path) {
        const along = text.on_path.offset_mm + x + (size * GLYPH_W_EM) / 2;
        if (along < 0 || along > total) return void missed++;
        const { p, angle } = pointAt(pts, along);
        const [c, s] = [Math.cos(angle), Math.sin(angle)];
        const [ox, oy] = [-(size * GLYPH_W_EM) / 2, baseline];
        paths.push(polylineBez(corners.map(([cx, cy]) => [p[0] + (cx + ox) * c - (cy + oy) * s, p[1] + (cx + ox) * s + (cy + oy) * c]), closed));
      } else {
        paths.push(polylineBez(corners.map(([cx, cy]) => [x + cx, baseline + cy]), closed));
      }
    });
  });
  if (missed > 0) warnings.push(`El texto no cabe en la trayectoria: ${missed} caracteres quedaron fuera`);
  const bend = text.bend_deg ?? 0;
  if (bend !== 0 && !text.on_path) {
    const widest = Math.max(0, ...lines.map((l) => [...l].length * step - text.letter_spacing_mm));
    const mid = text.align === 'left' ? widest / 2 : text.align === 'center' ? 0 : -widest / 2;
    return { paths: paths.map((p) => bendBez(p, mid, widest, bend)), warnings };
  }
  return { paths, warnings };
}

const RTL_CHAR = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/;
const LATIN_CHAR = /[A-Za-z\u00c0-\u024f]/;

/** ¿La línea se escribe de derecha a izquierda? `auto` mira la primera letra con dirección fuerte. */
function isRtlLine(line: string, direction: TextObject['direction']): boolean {
  if (direction === 'rtl') return RTL_CHAR.test(line);
  if (direction === 'ltr') return false;
  for (const ch of line) {
    if (RTL_CHAR.test(ch)) return true;
    if (LATIN_CHAR.test(ch)) return false;
  }
  return false;
}

/**
 * Kerning manual (milésimas de em) como desplazamiento acumulado de cada letra, en el orden en
 * que se dibujan. Un hueco mueve todo lo que queda después de él en el sentido de la escritura.
 */
function kernOffsets(text: TextObject, logical: string[], lineBase: number, size: number, reversed: boolean): number[] {
  const { pairs = [], gaps = [] } = text.kerning ?? {};
  const gapOf = (i: number): number => {
    const byGap = gaps.find((g) => g.index === lineBase + i);
    if (byGap) return byGap.value;
    return pairs.find((k) => k.pair === logical[i - 1]! + logical[i]!)?.value ?? 0;
  };
  const perGap = logical.map((_, i) => (i === 0 ? 0 : (gapOf(i) * size) / 1000));
  // En orden visual el hueco entre la letra i-1 y la i queda a la izquierda de la i-1 si la línea va al revés.
  const ordered = reversed ? [...perGap].reverse() : perGap;
  const acc: number[] = [];
  let sum = 0;
  ordered.forEach((_, v) => {
    sum += reversed ? (v === 0 ? 0 : ordered[v - 1]!) : ordered[v]!;
    acc.push(sum);
  });
  return acc;
}

/** Curva los puntos de un trayecto sobre un arco (aproximado: no subdivide los tramos rectos). */
function bendBez(path: BezPath, xMid: number, width: number, bendDeg: number): BezPath {
  const clamped = Math.max(-360, Math.min(360, bendDeg));
  const radius = width / ((clamped * Math.PI) / 180);
  if (!Number.isFinite(radius) || radius === 0) return path;
  const map = ([x, y]: Point): Point => {
    const theta = (x - xMid) / radius;
    const rho = radius + y;
    return [xMid + rho * Math.sin(theta), rho * Math.cos(theta) - radius];
  };
  return path.map((seg) => {
    switch (seg.type) {
      case 'move_to':
      case 'line_to':
        return { ...seg, to: map(seg.to) };
      case 'quad_to':
        return { ...seg, ctrl: map(seg.ctrl), to: map(seg.to) };
      case 'cubic_to':
        return { ...seg, ctrl1: map(seg.ctrl1), ctrl2: map(seg.ctrl2), to: map(seg.to) };
      case 'close':
        return seg;
    }
  });
}

/** Funciones simuladas por familia (el motor real las lee de GSUB/GPOS de la fuente). */
const MOCK_FEATURES: Record<string, string[]> = {
  arial: ['kern', 'liga'],
  'bebas neue': ['kern', 'tnum', 'pnum', 'frac'],
  georgia: ['kern', 'liga', 'smcp', 'onum', 'lnum', 'ss01'],
  'helvetica neue': ['kern', 'liga', 'dlig', 'ss01', 'ss02', 'salt', 'swsh', 'tnum', 'frac'],
};
const MOCK_SAMPLES: Record<string, string> = { liga: 'fi fl', dlig: 'st ct', smcp: 'Ab', frac: '1/2', tnum: '101', onum: '123' };

/** Muestra de un rectángulo por letra; encendida, un poco más alta (solo para ver cambios en el simulador). */
function mockSample(text: string, tall: boolean): FontCapabilities['features'][number]['on'] {
  return [...text].filter((c) => c !== ' ').map((_, i) => polylineBez([[i * 6, 0], [i * 6 + 4, 0], [i * 6 + 4, tall ? 8 : 7], [i * 6, tall ? 8 : 7]], true));
}

export function mockFontCapabilities(text: TextObject): FontCapabilities {
  const key = text.font_family.trim().toLowerCase();
  if (LINE_FONTS.some((f) => f.family.toLowerCase() === key) || !FONTS.some((f) => f.family.toLowerCase() === key)) {
    return { features: [], axes: [], instances: [] };
  }
  const variable = key === 'helvetica neue';
  return {
    features: (MOCK_FEATURES[key] ?? ['kern']).map((tag) => {
      const sample = MOCK_SAMPLES[tag] ?? 'Ra';
      return { tag, default_on: tag === 'kern' || tag === 'liga', sample, changes: true, on: mockSample(sample, true), off: mockSample(sample, false) };
    }),
    axes: variable
      ? [
          { tag: 'wght', name: 'Weight', min: 100, default: 400, max: 900 },
          { tag: 'wdth', name: 'Width', min: 75, default: 100, max: 125 },
        ]
      : [],
    instances: variable
      ? [
          { name: 'Regular', coords: [{ tag: 'wght', value: 400 }, { tag: 'wdth', value: 100 }] },
          { name: 'Bold Condensed', coords: [{ tag: 'wght', value: 700 }, { tag: 'wdth', value: 80 }] },
        ]
      : [],
  };
}

/** Métodos simulados del área `text`: fuentes plausibles y un contorno aproximado. */
export function mockText(lag: Lag): Pick<LaserApi, 'listFonts' | 'textOutline' | 'fontCapabilities' | 'importShxFonts'> {
  return {
    listFonts: () => lag(() => structuredClone([...FONTS, ...LINE_FONTS, ...importedShx])),
    textOutline: ({ text, path }) => lag(() => mockTextOutline(text, path)),
    fontCapabilities: ({ text }) => lag(() => mockFontCapabilities(text)),
    importShxFonts: ({ paths }) =>
      lag(() => {
        const names = paths.map((p) => (p.split(/[\\/]/).pop() ?? p).replace(/\.shx$/i, '')).filter(Boolean);
        if (names.length === 0) throw new Error('No se eligió ningún archivo');
        for (const family of names) {
          if (!importedShx.some((f) => f.family === family)) importedShx.push({ family, styles: ['Regular'], single_line: true });
        }
        return names;
      }),
  };
}
