import type { VariableText } from '@/api/types';
import { rowAt } from './rows';

/**
 * Filas «hechas» (mejora 14): las filas del CSV principal que ya se grabaron bien. Se guardan en el proyecto
 * (`VariableText.done_rows`, desde 0, ordenadas y sin repetir), nunca en el CSV. Con `skip_done` las filas
 * hechas se saltan al elegir qué filas salen (ver `selectRows`).
 */

/** Une dos listas ordenadas y sin repetir de filas en una sola, también ordenada y sin repetir. */
function mergeSorted(a: readonly number[], b: readonly number[]): number[] {
  const out: number[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    const x = i < a.length ? a[i]! : Infinity;
    const y = j < b.length ? b[j]! : Infinity;
    const v = Math.min(x, y);
    if (x === v) i++;
    if (y === v) j++;
    if (out[out.length - 1] !== v) out.push(v);
  }
  return out;
}

/** Ordena y quita repetidos y valores que no son filas (negativos, no enteros). */
export function cleanRows(rows: Iterable<number>): number[] {
  return [...new Set([...rows].filter((r) => Number.isInteger(r) && r >= 0))].sort((a, b) => a - b);
}

/** La lista de hechas con `rows` agregadas. Devuelve la misma lista si no cambia nada. */
export function markRows(done: readonly number[], rows: Iterable<number>): readonly number[] {
  const add = cleanRows(rows);
  if (add.length === 0) return done;
  const merged = mergeSorted(done, add);
  return merged.length === done.length ? done : merged;
}

/** La lista de hechas sin `rows`. Devuelve la misma lista si no cambia nada. */
export function unmarkRows(done: readonly number[], rows: Iterable<number>): readonly number[] {
  const drop = new Set(rows);
  const kept = done.filter((r) => !drop.has(r));
  return kept.length === done.length ? done : kept;
}

export function isDone(vt: Pick<VariableText, 'done_rows'>, row: number): boolean {
  const done = vt.done_rows ?? [];
  let lo = 0;
  let hi = done.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (done[mid]! < row) lo = mid + 1;
    else hi = mid;
  }
  return done[lo] === row;
}

/**
 * Filas que consume un trabajo que parte de la fila actual y toma `span` filas (con «una copia por fila»,
 * una por copia): van por la lista de filas elegidas si la hay, y las que ya no existen en el CSV se descartan.
 */
export function jobRows(csvRow: number, span: number, picked: readonly number[] | null, total: number): number[] {
  const out: number[] = [];
  for (let k = 0; k < Math.max(1, span); k++) {
    const r = rowAt(picked, csvRow, k);
    if (r !== null && r >= 0 && r < total) out.push(r);
  }
  return out;
}
