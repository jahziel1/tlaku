/**
 * Herramienta «Dibujo a mano»: el lápiz (o el ratón) traza y, al soltar, el motor devuelve una
 * línea central limpia (`freehand_fit`) que se agrega como un objeto vectorial en la capa activa
 * con un solo paso de historial.
 *
 * Mientras se traza solo hay tinta en pantalla, suavizada con el filtro 1€ (`oneEuro.ts`). La
 * presión (`PointerEvent.pressure`) cambia el grosor de esa tinta y nada más: no entra en la
 * geometría. La tolerancia del ajuste sale del zoom (unos 1,5 px de pantalla), así que lo que se
 * ve es lo que queda.
 */
import { create } from 'zustand';
import { getApi } from '@/api';
import type { DesignObject, FreehandOptions, Point } from '@/api/types';
import { t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { objectBounds } from '@/lib/geometry';
import { uniqueId } from '@/store/document';
import { clearGesture, patchInteraction } from './interaction';
import { createOneEuro } from './oneEuro';
import { newVectorObject, pickDrawLayer } from './shapes';
import type { ToolDeps } from './toolDeps';

/** Error máximo del ajuste, en px de pantalla. */
export const FIT_PX = 1.5;
/** Distancia de cierre y de unión, en px de pantalla. */
export const SNAP_PX = 10;
/** Un punto se agrega solo si se movió al menos esto (px) desde el anterior. */
const MIN_STEP_PX = 0.6;
/** Límites de la tolerancia (mm): ni más fina que el aplanado del documento ni tan gruesa que se note. */
const MIN_TOL_MM = 0.02;
const MAX_TOL_MM = 1;

export interface FreehandSettings {
  /** Cierra el trazo si termina cerca de donde empezó. */
  autoClose: boolean;
  /** Pega los extremos a los extremos cercanos de otros caminos abiertos. */
  joinNear: boolean;
  /** Endereza a 0, 45 y 90° los trazos casi rectos. */
  snapAngles: boolean;
  /** El dedo también dibuja (por omisión solo mueve la vista). */
  fingerDraws: boolean;
}

interface FreehandState extends FreehandSettings {
  patch: (p: Partial<FreehandSettings>) => void;
}

export const FREEHAND_DEFAULTS: FreehandSettings = { autoClose: true, joinNear: false, snapAngles: false, fingerDraws: false };

export const useFreehandTool = create<FreehandState>()((set) => ({
  ...FREEHAND_DEFAULTS,
  patch: (p) => set(p),
}));

/** Tolerancia del ajuste (mm) para el zoom actual (px por mm). */
export function toleranceMm(zoom: number): number {
  const mm = FIT_PX / (zoom > 0 ? zoom : 1);
  return Math.min(MAX_TOL_MM, Math.max(MIN_TOL_MM, mm));
}

/** Opciones del motor para el zoom y los ajustes dados. */
export function fitOptions(zoom: number, settings: FreehandSettings): FreehandOptions {
  const z = zoom > 0 ? zoom : 1;
  return {
    tolerance: toleranceMm(z),
    close_tolerance: settings.autoClose ? SNAP_PX / z : 0,
    join_tolerance: settings.joinNear ? SNAP_PX / z : 0,
    snap_angles: settings.snapAngles,
  };
}

/** Objetos de la capa con alguna parte cerca de los extremos del trazo (candidatos a unirse). */
export function neighborsNear(objects: readonly DesignObject[], layer: string, points: readonly Point[], radius: number): DesignObject[] {
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last) return [];
  const near = (b: [Point, Point], p: Point) => p[0] >= b[0][0] - radius && p[0] <= b[1][0] + radius && p[1] >= b[0][1] - radius && p[1] <= b[1][1] + radius;
  const wanted = layer.toLowerCase();
  return objects.filter((o) => {
    if (o.hidden || o.kind.type === 'image' || o.layer.toLowerCase() !== wanted) return false;
    const b = objectBounds(o);
    return b !== null && (near(b, first) || near(b, last));
  });
}

interface Stroke {
  pointerId: number;
  pointerType: string;
  filter: ReturnType<typeof createOneEuro>;
  /** Puntos filtrados en mm, los que viajan al motor. */
  world: Point[];
  /** Tinta: los mismos puntos con la presión. */
  ink: [number, number, number][];
  lastScreen: [number, number] | null;
  /** Hora de la última muestra tomada (ms): con `pointerrawupdate` evita repetir lo que ya llegó por ahí. */
  lastTs: number;
  /** Ya llegó al menos un `pointerrawupdate`: las muestras con hora ya vista (de `pointermove`) se saltan. */
  usingRaw: boolean;
}

/** Eventos que el navegador fusionó en uno solo; sin `getCoalescedEvents` (o vacío) es el propio evento. */
export function samplesOf(e: PointerEvent): PointerEvent[] {
  const list = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : [];
  return list.length > 0 ? list : [e];
}

export function createFreehandTool(d: ToolDeps) {
  let stroke: Stroke | null = null;

  const localOf = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = d.el.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };

  /** Agrega las muestras de `e` al trazo (filtradas) y repinta la tinta. */
  const addSamples = (s: Stroke, e: PointerEvent, raw = false) => {
    if (raw) s.usingRaw = true;
    for (const ev of samplesOf(e)) {
      // `pointerrawupdate` (Chromium) llega antes que `pointermove` con las mismas muestras: no se cuentan dos veces.
      if (s.usingRaw && ev.timeStamp <= s.lastTs) continue;
      s.lastTs = ev.timeStamp;
      const [rx, ry] = localOf(ev);
      const [fx, fy] = s.filter.filter(rx, ry, ev.timeStamp);
      if (s.lastScreen && Math.hypot(fx - s.lastScreen[0], fy - s.lastScreen[1]) < MIN_STEP_PX) continue;
      s.lastScreen = [fx, fy];
      const p = d.world(fx, fy);
      s.world.push(p);
      s.ink.push([p[0], p[1], ev.pressure > 0 ? ev.pressure : 0.5]);
    }
    patchInteraction({ draft: { paths: [], ink: s.ink.slice() } });
  };

  const down = (e: PointerEvent): boolean => {
    if (stroke) return true; // ya hay un trazo (otro puntero): se ignora
    if (e.pointerType === 'touch' && !useFreehandTool.getState().fingerDraws) return false;
    stroke = { pointerId: e.pointerId, pointerType: e.pointerType, filter: createOneEuro(), world: [], ink: [], lastScreen: null, lastTs: -Infinity, usingRaw: false };
    d.capture(e);
    patchInteraction({ gesture: 'freehand', hoverId: null });
    addSamples(stroke, e);
    return true;
  };

  const move = (e: PointerEvent): boolean => {
    if (!stroke) return false;
    if (e.pointerId === stroke.pointerId) addSamples(stroke, e);
    return true; // mientras hay trazo, ningún otro puntero toca el lienzo
  };

  /**
   * `pointerrawupdate` (Chromium): muestras sin esperar al cuadro, con la menor latencia posible. Solo suma
   * al trazo en curso; sin el evento (Safari, Firefox) todo sigue por `pointermove` y sus eventos fusionados.
   */
  const raw = (e: PointerEvent): boolean => {
    if (!stroke || e.pointerId !== stroke.pointerId) return false;
    addSamples(stroke, e, true);
    return true;
  };

  const cancel = () => {
    if (!stroke) return;
    d.release(stroke.pointerId);
    stroke = null;
    clearGesture();
  };

  /** Agrega el camino que devolvió el motor como objeto nuevo (un solo paso de historial). */
  const commit = (id: string, layer: string, fit: NonNullable<Awaited<ReturnType<ReturnType<typeof getApi>['freehandFit']>>>) => {
    const s = d.st();
    const obj = newVectorObject(id, layer, [fit.path]);
    s.addObjects([obj], 'canvas.draw.freehand');
    s.select([obj.id]);
  };

  const up = (e: PointerEvent): boolean => {
    if (!stroke) return false;
    if (e.pointerId !== stroke.pointerId) return true;
    const done = stroke;
    // El filtro va unos milímetros detrás del lápiz: el último punto es donde se soltó de verdad.
    const [rx, ry] = localOf(e);
    const end = d.world(rx, ry);
    const lastPt = done.world[done.world.length - 1];
    if (!lastPt || Math.hypot(end[0] - lastPt[0], end[1] - lastPt[1]) > 1e-9) {
      done.world.push(end);
      done.ink.push([end[0], end[1], 0]);
    }
    cancel();
    void finish(done);
    return true;
  };

  const finish = async (done: Stroke) => {
    if (done.world.length < 2) return;
    const s = d.st();
    const layer = pickDrawLayer(s.doc.layers, s.activeLayer);
    const options = fitOptions(s.zoom, useFreehandTool.getState());
    const neighbors = options.join_tolerance > 0 ? neighborsNear(s.doc.objects, layer, [done.world[0]!, done.world[done.world.length - 1]!], options.join_tolerance) : [];
    try {
      const fit = await getApi().freehandFit({ points: done.world, neighbors, options });
      if (!fit) return; // un punto o un trazo diminuto: nada que agregar
      const now = d.st();
      const id = uniqueId('freehand', new Set(now.doc.objects.map((o) => o.id)));
      commit(id, layer, fit);
    } catch (err) {
      d.st().notify('error', t('canvas.freehand.failed', { msg: errorMessage(err) }));
    }
  };

  return { down, move, raw, up, cancel, active: () => stroke !== null };
}

export type FreehandTool = ReturnType<typeof createFreehandTool>;
