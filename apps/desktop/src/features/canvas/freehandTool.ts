/**
 * Herramienta «Dibujo a mano»: el lápiz (o el ratón) traza y, al soltar, el motor devuelve una
 * línea central limpia (`freehand_fit`) que se agrega como un objeto vectorial en la capa activa
 * con un solo paso de historial.
 *
 * Mientras se traza solo hay tinta en pantalla, suavizada con el filtro 1€ (`oneEuro.ts`). La
 * presión (`PointerEvent.pressure`) cambia el grosor de esa tinta y nada más: no entra en la
 * geometría. La tolerancia del ajuste sale del zoom (unos 1,5 px de pantalla), así que lo que se
 * ve es lo que queda.
 *
 * Sostener para reconocer: si el puntero se queda quieto (menos de `HOLD_MOVE_PX`) durante `HOLD_MS`
 * con el trazo en curso, el motor intenta reconocer una forma (`recognize_shape`). Si la hay, la tinta
 * se reemplaza por su vista previa; moverse la agranda o achica desde el centro (en línea, mueve el
 * extremo) y al soltar se crea la forma, con un solo paso de historial. Esc vuelve a la tinta.
 */
import { create } from 'zustand';
import { getApi } from '@/api';
import type { DesignObject, FreehandOptions, Point, RecognizedShape } from '@/api/types';
import { t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { objectBounds } from '@/lib/geometry';
import { readPref, writePref } from '@/lib/platform';
import { uniqueId } from '@/store/document';
import { clearGesture, patchInteraction } from './interaction';
import { createOneEuro } from './oneEuro';
import { moveLineEnd, nearestEnd, previewPaths, RECOGNIZED_LABEL, scaleShape, shapeObject } from './recognizedShape';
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
/** Sostener para reconocer: tiempo quieto (ms) y movimiento máximo (px de pantalla) que se tolera. */
export const HOLD_MS = 500;
export const HOLD_MOVE_PX = 4;

export interface FreehandSettings {
  /** Cierra el trazo si termina cerca de donde empezó. */
  autoClose: boolean;
  /** Pega los extremos a los extremos cercanos de otros caminos abiertos. */
  joinNear: boolean;
  /** Endereza a 0, 45 y 90° los trazos casi rectos. */
  snapAngles: boolean;
  /** El dedo también dibuja (por omisión solo mueve la vista). */
  fingerDraws: boolean;
  /** Sostener el lápiz quieto reconoce la forma del trazo (círculo, rectángulo, línea…). */
  recognizeShapes: boolean;
}

interface FreehandState extends FreehandSettings {
  patch: (p: Partial<FreehandSettings>) => void;
}

export const FREEHAND_DEFAULTS: FreehandSettings = { autoClose: true, joinNear: false, snapAngles: false, fingerDraws: false, recognizeShapes: true };

/** Ajustes que se recuerdan entre sesiones (en el navegador de este dispositivo, también en la tablet). */
const REMEMBERED = ['fingerDraws', 'recognizeShapes'] as const satisfies readonly (keyof FreehandSettings)[];

function remembered(): Partial<FreehandSettings> {
  const out: Partial<FreehandSettings> = {};
  for (const key of REMEMBERED) {
    const v = readPref(`freehand.${key}`);
    if (v === '1' || v === '0') out[key] = v === '1';
  }
  return out;
}

export const useFreehandTool = create<FreehandState>()((set) => ({
  ...FREEHAND_DEFAULTS,
  ...remembered(),
  patch: (p) => {
    for (const key of REMEMBERED) {
      const v = p[key];
      if (v !== undefined) writePref(`freehand.${key}`, v ? '1' : '0');
    }
    set(p);
  },
}));

/** Tolerancia del ajuste (mm) para el zoom actual (px por mm). */
export function toleranceMm(zoom: number): number {
  const mm = FIT_PX / (zoom > 0 ? zoom : 1);
  return Math.min(MAX_TOL_MM, Math.max(MIN_TOL_MM, mm));
}

/** Opciones del motor para el zoom y los ajustes dados. */
export function fitOptions(zoom: number, settings: Pick<FreehandSettings, 'autoClose' | 'joinNear' | 'snapAngles'> & Partial<FreehandSettings>): FreehandOptions {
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
  /** Dónde (px de pantalla) empezó la espera de la pausa y el temporizador que la mide. */
  holdAnchor: [number, number];
  holdTimer: ReturnType<typeof setTimeout> | null;
  /** Cuenta de movimientos: una respuesta del motor de otro momento se descarta. */
  moveSeq: number;
  /** Esc devolvió la tinta: este trazo ya no intenta reconocer. */
  recognizeOff: boolean;
  /** La forma reconocida mientras el puntero sigue apoyado (vista previa en pantalla). */
  shape: ShapePreview | null;
}

/** Vista previa de una forma reconocida y cómo se ajusta con el puntero. */
interface ShapePreview {
  /** Lo que devolvió el motor. */
  base: RecognizedShape;
  /** Lo que se ve y se creará al soltar. */
  current: RecognizedShape;
  /** Dónde estaba el puntero (mm) al reconocerse. */
  anchor: Point;
  /** Línea: extremo que sigue al puntero. */
  end: number;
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

  const clearHold = (s: Stroke) => {
    if (s.holdTimer !== null) clearTimeout(s.holdTimer);
    s.holdTimer = null;
  };

  /** Empieza a contar la pausa desde la posición (px del lienzo) `rx, ry`. */
  const armHold = (s: Stroke, rx: number, ry: number) => {
    clearHold(s);
    s.holdAnchor = [rx, ry];
    s.moveSeq++;
    if (s.recognizeOff || s.shape || !useFreehandTool.getState().recognizeShapes) return;
    s.holdTimer = setTimeout(() => void recognize(s), HOLD_MS);
  };

  const showShape = (s: Stroke) => {
    if (s.shape) patchInteraction({ draft: { paths: previewPaths(s.shape.current) } });
  };

  /** Pausa cumplida: pide al motor la forma del trazo; si hay, la tinta pasa a ser su vista previa. */
  const recognize = async (s: Stroke) => {
    s.holdTimer = null;
    if (stroke !== s || s.shape || s.recognizeOff || !useFreehandTool.getState().recognizeShapes || s.world.length < 2) return;
    const seq = s.moveSeq;
    let rec: RecognizedShape | null;
    try {
      rec = await getApi().recognizeShape({ points: s.world.slice() });
    } catch {
      return; // sin reconocimiento el trazo sigue su camino normal
    }
    if (!rec || stroke !== s || s.shape || s.recognizeOff || s.moveSeq !== seq) return;
    const anchor = d.world(s.holdAnchor[0], s.holdAnchor[1]);
    s.shape = { base: rec, current: rec, anchor, end: rec.kind === 'line' ? nearestEnd(rec, anchor) : 0 };
    showShape(s);
  };

  /** Con la forma a la vista, el puntero la ajusta: tamaño desde el centro, o el extremo de la línea. */
  const adjustShape = (s: Stroke, e: { clientX: number; clientY: number }) => {
    const sh = s.shape;
    if (!sh) return;
    const [rx, ry] = localOf(e);
    const p = d.world(rx, ry);
    if (sh.base.kind === 'line') {
      sh.current = moveLineEnd(sh.base, sh.end, [p[0] - sh.anchor[0], p[1] - sh.anchor[1]]);
    } else {
      const was = Math.hypot(sh.anchor[0] - sh.base.center[0], sh.anchor[1] - sh.base.center[1]);
      const now = Math.hypot(p[0] - sh.base.center[0], p[1] - sh.base.center[1]);
      sh.current = scaleShape(sh.base, was > 1e-6 ? Math.max(0.02, now / was) : 1);
    }
    showShape(s);
  };

  /** Esc con la forma a la vista: vuelve a la tinta (y este trazo ya no reconoce). `true` si había forma. */
  const revertShape = (): boolean => {
    if (!stroke?.shape) return false;
    stroke.shape = null;
    stroke.recognizeOff = true;
    patchInteraction({ draft: { paths: [], ink: stroke.ink.slice() } });
    return true;
  };

  /** Agrega las muestras de `e` al trazo (filtradas) y repinta la tinta. */
  const addSamples = (s: Stroke, e: PointerEvent, raw = false) => {
    if (raw) s.usingRaw = true;
    for (const ev of samplesOf(e)) {
      // `pointerrawupdate` (Chromium) llega antes que `pointermove` con las mismas muestras: no se cuentan dos veces.
      if (s.usingRaw && ev.timeStamp <= s.lastTs) continue;
      s.lastTs = ev.timeStamp;
      const [rx, ry] = localOf(ev);
      if (Math.hypot(rx - s.holdAnchor[0], ry - s.holdAnchor[1]) >= HOLD_MOVE_PX) armHold(s, rx, ry);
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
    stroke = {
      pointerId: e.pointerId, pointerType: e.pointerType, filter: createOneEuro(), world: [], ink: [], lastScreen: null, lastTs: -Infinity, usingRaw: false,
      holdAnchor: [0, 0], holdTimer: null, moveSeq: 0, recognizeOff: false, shape: null,
    };
    d.capture(e);
    patchInteraction({ gesture: 'freehand', hoverId: null });
    const [lx, ly] = localOf(e);
    armHold(stroke, lx, ly);
    addSamples(stroke, e);
    return true;
  };

  const move = (e: PointerEvent): boolean => {
    if (!stroke) return false;
    if (e.pointerId === stroke.pointerId) {
      if (stroke.shape) adjustShape(stroke, e);
      else addSamples(stroke, e);
    }
    return true; // mientras hay trazo, ningún otro puntero toca el lienzo
  };

  /**
   * `pointerrawupdate` (Chromium): muestras sin esperar al cuadro, con la menor latencia posible. Solo suma
   * al trazo en curso; sin el evento (Safari, Firefox) todo sigue por `pointermove` y sus eventos fusionados.
   */
  const raw = (e: PointerEvent): boolean => {
    if (!stroke || e.pointerId !== stroke.pointerId) return false;
    if (!stroke.shape) addSamples(stroke, e, true);
    return true;
  };

  const cancel = () => {
    if (!stroke) return;
    clearHold(stroke);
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

  /** Crea la forma reconocida (un solo paso de historial). `false` si quedó sin tamaño. */
  const commitShape = (rec: RecognizedShape): boolean => {
    const s = d.st();
    const layer = pickDrawLayer(s.doc.layers, s.activeLayer);
    const obj = shapeObject(rec, uniqueId(rec.kind, new Set(s.doc.objects.map((o) => o.id))), layer);
    if (!obj) return false;
    s.addObjects([obj], RECOGNIZED_LABEL[rec.kind]);
    s.select([obj.id]);
    return true;
  };

  const up = (e: PointerEvent): boolean => {
    if (!stroke) return false;
    if (e.pointerId !== stroke.pointerId) return true;
    const done = stroke;
    if (done.shape) {
      adjustShape(done, e);
      const rec = done.shape.current;
      cancel();
      if (!commitShape(rec)) void finish(done);
      return true;
    }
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

  return { down, move, raw, up, cancel, revertShape, active: () => stroke !== null };
}

export type FreehandTool = ReturnType<typeof createFreehandTool>;
