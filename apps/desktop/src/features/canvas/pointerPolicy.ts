/**
 * Quién hace qué según el tipo de puntero (`pointerType`):
 *  - ratón y trackpad: nada cambia, todo pasa a las herramientas;
 *  - lápiz (`pen`): dibuja y selecciona como el ratón;
 *  - dedo (`touch`): un dedo se comporta como el ratón, salvo con «Dibujo a mano» (donde mueve la
 *    vista para no dejar trazos por apoyar la mano); dos dedos mueven y hacen zoom a la vez y
 *    cancelan lo que el primer dedo hubiera empezado;
 *  - mientras haya un lápiz apoyado se ignoran los toques (la palma), y si el lápiz llega con
 *    toques ya en curso, estos se cancelan y se ignoran hasta que se levanten.
 *
 * El núcleo no toca el DOM: `handle` dice si el evento debe tragarse (no llegar a las herramientas).
 * `usePointerPolicy` lo conecta al área del lienzo en fase de captura.
 */
import { useEffect, type RefObject } from 'react';
import { useStore } from '@/store';
import { useFreehandTool } from './freehandTool';
import { cancelAllGestures } from './interaction';

export type PointerPhase = 'down' | 'move' | 'up' | 'cancel';

/** Lo que la política necesita de un evento: posición local al lienzo (px). */
export interface PolicyPointer {
  id: number;
  type: string;
  x: number;
  y: number;
}

export interface PolicyDeps {
  /** ¿Un solo dedo mueve la vista (en lugar de actuar como ratón)? */
  fingerPans: () => boolean;
  panBy: (dx: number, dy: number) => void;
  zoomAt: (factor: number, x: number, y: number) => void;
  /** Cancela el gesto de herramienta que haya empezado (un dedo que resultó ser parte de un zoom, una palma). */
  cancelGesture: () => void;
}

type TouchMode = 'tool' | 'pan' | 'zoom' | 'ignored';
interface Touch {
  x: number;
  y: number;
  mode: TouchMode;
}

export interface PointerPolicy {
  /** `true` si el evento debe tragarse y no llegar a las herramientas. */
  handle(phase: PointerPhase, p: PolicyPointer): boolean;
  /** Hay un lápiz apoyado. */
  penDown(): boolean;
}

export function createPointerPolicy(deps: PolicyDeps): PointerPolicy {
  const touches = new Map<number, Touch>();
  const pens = new Set<number>();
  /** Centro y separación de los dos dedos en el último paso del zoom. */
  let prev: { cx: number; cy: number; d: number } | null = null;

  const zoomers = () => [...touches.values()].filter((t) => t.mode === 'zoom');
  const measure = () => {
    const [a, b] = zoomers();
    if (!a || !b) return null;
    return { cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2, d: Math.hypot(a.x - b.x, a.y - b.y) };
  };

  const handle = (phase: PointerPhase, p: PolicyPointer): boolean => {
    if (p.type === 'pen') {
      if (phase === 'down') {
        if (touches.size > 0) {
          deps.cancelGesture();
          for (const t of touches.values()) t.mode = 'ignored';
          prev = null;
        }
        pens.add(p.id);
      } else if (phase === 'up' || phase === 'cancel') {
        pens.delete(p.id);
      }
      return false;
    }
    if (p.type !== 'touch') return false;

    if (phase === 'down') {
      if (pens.size > 0) {
        touches.set(p.id, { x: p.x, y: p.y, mode: 'ignored' });
        return true;
      }
      const live = [...touches.values()].filter((t) => t.mode !== 'ignored');
      if (live.length === 0) {
        const mode: TouchMode = deps.fingerPans() ? 'pan' : 'tool';
        touches.set(p.id, { x: p.x, y: p.y, mode });
        return mode === 'pan';
      }
      if (live.length === 1) {
        // Segundo dedo: empieza el zoom y lo que hiciera el primero como herramienta se descarta.
        const first = live[0]!;
        if (first.mode === 'tool') deps.cancelGesture();
        first.mode = 'zoom';
        touches.set(p.id, { x: p.x, y: p.y, mode: 'zoom' });
        prev = measure();
        return true;
      }
      touches.set(p.id, { x: p.x, y: p.y, mode: 'ignored' }); // tercer dedo y siguientes
      return true;
    }

    const t = touches.get(p.id);
    if (!t) return false;

    if (phase === 'move') {
      const dx = p.x - t.x;
      const dy = p.y - t.y;
      t.x = p.x;
      t.y = p.y;
      if (t.mode === 'pan') deps.panBy(dx, dy);
      if (t.mode === 'zoom') {
        const now = measure();
        if (now && prev) {
          deps.panBy(now.cx - prev.cx, now.cy - prev.cy);
          if (prev.d > 1 && now.d > 1) deps.zoomAt(now.d / prev.d, now.cx, now.cy);
        }
        prev = now;
      }
      return t.mode !== 'tool';
    }

    // up / cancel
    touches.delete(p.id);
    if (t.mode === 'zoom') {
      // El dedo que queda no debe saltar a «ratón» a mitad de camino: se ignora hasta que se levante.
      for (const rest of zoomers()) rest.mode = 'ignored';
      prev = null;
    }
    return t.mode !== 'tool';
  };

  return { handle, penDown: () => pens.size > 0 };
}

/** Conecta la política al área del lienzo: va en captura para llegar antes que las herramientas. */
export function usePointerPolicy(areaRef: RefObject<HTMLElement | null>, canvasRef: RefObject<HTMLCanvasElement | null>): void {
  useEffect(() => {
    const el = areaRef.current;
    const canvas = canvasRef.current;
    if (!el || !canvas) return;
    const policy = createPointerPolicy({
      fingerPans: () => useStore.getState().activeTool === 'freehand' && !useFreehandTool.getState().fingerDraws,
      panBy: (dx, dy) => useStore.getState().panBy(dx, dy),
      zoomAt: (factor, x, y) => useStore.getState().zoomAt(factor, x, y),
      cancelGesture: cancelAllGestures,
    });
    const listener = (phase: PointerPhase) => (e: PointerEvent) => {
      // Solo lo que empieza sobre el lienzo (no sobre las barras flotantes); lo demás se sigue por su id.
      if (phase === 'down' && e.target !== canvas) return;
      const r = el.getBoundingClientRect();
      if (policy.handle(phase, { id: e.pointerId, type: e.pointerType, x: e.clientX - r.left, y: e.clientY - r.top })) {
        e.stopImmediatePropagation();
        e.preventDefault();
      }
    };
    const handlers = {
      pointerdown: listener('down'),
      pointermove: listener('move'),
      pointerup: listener('up'),
      pointercancel: listener('cancel'),
    };
    for (const [type, fn] of Object.entries(handlers)) el.addEventListener(type, fn as EventListener, true);
    return () => {
      for (const [type, fn] of Object.entries(handlers)) el.removeEventListener(type, fn as EventListener, true);
    };
  }, [areaRef, canvasRef]);
}
