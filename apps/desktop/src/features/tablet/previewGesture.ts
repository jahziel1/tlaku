import { clampZoom, zoomAround, type ViewTransform } from '@/lib/viewport';

/** Un dedo en pantalla (px del lienzo). */
export interface Touch {
  x: number;
  y: number;
}

/**
 * Un dedo arrastra la vista (desplazamiento en px). Puro: `prev` y `next` son las posiciones del dedo
 * antes y después del movimiento.
 */
export function panStep(view: ViewTransform, prev: Touch, next: Touch): ViewTransform {
  return { ...view, panX: view.panX + (next.x - prev.x), panY: view.panY + (next.y - prev.y) };
}

/**
 * Dos dedos: el zoom sigue la razón de las distancias entre ellos y el punto medio arrastra la vista, de
 * modo que el punto del dibujo que estaba bajo el punto medio sigue bajo el punto medio.
 */
export function pinchStep(view: ViewTransform, prev: [Touch, Touch], next: [Touch, Touch]): ViewTransform {
  const d0 = Math.hypot(prev[0].x - prev[1].x, prev[0].y - prev[1].y);
  const d1 = Math.hypot(next[0].x - next[1].x, next[0].y - next[1].y);
  const m0 = { x: (prev[0].x + prev[1].x) / 2, y: (prev[0].y + prev[1].y) / 2 };
  const m1 = { x: (next[0].x + next[1].x) / 2, y: (next[0].y + next[1].y) / 2 };
  const factor = d0 > 1e-6 && d1 > 1e-6 ? d1 / d0 : 1;
  const zoomed = zoomAround(view, factor, m0.x, m0.y);
  return panStep(zoomed, m0, m1);
}

/** Zoom por pasos (botones + y −) alrededor del centro del lienzo. */
export function zoomStep(view: ViewTransform, factor: number, w: number, h: number): ViewTransform {
  return zoomAround(view, clampZoom(view.zoom * factor) / view.zoom, w / 2, h / 2);
}
