import { TriangleAlert } from 'lucide-react';
import { useId, useMemo } from 'react';
import type { CsvTable } from '@/api/types';
import { t, tn } from '@/i18n';
import { useStore } from '@/store';
import { useVariablesUi } from './context';
import { variableTextOf } from './defaults';
import { rowsErrorMessage, rowsRemaining, selectRows } from './rows';
import { editVariableText } from './settings';

/**
 * «Filas que se graban»: un rango o una lista de filas del CSV principal («5-20», «3, 7, 9-12»), y saltar
 * las filas donde una columna está vacía. Solo cambia qué filas toman las variables: grabar sigue pasando
 * por el diálogo de inicio de siempre (con su lista de comprobación).
 */
export function RowsPanel({ table, onGoto }: { table: CsvTable | null; onGoto: (row: number) => void }) {
  const filterId = useId();
  const skipId = useId();
  const doc = useStore((s) => s.doc);
  const vt = variableTextOf(doc);
  const picked = useMemo(() => selectRows(vt, table), [vt, table]);
  const total = table?.rows.length ?? null;
  const rows = picked.ok ? picked.rows : null;
  const active = vt.row_filter.trim() !== '' || vt.skip_empty.trim() !== '';
  const remaining = total === null ? null : rowsRemaining(rows, vt.csv_row, total);
  const first = rows?.[0] ?? null;

  return (
    <fieldset className="vt-group vt-rows">
      <legend className="vt-legend">{t('variables.rows.title')}</legend>
      <p className="hint">{t('variables.rows.hint')}</p>
      <div className="field">
        <label className="field__label" htmlFor={filterId}>{t('variables.rows.filter')}</label>
        <input
          id={filterId}
          className="input"
          value={vt.row_filter}
          placeholder={t('variables.rows.placeholder')}
          spellCheck={false}
          aria-invalid={!picked.ok}
          onChange={(e) => editVariableText({ row_filter: e.target.value }, 'rowFilter')}
        />
      </div>
      <div className="field">
        <label className="field__label" htmlFor={skipId}>{t('variables.rows.skipEmpty')}</label>
        <select id={skipId} className="select" value={vt.skip_empty} onChange={(e) => editVariableText({ skip_empty: e.target.value }, 'skipEmpty')}>
          <option value="">{t('variables.rows.skipNone')}</option>
          {(table?.headers ?? []).map((h, i) => (
            <option key={i} value={h.trim() === '' ? String(i + 1) : h}>{h.trim() === '' ? i + 1 : h}</option>
          ))}
        </select>
      </div>
      {!picked.ok && (
        <p className="warn-line" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{rowsErrorMessage(picked.error)}</span>
        </p>
      )}
      {picked.ok && total !== null && (
        <p className="hint num" role="status">
          {active && rows
            ? t('variables.rows.summary', { n: rows.length, total, first: rows[0]! + 1, last: rows[rows.length - 1]! + 1 })
            : t('variables.rows.all', { total })}
          {active && remaining !== null && <> {tn('variables.rows.left', remaining, { count: remaining })}</>}
        </p>
      )}
      <div className="vt-row">
        <button type="button" className="btn" disabled={first === null || vt.csv_row === first} onClick={() => first !== null && onGoto(first)}>
          {t('variables.rows.start')}
        </button>
        <button type="button" className="btn" disabled={!active} onClick={() => editVariableText({ row_filter: '', skip_empty: '' }, 'rowFilter')}>
          {t('variables.rows.clear')}
        </button>
      </div>
    </fieldset>
  );
}

/** La tabla del CSV principal cargada para el documento actual. */
export function useMainTable(): CsvTable | null {
  const csv = useVariablesUi((s) => s.csv);
  const path = useStore((s) => variableTextOf(s.doc).csv_path);
  return path !== null && csv.path === path ? csv.table : null;
}
