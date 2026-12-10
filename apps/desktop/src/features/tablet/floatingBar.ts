/**
 * Dónde poner la barra flotante de la selección sin tapar el objeto. Es geometría pura (px del área del
 * lienzo, origen arriba a la izquierda): la barra va **debajo** de la selección si cabe (el pulgar y la
 * mano no tapan lo que se mira), si no **arriba**, si no a un lado; y si el objeto ocupa casi toda el
 * área, pegada al borde de abajo (no hay sitio que no tape algo).
 */

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface BarPlacement {
  left: number;
  top: number;
  side: 'below' | 'above' | 'right' | 'left' | 'inside';
}

/** Separación entre la selección y la barra (px). */
export const BAR_GAP = 14;
/** Margen mínimo con el borde del área (px). */
export const BAR_MARGIN = 8;

const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));

export function placeFloatingBar(sel: Box, bar: { w: number; h: number }, area: { w: number; h: number }): BarPlacement {
  const cx = (sel.left + sel.right) / 2;
  const cy = (sel.top + sel.bottom) / 2;
  const x = clamp(cx - bar.w / 2, BAR_MARGIN, area.w - bar.w - BAR_MARGIN);
  const y = clamp(cy - bar.h / 2, BAR_MARGIN, area.h - bar.h - BAR_MARGIN);
  const below = sel.bottom + BAR_GAP;
  if (below + bar.h <= area.h - BAR_MARGIN) return { left: x, top: below, side: 'below' };
  const above = sel.top - BAR_GAP - bar.h;
  if (above >= BAR_MARGIN) return { left: x, top: above, side: 'above' };
  const right = sel.right + BAR_GAP;
  if (right + bar.w <= area.w - BAR_MARGIN) return { left: right, top: y, side: 'right' };
  const left = sel.left - BAR_GAP - bar.w;
  if (left >= BAR_MARGIN) return { left, top: y, side: 'left' };
  return { left: x, top: Math.max(BAR_MARGIN, area.h - bar.h - BAR_MARGIN), side: 'inside' };
}

/** ¿Se cruzan las dos cajas? (para las pruebas: la barra no debe tapar la selección salvo en `inside`). */
export function overlaps(a: Box, b: Box): boolean {
  return a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
}
