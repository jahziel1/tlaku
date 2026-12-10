/**
 * Pulsación larga con el dedo = menú contextual (como el clic derecho). Los navegadores de Android lanzan
 * `contextmenu` solos; Safari en iPad no, así que se mide aquí: un dedo quieto 550 ms sobre el lienzo
 * lanza un `contextmenu` sintético con la misma posición, que atiende el lienzo de siempre (el mismo
 * menú de escritorio, sin código nuevo). Se cancela si el dedo se mueve, se levanta, llega un segundo
 * dedo (zoom) o el navegador ya mandó su propio `contextmenu`. El lápiz no la usa: el lápiz dibuja.
 */

export const LONG_PRESS_MS = 550;
/** Cuánto puede moverse el dedo (px) y seguir contando como «quieto». */
export const LONG_PRESS_SLOP = 10;

export interface LongPressOptions {
  delayMs?: number;
  slop?: number;
  /** Qué hacer al cumplirse; por omisión, lanza el `contextmenu` sintético sobre `el`. */
  onLongPress?: (x: number, y: number) => void;
}

/** Engancha la pulsación larga a `el`; devuelve cómo quitarla. */
export function attachLongPress(el: HTMLElement, opts: LongPressOptions = {}): () => void {
  const delay = opts.delayMs ?? LONG_PRESS_MS;
  const slop = opts.slop ?? LONG_PRESS_SLOP;
  const fire =
    opts.onLongPress ??
    ((x: number, y: number) => el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x, clientY: y })));
  let timer: ReturnType<typeof setTimeout> | null = null;
  let start: { id: number; x: number; y: number } | null = null;
  const fingers = new Set<number>();

  const cancel = () => {
    if (timer) clearTimeout(timer);
    timer = null;
    start = null;
  };
  const down = (e: PointerEvent) => {
    if (e.pointerType !== 'touch') return;
    fingers.add(e.pointerId);
    // Un segundo dedo es un zoom o un desplazamiento: no es una pulsación larga.
    if (fingers.size > 1) return cancel();
    start = { id: e.pointerId, x: e.clientX, y: e.clientY };
    timer = setTimeout(() => {
      const s = start;
      cancel();
      if (s) fire(s.x, s.y);
    }, delay);
  };
  const move = (e: PointerEvent) => {
    if (start && e.pointerId === start.id && Math.hypot(e.clientX - start.x, e.clientY - start.y) > slop) cancel();
  };
  const up = (e: PointerEvent) => {
    fingers.delete(e.pointerId);
    cancel();
  };
  // Si el navegador ya abrió su menú, la pulsación larga está atendida.
  const native = () => cancel();

  el.addEventListener('pointerdown', down, true);
  el.addEventListener('pointermove', move, true);
  el.addEventListener('pointerup', up, true);
  el.addEventListener('pointercancel', up, true);
  el.addEventListener('contextmenu', native, true);
  return () => {
    cancel();
    el.removeEventListener('pointerdown', down, true);
    el.removeEventListener('pointermove', move, true);
    el.removeEventListener('pointerup', up, true);
    el.removeEventListener('pointercancel', up, true);
    el.removeEventListener('contextmenu', native, true);
  };
}
