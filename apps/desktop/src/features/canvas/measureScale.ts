/**
 * «Escalar a…»: con una medida hecha en el lienzo (herramienta Medir), el usuario escribe cuánto mide en
 * realidad y la selección (o todo el diseño, si no hay selección) se escala por el factor real / medida,
 * desde el centro de lo que se escala. Es un solo paso de historial. Sirve para calcar una foto: se mide
 * algo de la foto cuya longitud real se conoce y todo queda a escala.
 */
import type { Point } from '@/api/types';
import { MM_PER_INCH, type LengthUnit } from '@/lib/units';
import { useStore } from '@/store';
import { objectsByIds } from '@/store/objectIndex';
import { patchInteraction, useInteraction } from './interaction';
import { measureBetween } from './measure';
import { boundsOf, scaleAbout } from './transform';

/** Una medida más corta que esto (mm) no sirve de referencia. */
export const MIN_MEASURE_MM = 0.01;

/** Largo de la línea de medida (mm), o `null` si no hay una línea (nada medido, o se hizo clic en una forma). */
export function measuredLength(): number | null {
  const m = useInteraction.getState().measure;
  if (!m || m.objectId) return null;
  const len = measureBetween(m.a, m.b).distance;
  return len >= MIN_MEASURE_MM ? len : null;
}

/** Lee un número como lo escribe el teclado decimal (coma o punto); `null` si no es un número mayor que cero. */
export function parseLength(text: string, unit: LengthUnit = 'mm'): number | null {
  const clean = text.trim().replace(',', '.');
  if (!/^(\d+\.?\d*|\.\d+)$/.test(clean)) return null;
  const n = Number(clean);
  if (!Number.isFinite(n) || n <= 0) return null;
  return unit === 'in' ? n * MM_PER_INCH : n;
}

/** Qué se escalaría: la selección sin bloqueados, o todo el diseño sin bloqueados si no hay selección. */
export function scaleTargets(): string[] {
  const s = useStore.getState();
  const pool = s.selectedIds.length > 0 ? objectsByIds(s.doc.objects, s.selectedIds) : s.doc.objects;
  return pool.filter((o) => !o.locked).map((o) => o.id);
}

/**
 * Escala lo apuntado para que la medida hecha valga `realMm`. Devuelve el factor aplicado, o `null` si no
 * hay medida, no hay nada que escalar o el valor no sirve. La línea de medida se escala con el diseño para
 * que siga leyendo el valor real.
 */
export function scaleToMeasure(realMm: number): number | null {
  const measured = measuredLength();
  if (measured === null || !(realMm > 0)) return null;
  const ids = scaleTargets();
  const s = useStore.getState();
  const frame = boundsOf(objectsByIds(s.doc.objects, ids));
  if (ids.length === 0 || !frame) return null;
  const k = realMm / measured;
  const center: Point = [(frame[0][0] + frame[1][0]) / 2, (frame[0][1] + frame[1][1]) / 2];
  s.transformObjects(ids, scaleAbout(center, k, k), undefined, 'canvas.measure.scaleHistory');
  const m = useInteraction.getState().measure;
  if (m) {
    const grow = (p: Point): Point => [center[0] + (p[0] - center[0]) * k, center[1] + (p[1] - center[1]) * k];
    patchInteraction({ measure: { ...m, a: grow(m.a), b: grow(m.b) } });
  }
  return k;
}
