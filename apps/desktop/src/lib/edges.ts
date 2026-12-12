import type { DesignObject, Point } from '@/api/types';
import { flattenBez, type BezPath, type PathSeg } from './bezpath';
import { objectBounds, objectCurves } from './geometry';

/**
 * Aristas de los contornos de un objeto, numeradas como el motor (`tlaku_parts::edge_joints` y
 * `src-tauri/src/edit/edge_joints.rs`): el objeto se parte en subtrayectos en coordenadas de documento
 * y la arista `edge` de un subtrayecto cerrado es su `edge`-ésimo segmento dibujado (cada recta, curva
 * o cierre con longitud). Una prueba (`edges.test.ts`) fija la numeración con el mismo rectángulo que
 * la prueba de Rust.
 */

/** Largo mínimo (mm) de una arista para ponerle una unión (el mismo del motor, `MIN_EDGE_MM`). */
export const MIN_EDGE_MM = 6;
/** Diferencia máxima (mm) entre las longitudes de dos aristas que se juntan (`LENGTH_TOLERANCE_MM`). */
export const LENGTH_TOLERANCE_MM = 0.05;

export interface Edge {
  /** Número de la arista dentro de su contorno (desde 0). */
  edge: number;
  /** Recta o cierre; las curvas no admiten unión. */
  straight: boolean;
  from: Point;
  to: Point;
  /** Largo de la recta (o de la cuerda, si es curva). */
  length: number;
}

const dist = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** Parte una trayectoria en sus subtrayectos (igual que `tlaku_geom::split_subpaths`). */
export function splitSubpaths(path: BezPath): BezPath[] {
  const out: BezPath[] = [];
  let cur: PathSeg[] = [];
  let start: Point | null = null;
  let drawn = false;
  const finish = () => {
    if (drawn && cur.length > 0) out.push(cur);
    cur = [];
    drawn = false;
  };
  for (const seg of path) {
    if (seg.type === 'move_to') {
      finish();
      start = seg.to;
      cur.push(seg);
    } else if (seg.type === 'close') {
      if (cur.length > 0) {
        cur.push(seg);
        finish();
      }
    } else {
      if (cur.length === 0 && start) cur.push({ type: 'move_to', to: start });
      cur.push(seg);
      drawn = true;
    }
  }
  finish();
  return out;
}

/** Las aristas de un contorno cerrado (`move_to … close`); `null` si está abierto. */
export function contourEdges(sub: BezPath): Edge[] | null {
  const first = sub[0];
  if (!first || first.type !== 'move_to') return null;
  const start = first.to;
  let cur = start;
  const edges: Edge[] = [];
  const push = (straight: boolean, from: Point, to: Point) => edges.push({ edge: edges.length, straight, from, to, length: dist(from, to) });
  for (const seg of sub.slice(1)) {
    if (seg.type === 'move_to') return null;
    if (seg.type === 'close') {
      if (dist(cur, start) > 1e-9) push(true, cur, start);
      return edges;
    }
    push(seg.type === 'line_to', cur, seg.to);
    cur = seg.to;
  }
  return null;
}

/** Subtrayectos de un objeto en coordenadas de documento, en el orden que numera el motor. */
export function objectSubpaths(o: DesignObject): BezPath[] {
  return objectCurves(o).flatMap(splitSubpaths);
}

/** ¿Un objeto admite uniones en sus aristas? Solo los vectoriales, sin bloquear y que no sean códigos. */
export function editableForEdges(o: DesignObject): boolean {
  return o.kind.type === 'vector' && !o.kind.code && !o.locked;
}

function pointInPolygon(p: Point, poly: readonly Point[]): boolean {
  let odd = false;
  for (let i = 0; i < poly.length; i++) {
    const a = poly[i]!;
    const b = poly[(i + 1) % poly.length]!;
    if (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]) odd = !odd;
  }
  return odd;
}

/** ¿El contorno `k` está dentro de otro del mismo objeto (un hueco)? */
export function isHole(subs: readonly BezPath[], k: number): boolean {
  const first = subs[k]![0];
  if (!first || first.type !== 'move_to') return false;
  return subs.some((other, j) => {
    if (j === k) return false;
    return flattenBez(other).some((f) => f.closed && f.points.length >= 3 && pointInPolygon(first.to, f.points));
  });
}

export type EdgeSide = 'top' | 'bottom' | 'left' | 'right';

export interface EdgeChoice extends Edge {
  /** Contorno (subtrayecto) dentro del objeto. */
  subpath: number;
  /** De qué lado de la caja del objeto está la arista. */
  side: EdgeSide;
  /** Clave estable `subpath:edge`. */
  key: string;
}

/**
 * Aristas rectas del objeto con las que se puede trabajar: de contornos cerrados exteriores (no huecos) y
 * de al menos `MIN_EDGE_MM`. Vacía si el objeto no admite uniones.
 */
export function edgeChoices(o: DesignObject): EdgeChoice[] {
  if (!editableForEdges(o)) return [];
  const subs = objectSubpaths(o);
  const box = objectBounds(o);
  const cx = box ? (box[0][0] + box[1][0]) / 2 : 0;
  const cy = box ? (box[0][1] + box[1][1]) / 2 : 0;
  const out: EdgeChoice[] = [];
  subs.forEach((sub, subpath) => {
    const edges = contourEdges(sub);
    if (!edges || isHole(subs, subpath)) return;
    for (const e of edges) {
      if (!e.straight || e.length < MIN_EDGE_MM) continue;
      const dx = (e.from[0] + e.to[0]) / 2 - cx;
      const dy = (e.from[1] + e.to[1]) / 2 - cy;
      const side: EdgeSide = Math.abs(dy) >= Math.abs(dx) ? (dy >= 0 ? 'top' : 'bottom') : dx >= 0 ? 'right' : 'left';
      out.push({ ...e, subpath, side, key: `${subpath}:${e.edge}` });
    }
  });
  return out;
}
