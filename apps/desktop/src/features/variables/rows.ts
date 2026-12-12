import type { CsvTable, VariableText } from '@/api/types';
import { t } from '@/i18n';
import { csvColumnIndex } from './columns';

/**
 * Qué filas del CSV principal salen (mejora 14): un rango o una lista («5-20», «3, 7, 9-12», «5-», «-20»,
 * desde 1) y, si se pide, saltando las filas donde una columna está vacía. La fila actual (`csv_row`) sigue
 * siendo una fila real del CSV; con una selección, «la siguiente fila» es la siguiente de la lista.
 */

export type RowsErrorCode = 'syntax' | 'reversed' | 'zero' | 'beyond' | 'noColumn' | 'empty' | 'allDone';

export interface RowsError {
  code: RowsErrorCode;
  /** Trozo que se queja (un elemento de la lista, un número, una columna). */
  detail: string;
}

export type RowsResult = { ok: true; rows: number[] | null } | { ok: false; error: RowsError };

const fail = (code: RowsErrorCode, detail: string): RowsResult => ({ ok: false, error: { code, detail } });

/**
 * Lee el texto de filas. `total` = cuántas filas tiene el CSV (`null` = aún no se conoce: solo se revisa la
 * sintaxis). Devuelve las filas (0 = la primera de datos) sin repetir y en orden, o `null` si no se limita
 * ninguna (texto vacío).
 */
export function parseRowSpec(spec: string, total: number | null): RowsResult {
  const items = spec
    .split(/[,;]/)
    .map((s) => s.trim())
    .filter((s) => s !== '');
  if (items.length === 0) return { ok: true, rows: null };
  const wanted = new Set<number>();
  for (const item of items) {
    const single = /^(\d+)$/.exec(item);
    const range = /^(\d*)\s*[-–]\s*(\d*)$/.exec(item);
    let from: number;
    let to: number;
    let explicitTo = true;
    if (single) {
      from = to = Number(single[1]);
    } else if (range && (range[1] !== '' || range[2] !== '')) {
      from = range[1] === '' ? 1 : Number(range[1]);
      explicitTo = range[2] !== '';
      to = explicitTo ? Number(range[2]) : (total ?? from);
    } else {
      return fail('syntax', item);
    }
    if (from < 1 || to < 1) return fail('zero', item);
    if (from > to && explicitTo) return fail('reversed', item);
    if (total !== null && (from > total || (explicitTo && to > total))) return fail('beyond', String(explicitTo ? Math.max(from, to) : from));
    if (total === null) continue;
    for (let r = from; r <= to; r++) wanted.add(r - 1);
  }
  if (total === null) return { ok: true, rows: null };
  return { ok: true, rows: [...wanted].sort((a, b) => a - b) };
}

/**
 * Las filas que salen según los ajustes del documento y la tabla leída: `rows: null` = todas. Sin tabla no se
 * puede resolver el rango (se devuelve `null` salvo que el texto esté mal escrito).
 */
export function selectRows(
  vt: Pick<VariableText, 'row_filter' | 'skip_empty'> & Partial<Pick<VariableText, 'skip_done' | 'done_rows'>>,
  table: CsvTable | null,
): RowsResult {
  const spec = (vt.row_filter ?? '').trim();
  const skip = (vt.skip_empty ?? '').trim();
  const parsed = parseRowSpec(spec, table ? table.rows.length : null);
  if (!parsed.ok) return parsed;
  if (!table) return parsed;
  let rows = parsed.rows;
  if (skip !== '') {
    const col = csvColumnIndex(table, skip);
    if (col < 0) return fail('noColumn', skip);
    const base = rows ?? table.rows.map((_, i) => i);
    rows = base.filter((r) => (table.rows[r]?.[col] ?? '').trim() !== '');
  }
  if (rows !== null && rows.length === 0) return fail('empty', spec);
  // Saltar las filas ya hechas (marcadas en el proyecto): si no queda ninguna, se avisa y nada sale.
  if (vt.skip_done && (vt.done_rows?.length ?? 0) > 0 && table.rows.length > 0) {
    const done = new Set(vt.done_rows);
    const before = rows ?? table.rows.map((_, i) => i);
    rows = before.filter((r) => !done.has(r));
    if (rows.length === 0) return fail('allDone', spec);
  }
  return { ok: true, rows };
}

/** Primera posición de `rows` cuya fila es `>= current` (la fila actual que no está en la lista salta a la siguiente). */
export function lowerBound(rows: readonly number[], current: number): number {
  let lo = 0;
  let hi = rows.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (rows[mid]! < current) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/**
 * Fila (desde 0) que le toca al paso `offset` a partir de la fila actual: con una selección, la que está
 * `offset` lugares después en la lista; sin ella, `current + offset`. `null` si la lista se acabó.
 */
export function rowAt(rows: readonly number[] | null | undefined, current: number, offset: number): number | null {
  if (!rows) return current + offset;
  return rows[lowerBound(rows, current) + offset] ?? null;
}

/** La fila elegida que sigue a `current` (la siguiente de la lista), o `null` si no hay. */
export function nextRow(rows: readonly number[], current: number): number | null {
  return rows.find((r) => r > current) ?? null;
}

/** La fila elegida anterior a `current`, o `null` si no hay. */
export function prevRow(rows: readonly number[], current: number): number | null {
  for (let i = rows.length - 1; i >= 0; i--) if (rows[i]! < current) return rows[i]!;
  return null;
}

/** Filas que quedan por salir desde la fila actual (contándola). */
export function rowsRemaining(rows: readonly number[] | null, current: number, total: number): number {
  return rows ? rows.length - lowerBound(rows, current) : Math.max(0, total - current);
}

/** Texto para el usuario de un error de la selección de filas. */
export function rowsErrorMessage(e: RowsError): string {
  return t(`variables.rows.err.${e.code}`, { detail: e.detail });
}
