import type { CsvTable, DesignObject, Document, VariableText } from '@/api/types';
import type { StoreApi } from 'zustand';
import type { AppState } from '@/store';
import { useVariablesUi } from './context';
import { variableTextOf } from './defaults';
import { jobRows, markRows } from './done';
import { hasLayerVars, maxCopyOffset } from './layerVars';
import { rowAt, selectRows } from './rows';
import { usesCsv, variablesOf } from './syntax';
import { hasObjectVariables, objectTemplates } from './varObjects';

/** Objetos del documento que usan variables: textos, imágenes variables y códigos variables. */
export function variableTexts(doc: Pick<Document, 'objects'>): DesignObject[] {
  return doc.objects.filter(hasObjectVariables);
}

/** ¿El trabajo lee filas del CSV? (textos, imágenes o códigos con `{csv:...}`/`{fila}`, o ajustes de capa desde el CSV.) */
export function usesCsvRows(doc: Document): boolean {
  return hasLayerVars(doc) || doc.objects.some((o) => objectTemplates(o).some(usesCsv));
}

/**
 * Cuántos pasos consume un trabajo: 1 más el mayor desplazamiento (`@N`) de las variables de
 * serie, y de las de CSV por separado. Con "una copia por fila" (N copias con `@0` a `@N-1`),
 * el trabajo gasta N números y N filas. Mínimo 1.
 */
export function jobSpans(doc: Pick<Document, 'objects'> & Partial<Pick<Document, 'layers' | 'variable_text'>>): { serial: number; row: number } {
  let serial = 1;
  let row = 1;
  for (const o of doc.objects) {
    for (const template of objectTemplates(o)) {
      for (const v of variablesOf(template)) {
        if (v.name === 'serial') serial = Math.max(serial, 1 + v.offset);
        else if (v.name === 'csv' || v.name === 'row') row = Math.max(row, 1 + v.offset);
      }
    }
  }
  // Con ajustes de capa desde el CSV, también las copias sin variables (un contorno fijo) gastan su fila.
  if (doc.layers && hasLayerVars({ layers: doc.layers, variable_text: doc.variable_text })) row = Math.max(row, 1 + maxCopyOffset({ objects: doc.objects, variable_text: doc.variable_text }));
  return { serial, row };
}

/**
 * Ajustes después de un trabajo: la serie sube `serial_step` por paso y la fila del CSV, una por
 * paso (solo si hay CSV). Con `rowCount` conocido, la fila se detiene en `rowCount` (pasada la
 * última): el siguiente trabajo avisa que se acabó el CSV en vez de repetir la última etiqueta.
 */
export function advanceSettings(
  vt: VariableText,
  spans: { serial: number; row: number } = { serial: 1, row: 1 },
  rowCount: number | null = null,
  /** Filas elegidas (ver `rows.ts`): la fila avanza por la lista y, al acabarla, pasa de la última fila del CSV. */
  rows: readonly number[] | null = null,
): VariableText {
  const stepped = rows ? (rowAt(rows, vt.csv_row, spans.row) ?? Math.max(rowCount ?? 0, vt.csv_row + 1)) : vt.csv_row + spans.row;
  const row = vt.csv_path === null ? vt.csv_row : stepped;
  return {
    ...vt,
    serial: Number(vt.serial) + Number(vt.serial_step) * spans.serial,
    csv_row: rowCount === null ? row : Math.min(row, Math.max(rowCount, vt.csv_row)),
  };
}

/** ¿La fila actual ya pasó la última del CSV (o la última de las filas elegidas)? */
export function atCsvEnd(vt: VariableText, rowCount: number | null, rows: readonly number[] | null = null): boolean {
  if (vt.csv_path === null || rowCount === null) return false;
  return vt.csv_row >= rowCount || (rows !== null && rows.length > 0 && vt.csv_row > rows[rows.length - 1]!);
}

/** Tabla del CSV principal cargada para el documento actual (`null` si no se conoce). */
export function loadedTable(vt: VariableText): CsvTable | null {
  const { csv } = useVariablesUi.getState();
  return vt.csv_path !== null && csv.path === vt.csv_path ? csv.table : null;
}

/** Filas elegidas del documento con la tabla cargada (`null` = todas o sin tabla). */
export function loadedSelection(vt: VariableText): number[] | null {
  const r = selectRows(vt, loadedTable(vt));
  return r.ok ? r.rows : null;
}

/** Filas del CSV cargado para el documento actual (`null` si no se conoce). */
export function loadedRowCount(vt: VariableText): number | null {
  const { csv } = useVariablesUi.getState();
  return vt.csv_path !== null && csv.path === vt.csv_path && csv.table ? csv.table.rows.length : null;
}

/**
 * Se llama cuando un trabajo termina bien (evento `finished`): si el documento tiene textos
 * variables y el avance automático está encendido, avanza la serie y la fila con un paso de
 * deshacer. Avisa si el CSV se acabó. Devuelve si cambió algo.
 */
export function advanceAfterJob(store: Pick<StoreApi<AppState>, 'getState'>): boolean {
  const s = store.getState();
  const vt = variableTextOf(s.doc);
  if (variableTexts(s.doc).length === 0 && !hasLayerVars(s.doc)) return false;
  const rows = loadedRowCount(vt);
  const picked = loadedSelection(vt);
  const spans = jobSpans(s.doc);
  // Las filas que acaba de grabar el trabajo quedan marcadas «hechas» (en el proyecto, no en el CSV). Se
  // calculan con la selección de antes de marcar, y valen aunque el avance automático esté apagado.
  const done = rows !== null && usesCsvRows(s.doc) ? markRows(vt.done_rows, jobRows(vt.csv_row, spans.row, picked, rows)) : vt.done_rows;
  const advanced = vt.advance_after_job ? advanceSettings(vt, spans, rows, picked) : vt;
  const next = done === vt.done_rows ? advanced : { ...advanced, done_rows: [...done] };
  if (next === vt) return false;
  s.applyDocChange('variables.history.advance', (doc) => ({ ...doc, variable_text: next }));
  if (vt.advance_after_job && atCsvEnd(next, rows, picked)) s.notifyKey('warning', 'variables.csv.endNotice');
  return true;
}
