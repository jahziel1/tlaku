import type { Point, RecognizedShape, RecognizeShapeArgs } from '../types';

/** Error relativo por encima del cual no se reconoce nada (igual que el motor). */
const DEFAULT_MAX_REL = 0.06;
/** El trazo está cerrado si el final queda a menos de esta fracción de la diagonal del inicio. */
const CLOSE_FRACTION = 0.15;
/** Un rectángulo a menos de esto (grados) de un múltiplo de 90° se endereza. */
const STRAIGHTEN_DEG = 4;
/** Una forma más compleja debe mejorar el error en este factor para ganarle a la simple. */
const COMPLEX_GAIN = 0.75;

const dist = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const rms = (errs: number[]) => Math.sqrt(errs.reduce((s, e) => s + e * e, 0) / Math.max(1, errs.length));

function fitLine(pts: Point[]): { a: Point; b: Point; err: number } {
  const n = pts.length;
  const cx = pts.reduce((s, p) => s + p[0], 0) / n;
  const cy = pts.reduce((s, p) => s + p[1], 0) / n;
  let sxx = 0;
  let syy = 0;
  let sxy = 0;
  for (const p of pts) {
    sxx += (p[0] - cx) ** 2;
    syy += (p[1] - cy) ** 2;
    sxy += (p[0] - cx) * (p[1] - cy);
  }
  const ang = 0.5 * Math.atan2(2 * sxy, sxx - syy);
  const ux = Math.cos(ang);
  const uy = Math.sin(ang);
  let lo = Infinity;
  let hi = -Infinity;
  const errs: number[] = [];
  for (const p of pts) {
    const t = (p[0] - cx) * ux + (p[1] - cy) * uy;
    lo = Math.min(lo, t);
    hi = Math.max(hi, t);
    errs.push(-(p[0] - cx) * uy + (p[1] - cy) * ux);
  }
  return { a: [cx + ux * lo, cy + uy * lo], b: [cx + ux * hi, cy + uy * hi], err: rms(errs) };
}

/** Círculo por mínimos cuadrados algebraicos (Kasa). */
function fitCircle(pts: Point[]): { c: Point; r: number; err: number } | null {
  const n = pts.length;
  const mx = pts.reduce((s, p) => s + p[0], 0) / n;
  const my = pts.reduce((s, p) => s + p[1], 0) / n;
  let suu = 0;
  let svv = 0;
  let suv = 0;
  let suuu = 0;
  let svvv = 0;
  let suvv = 0;
  let svuu = 0;
  for (const p of pts) {
    const u = p[0] - mx;
    const v = p[1] - my;
    suu += u * u;
    svv += v * v;
    suv += u * v;
    suuu += u * u * u;
    svvv += v * v * v;
    suvv += u * v * v;
    svuu += v * u * u;
  }
  const det = suu * svv - suv * suv;
  if (Math.abs(det) < 1e-12) return null;
  const b1 = 0.5 * (suuu + suvv);
  const b2 = 0.5 * (svvv + svuu);
  const uc = (b1 * svv - b2 * suv) / det;
  const vc = (b2 * suu - b1 * suv) / det;
  const c: Point = [mx + uc, my + vc];
  const r = pts.reduce((s, p) => s + dist(p, c), 0) / n;
  return { c, r, err: rms(pts.map((p) => dist(p, c) - r)) };
}

interface RectFit {
  c: Point;
  rx: number;
  ry: number;
  deg: number;
  corners: Point[];
  err: number;
}

/** Rectángulo girado `deg` grados (antihorario) que envuelve los puntos, y su error a los bordes. */
function rectAt(pts: Point[], deg: number): RectFit {
  const rad = (deg * Math.PI) / 180;
  const cs = Math.cos(rad);
  const sn = Math.sin(rad);
  const loc = pts.map((p): Point => [p[0] * cs + p[1] * sn, -p[0] * sn + p[1] * cs]);
  const x0 = Math.min(...loc.map((p) => p[0]));
  const x1 = Math.max(...loc.map((p) => p[0]));
  const y0 = Math.min(...loc.map((p) => p[1]));
  const y1 = Math.max(...loc.map((p) => p[1]));
  const errs = loc.map((p) => Math.min(Math.abs(p[0] - x0), Math.abs(p[0] - x1), Math.abs(p[1] - y0), Math.abs(p[1] - y1)));
  const back = (x: number, y: number): Point => [x * cs - y * sn, x * sn + y * cs];
  return {
    c: back((x0 + x1) / 2, (y0 + y1) / 2),
    rx: (x1 - x0) / 2,
    ry: (y1 - y0) / 2,
    deg,
    corners: [back(x0, y0), back(x1, y0), back(x1, y1), back(x0, y1)],
    err: rms(errs),
  };
}

function fitRect(pts: Point[]): RectFit {
  let best = rectAt(pts, 0);
  for (let deg = 1; deg < 90; deg++) {
    const cand = rectAt(pts, deg);
    if (cand.err < best.err * 0.999) best = cand;
  }
  if (best.deg < STRAIGHTEN_DEG || best.deg > 90 - STRAIGHTEN_DEG) best = rectAt(pts, 0);
  return best;
}

/** Reconocimiento de formas simulado: línea, círculo y rectángulo; el resto da `null` (el real está en el motor). */
export function mockRecognizeShape({ points, options }: RecognizeShapeArgs): RecognizedShape | null {
  if (points.length < 8) return null;
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const diag = Math.hypot(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
  if (diag < 2) return null;
  const maxRel = options?.max_rel_error ?? DEFAULT_MAX_REL;
  const closed = dist(points[0]!, points[points.length - 1]!) < CLOSE_FRACTION * diag;
  const none = { center: [0, 0] as Point, rx: 0, ry: 0, rotation_deg: 0, vertices: [] as Point[] };

  if (!closed) {
    const l = fitLine(points);
    const rel = l.err / diag;
    if (rel > maxRel) return null;
    return { ...none, kind: 'line', error_mm: l.err, rel_error: rel, center: [(l.a[0] + l.b[0]) / 2, (l.a[1] + l.b[1]) / 2], vertices: [l.a, l.b], closed: false };
  }
  const circ = fitCircle(points);
  const rect = fitRect(points);
  const relC = circ ? circ.err / diag : Infinity;
  const relR = rect.err / diag;
  if (circ && relC <= maxRel && !(relR < relC * COMPLEX_GAIN)) {
    return { ...none, kind: 'circle', error_mm: circ.err, rel_error: relC, center: circ.c, rx: circ.r, ry: circ.r, closed: true };
  }
  if (relR > maxRel) return null;
  return { ...none, kind: 'rect', error_mm: rect.err, rel_error: relR, center: rect.c, rx: rect.rx, ry: rect.ry, rotation_deg: rect.deg % 180, vertices: rect.corners, closed: true };
}
