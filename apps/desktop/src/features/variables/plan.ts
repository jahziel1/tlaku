import type { CsvTable, Document } from '@/api/types';
import { jobSpans, usesCsvRows, variableTexts } from './advance';
import { variableTextOf } from './defaults';
import { hasLayerVars } from './layerVars';
import { rowAt, rowsRemaining, selectRows, type RowsError } from './rows';

/** Lo que el próximo trabajo grabará con datos variables: cuántas piezas y qué filas (para el diálogo de inicio). */
export interface JobPlan {
  /** Piezas (copias de la etiqueta) que salen en este trabajo. */
  pieces: number;
  /** ¿El trabajo lee filas del CSV? */
  usesRows: boolean;
  /** Primera y última fila del CSV que salen (desde 1); `null` si no se leen filas o el CSV no está cargado. */
  firstRow: number | null;
  lastRow: number | null;
  /** Texto de las filas elegidas (vacío = todas). */
  filter: string;
  /** Se saltan las filas marcadas como hechas. */
  skipDone: boolean;
  /** Filas que salen en total según la selección (`null` = no se conoce o no hay CSV). */
  selected: number | null;
  /** Filas por salir desde la fila actual, contándola (`null` = no se conoce). */
  remaining: number | null;
  /** El trabajo pide más piezas que filas quedan: el envío se bloqueará. */
  short: boolean;
  /** La selección de filas está mal: el envío se bloqueará. */
  error: RowsError | null;
  /** Capas que toman potencia o velocidad del CSV. */
  layerVars: boolean;
}

/**
 * Plan del próximo trabajo con datos variables, o `null` si el diseño no usa variables (nada que decir).
 * `table` es el CSV principal ya leído (`null` si no se cargó).
 */
export function jobPlan(doc: Document, table: CsvTable | null): JobPlan | null {
  const layerVars = hasLayerVars(doc);
  if (variableTexts(doc).length === 0 && !layerVars) return null;
  const vt = variableTextOf(doc);
  const spans = jobSpans(doc);
  const usesRows = usesCsvRows(doc);
  const pieces = Math.max(spans.serial, spans.row);
  const filter = vt.row_filter.trim();
  if (!usesRows || !table) {
    return { pieces, usesRows, firstRow: null, lastRow: null, filter, skipDone: vt.skip_done, selected: null, remaining: null, short: false, error: null, layerVars };
  }
  const sel = selectRows(vt, table);
  if (!sel.ok) {
    return { pieces, usesRows, firstRow: null, lastRow: null, filter, skipDone: vt.skip_done, selected: null, remaining: null, short: false, error: sel.error, layerVars };
  }
  const total = table.rows.length;
  const remaining = rowsRemaining(sel.rows, vt.csv_row, total);
  const first = rowAt(sel.rows, vt.csv_row, 0);
  const last = rowAt(sel.rows, vt.csv_row, spans.row - 1);
  const firstOk = first !== null && first < total;
  const lastOk = last !== null && last < total;
  return {
    pieces,
    usesRows,
    firstRow: firstOk ? first + 1 : null,
    lastRow: lastOk ? last + 1 : null,
    filter,
    skipDone: vt.skip_done,
    selected: sel.rows ? sel.rows.length : total,
    remaining,
    short: spans.row > remaining,
    error: null,
    layerVars,
  };
}
