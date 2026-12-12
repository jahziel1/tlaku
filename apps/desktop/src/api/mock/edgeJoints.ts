/**
 * Uniones en la arista de un objeto SIMULADAS para el modo mock (`crates/tlaku-parts/src/edge_joints.rs`
 * y `src-tauri/src/edit/edge_joints.rs` son los reales). Mismos perfiles, mismo reparto de celdas y la
 * misma numeración de aristas (`lib/edges.ts`), pero con menos validaciones: no revisa que el resultado
 * se cruce consigo mismo ni que las ranuras pasantes queden dentro del objeto. La verdad de la geometría
 * y de los errores es la del motor Rust.
 */
import type { PartsError } from '@/bindings/PartsError';
import type { EdgeJointParams } from '@/bindings/EdgeJointParams';
import type { EdgeRole } from '@/bindings/EdgeRole';
import { flattenBez, polylineBez, type BezPath, type PathSeg } from '@/lib/bezpath';
import {
  contourEdges,
  editableForEdges,
  isHole,
  LENGTH_TOLERANCE_MM,
  MIN_EDGE_MM,
  objectSubpaths,
} from '@/lib/edges';
import type { DesignObject, EdgeJointArgs, EdgeJointResult, EdgeRef, Point } from '../types';
import { planCells } from './partsEngine';

const MIN_LAND_MM = 1.5;
const MIN_FINGER_MM = 1.5;

class Fail extends Error {
  constructor(
    readonly field: string | null,
    message: string,
  ) {
    super(message);
  }
}

const range = (field: string, v: number, lo: number, hi: number) => {
  if (Number.isNaN(v) || v < lo || v > hi) throw new Fail(field, `Debe estar entre ${lo} y ${hi}.`);
};

function validate(p: EdgeJointParams) {
  range('depth_mm', p.depth_mm, 0.5, 100);
  range('width_mm', p.width_mm, 2, 200);
  range('fit_mm', p.fit_mm, -0.5, 1);
  if (p.kind !== 'fingers') range('count', p.count, 1, 30);
  if (p.kind === 'dovetail') range('angle_deg', p.angle_deg, 1, 45);
  if (p.kind === 'tab_slot') range('offset_mm', p.offset_mm, 2, 500);
}

type SH = [number, number];

/** Perfil de una arista en su marco `(s, h)`: puntos tras el inicio hasta el final, y huecos pasantes. */
function profile(len: number, p: EdgeJointParams, role: EdgeRole): { pts: SH[]; holes: SH[][] } {
  const male = role === 'male';
  const e = p.fit_mm / 2;
  const pts: SH[] = [];
  const holes: SH[][] = [];
  if (p.kind === 'fingers') {
    const cells = planCells(0, len, p.width_mm);
    const at = (k: number) => (len * k) / cells.n;
    if (len / cells.n < MIN_FINGER_MM) throw new Fail('width_mm', `Con ese ancho los dedos saldrían de menos de ${MIN_FINGER_MM} mm en esta arista. Sube el ancho del dedo.`);
    for (let k = 1; k < cells.n; k += 2) {
      const a = at(k);
      const b = at(k + 1);
      if (male) pts.push([a, 0], [a, p.depth_mm], [b, p.depth_mm], [b, 0]);
      else {
        if (b - a + p.fit_mm < 0.5) throw new Fail('fit_mm', 'La holgura negativa cierra la ranura. Sube la holgura.');
        const floor = -(p.depth_mm + e);
        pts.push([a - e, 0], [a - e, floor], [b + e, floor], [b + e, 0]);
      }
    }
  } else if (p.kind === 'dovetail') {
    const alpha = (p.angle_deg * Math.PI) / 180;
    const neckHalf = p.width_mm / 2;
    const tipHalf = neckHalf + p.depth_mm * Math.tan(alpha);
    const slotNeckHalf = neckHalf + e / Math.cos(alpha);
    const slotDepth = p.depth_mm + e;
    const slotTipHalf = slotNeckHalf + slotDepth * Math.tan(alpha);
    const pitch = len / p.count;
    if (2 * Math.max(tipHalf, slotTipHalf) > pitch - MIN_LAND_MM) {
      throw new Fail('count', `Las colas no caben: cada una debe medir como máximo ${Math.max(pitch - MIN_LAND_MM, 0).toFixed(1)} mm de ancho en la punta. Baja el cuello, el ángulo o la profundidad, o el número de colas.`);
    }
    for (let i = 0; i < p.count; i++) {
      const c = (i + 0.5) * pitch;
      if (male) pts.push([c - neckHalf, 0], [c - tipHalf, p.depth_mm], [c + tipHalf, p.depth_mm], [c + neckHalf, 0]);
      else pts.push([c - slotNeckHalf, 0], [c - slotTipHalf, -slotDepth], [c + slotTipHalf, -slotDepth], [c + slotNeckHalf, 0]);
    }
  } else {
    const pitch = len / p.count;
    const slotW = p.width_mm + p.fit_mm;
    const slotH = p.depth_mm + p.fit_mm;
    if (Math.max(p.width_mm, slotW) > pitch - MIN_LAND_MM) {
      throw new Fail('width_mm', `La ranura de cada pestaña debe dejar material entre una y otra: la pestaña no puede medir más de ${Math.max(pitch - MIN_LAND_MM - Math.max(p.fit_mm, 0), 0).toFixed(1)} mm con ese número de pestañas.`);
    }
    if (!male && p.offset_mm - slotH / 2 < MIN_LAND_MM) {
      throw new Fail('offset_mm', `La ranura debe quedar al menos a ${(MIN_LAND_MM + slotH / 2).toFixed(1)} mm de la arista para dejar material.`);
    }
    for (let i = 0; i < p.count; i++) {
      const c = (i + 0.5) * pitch;
      if (male) pts.push([c - p.width_mm / 2, 0], [c - p.width_mm / 2, p.depth_mm], [c + p.width_mm / 2, p.depth_mm], [c + p.width_mm / 2, 0]);
      else {
        const [x0, x1] = [c - slotW / 2, c + slotW / 2];
        const [y0, y1] = [-p.offset_mm - slotH / 2, -p.offset_mm + slotH / 2];
        holes.push([[x0, y0], [x0, y1], [x1, y1], [x1, y0]]);
      }
    }
  }
  pts.push([len, 0]);
  return { pts, holes };
}

function signedArea(points: readonly Point[]): number {
  let sum = 0;
  for (let i = 0; i < points.length; i++) {
    const a = points[i]!;
    const b = points[(i + 1) % points.length]!;
    sum += a[0] * b[1] - b[0] * a[1];
  }
  return sum / 2;
}

/** Pone una unión en cada arista (índice y papel) de un contorno; devuelve el contorno y las ranuras nuevas. */
function applyEdges(sub: BezPath, jobs: [number, EdgeRole][], p: EdgeJointParams): { path: BezPath; holes: BezPath[] } {
  validate(p);
  const edges = contourEdges(sub);
  if (!edges) throw new Fail(null, 'El contorno está abierto: la unión necesita una arista de un contorno cerrado.');
  jobs.forEach(([i], k) => {
    if (jobs.findIndex(([j]) => j === i) !== k) throw new Fail(null, 'Elige dos aristas distintas: una arista no puede unirse consigo misma.');
    const e = edges[i];
    if (!e) throw new Fail(null, `La arista ${i + 1} no existe: el contorno tiene ${edges.length}.`);
    if (!e.straight) throw new Fail(null, `La arista ${i + 1} es curva: elige una arista recta.`);
    if (e.length < MIN_EDGE_MM) throw new Fail(null, `La arista ${i + 1} mide ${e.length.toFixed(2)} mm y es muy corta: la unión necesita al menos ${MIN_EDGE_MM} mm.`);
  });
  const flat = flattenBez(sub).find((f) => f.closed && f.points.length >= 3);
  const area = flat ? signedArea(flat.points) : 0;
  if (Math.abs(area) < 1e-9) throw new Fail(null, 'El contorno no encierra ningún área: no se puede saber de qué lado queda el material.');
  const done = new Map<number, Point[]>();
  const holes: BezPath[] = [];
  for (const [i, role] of jobs) {
    const e = edges[i]!;
    const [ux, uy] = [(e.to[0] - e.from[0]) / e.length, (e.to[1] - e.from[1]) / e.length];
    const [nx, ny] = area > 0 ? [uy, -ux] : [-uy, ux];
    const at = ([s, h]: SH): Point => [e.from[0] + s * ux + h * nx, e.from[1] + s * uy + h * ny];
    const prof = profile(e.length, p, role);
    const pts = prof.pts.map(at);
    pts[pts.length - 1] = e.to;
    done.set(i, pts);
    for (const h of prof.holes) holes.push(polylineBez(h.map(at), true));
  }
  const out: PathSeg[] = [];
  const first = sub[0];
  if (!first || first.type !== 'move_to') throw new Fail(null, 'El contorno está abierto: la unión necesita una arista de un contorno cerrado.');
  const start = first.to;
  let cur = start;
  let idx = 0;
  const lines = (pts: Point[]): PathSeg[] => pts.map((to) => ({ type: 'line_to', to }));
  for (const seg of sub) {
    if (seg.type === 'move_to') out.push(seg);
    else if (seg.type === 'close') {
      const implicit = Math.hypot(cur[0] - start[0], cur[1] - start[1]) > 1e-9;
      const mine = done.get(idx);
      if (implicit && mine) out.push(...lines(mine.slice(0, -1)));
      out.push(seg);
      break;
    } else {
      const mine = done.get(idx);
      if (mine) out.push(...lines(mine));
      else out.push(seg);
      idx++;
      cur = seg.to;
    }
  }
  return { path: out, holes };
}

const fail = (e: PartsError): EdgeJointResult => ({ objects: [], error: e, warnings: [] });

/** Simulación de `apply_edge_joint`: los mismos objetos de salida (id, transform identidad) que el motor. */
export function mockEdgeJoint(args: EdgeJointArgs): EdgeJointResult {
  try {
    const refs: [EdgeRef, EdgeRole][] = [[args.a, args.role]];
    if (args.b) refs.push([args.b, args.role === 'male' ? 'female' : 'male']);
    const subs = new Map<number, BezPath[]>();
    const extra = new Map<number, BezPath[]>();
    const located: [number, EdgeRef, EdgeRole][] = [];
    for (const [r, role] of refs) {
      const i = args.objects.findIndex((o) => o.id === r.object);
      const o = args.objects[i];
      if (!o) throw new Fail(null, `El objeto «${r.object}» ya no está en el diseño.`);
      if (!editableForEdges(o)) {
        throw new Fail(null, o.locked ? `El objeto «${o.id}» está bloqueado: desbloquéalo para ponerle una unión.` : `El objeto «${o.id}» no es un trazo vectorial editable (texto, imagen o código): conviértelo a trayecto antes.`);
      }
      if (!subs.has(i)) subs.set(i, objectSubpaths(o));
      const list = subs.get(i)!;
      if (r.subpath >= list.length) throw new Fail(null, `El objeto «${o.id}» no tiene el contorno ${r.subpath + 1}: tiene ${list.length}.`);
      if (isHole(list, r.subpath)) throw new Fail(null, `El contorno ${r.subpath + 1} de «${o.id}» es un hueco: elige una arista del contorno exterior.`);
      located.push([i, r, role]);
    }
    if (located.length === 2) {
      const len = ([i, r]: [number, EdgeRef, EdgeRole]) => contourEdges(subs.get(i)![r.subpath]!)?.[r.edge]?.length;
      const [la, lb] = [len(located[0]!), len(located[1]!)];
      if (la === undefined || lb === undefined) throw new Fail(null, 'La arista no existe.');
      if (Math.abs(la - lb) > LENGTH_TOLERANCE_MM) throw new Fail(null, `Las dos aristas deben medir lo mismo: una mide ${la.toFixed(2)} mm y la otra ${lb.toFixed(2)} mm.`);
    }
    const jobs = new Map<string, { i: number; s: number; list: [number, EdgeRole][] }>();
    for (const [i, r, role] of located) {
      const key = `${i}:${r.subpath}`;
      const j = jobs.get(key) ?? { i, s: r.subpath, list: [] };
      j.list.push([r.edge, role]);
      jobs.set(key, j);
    }
    const warnings: string[] = [];
    const p = args.params;
    for (const { i, s, list } of jobs.values()) {
      const res = applyEdges(subs.get(i)![s]!, list, p);
      subs.get(i)![s] = res.path;
      extra.set(i, [...(extra.get(i) ?? []), ...res.holes]);
    }
    if (p.fit_mm !== 0) warnings.push('Ya hay holgura de encaje: no la sumes a un kerf de capa que compense lo mismo.');
    const objects: DesignObject[] = [...subs.keys()]
      .sort((a, b) => a - b)
      .map((i) => {
        const o = args.objects[i]!;
        const { shape: _shape, start: _start, manual_tabs: _tabs, array: _array, ...rest } = o;
        return { ...rest, transform: [1, 0, 0, 1, 0, 0], kind: { type: 'vector', paths: [...subs.get(i)!, ...(extra.get(i) ?? [])] } } as DesignObject;
      });
    return { objects, error: null, warnings };
  } catch (e) {
    if (e instanceof Fail) return fail({ field: e.field, message: e.message });
    throw e;
  }
}
