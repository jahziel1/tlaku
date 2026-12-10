import { polylineBez } from '@/lib/bezpath';
import { objectPolylines } from '@/lib/geometry';
import type { LaserApi } from '../api';
import { mockRecognizeShape } from './recognize';
import type { FreehandArgs, FreehandFit, Point } from '../types';

type Lag = <T>(value: () => T) => Promise<T>;

/** Una recta se endereza si queda a menos de esto (grados) de un múltiplo de 45° (igual que el motor). */
const ANGLE_SNAP_DEG = 6;

function distToSeg(p: Point, a: Point, b: Point): number {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const l2 = dx * dx + dy * dy;
  if (l2 === 0) return Math.hypot(p[0] - a[0], p[1] - a[1]);
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2));
  return Math.hypot(p[0] - (a[0] + t * dx), p[1] - (a[1] + t * dy));
}

/** Douglas-Peucker: ningún punto original queda a más de `tol` de la polilínea resultante. */
function douglasPeucker(pts: Point[], tol: number): Point[] {
  if (pts.length < 3) return pts.slice();
  const keep = new Array<boolean>(pts.length).fill(false);
  keep[0] = true;
  keep[pts.length - 1] = true;
  const stack: [number, number][] = [[0, pts.length - 1]];
  while (stack.length) {
    const [lo, hi] = stack.pop()!;
    let worst = 0;
    let at = -1;
    for (let i = lo + 1; i < hi; i++) {
      const d = distToSeg(pts[i]!, pts[lo]!, pts[hi]!);
      if (d > worst) {
        worst = d;
        at = i;
      }
    }
    if (at >= 0 && worst > tol) {
      keep[at] = true;
      stack.push([lo, at], [at, hi]);
    }
  }
  return pts.filter((_, i) => keep[i]);
}

const dist = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);

function snapSegment(a: Point, b: Point): [Point, Point] | null {
  const len = dist(a, b);
  if (len < 1e-9) return null;
  const deg = (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI;
  const nearest = Math.round(deg / 45) * 45;
  if (Math.abs(deg - nearest) > ANGLE_SNAP_DEG) return null;
  const rad = (nearest * Math.PI) / 180;
  const exact = (v: number) => (Math.abs(v) < 1e-12 ? 0 : v);
  const ux = exact(Math.cos(rad));
  const uy = exact(Math.sin(rad));
  const mid: Point = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const h = len / 2;
  return [[mid[0] - ux * h, mid[1] - uy * h], [mid[0] + ux * h, mid[1] + uy * h]];
}

/**
 * Maqueta de `freehand_fit`: reduce puntos (Douglas-Peucker), cierra, endereza y pega extremos como
 * el motor, pero sin ajustar curvas Bézier (devuelve rectas). El real es `tlaku_geom::fit_freehand`.
 */
export function mockFreehandFit({ points, neighbors, options }: FreehandArgs): FreehandFit | null {
  const tol = options.tolerance > 0 ? options.tolerance : 0.1;
  const pts: Point[] = [];
  for (const p of points) {
    if (!Number.isFinite(p[0]) || !Number.isFinite(p[1])) continue;
    const last = pts[pts.length - 1];
    if (!last || dist(last, p) >= tol * 0.2) pts.push(p);
  }
  let length = 0;
  for (let i = 1; i < pts.length; i++) length += dist(pts[i - 1]!, pts[i]!);
  if (pts.length < 2 || length < tol * 2) return null;

  const first = pts[0]!;
  const lastPt = pts[pts.length - 1]!;
  const closed = options.close_tolerance > 0 && pts.length >= 4 && length >= options.close_tolerance * 3 && dist(first, lastPt) <= options.close_tolerance;
  let simple = douglasPeucker(closed ? [...pts, first] : pts, tol * 0.95);
  if (closed) simple = simple.slice(0, -1);
  if (options.snap_angles && !closed && simple.length === 2) simple = snapSegment(simple[0]!, simple[1]!) ?? simple;

  let joinedStart = false;
  let joinedEnd = false;
  if (!closed && options.join_tolerance > 0) {
    const ends: Point[] = [];
    for (const o of neighbors) {
      if (o.kind.type === 'image') continue;
      for (const poly of objectPolylines(o, 0.01)) {
        if (!poly.closed && poly.points.length >= 2) ends.push(poly.points[0]!, poly.points[poly.points.length - 1]!);
      }
    }
    const nearest = (p: Point): Point | null => {
      let best: Point | null = null;
      let bd = options.join_tolerance;
      for (const e of ends) {
        const d = dist(p, e);
        if (d <= bd) {
          bd = d;
          best = e;
        }
      }
      return best;
    };
    let s = nearest(simple[0]!);
    let e = nearest(simple[simple.length - 1]!);
    if (s && e && dist(s, e) < 1e-9) {
      if (dist(simple[0]!, s) <= dist(simple[simple.length - 1]!, e)) e = null;
      else s = null;
    }
    if (s) {
      simple[0] = s;
      joinedStart = true;
    }
    if (e) {
      simple[simple.length - 1] = e;
      joinedEnd = true;
    }
  }
  return { path: polylineBez(simple, closed), closed, joined_start: joinedStart, joined_end: joinedEnd, nodes: simple.length };
}

/** Dibujo a mano simulado (ver `edit/freehand.rs` para el real). */
export function mockFreehand(lag: Lag): Pick<LaserApi, 'freehandFit' | 'recognizeShape'> {
  return { freehandFit: (args) => lag(() => mockFreehandFit(args)), recognizeShape: (args) => lag(() => mockRecognizeShape(args)) };
}
