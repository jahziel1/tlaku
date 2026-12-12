import { TriangleAlert } from 'lucide-react';
import { useMemo } from 'react';
import { t, tn } from '@/i18n';
import { useStore } from '@/store';
import { useVariablesUi } from './context';
import { variableTextOf } from './defaults';
import { jobPlan } from './plan';
import { rowsErrorMessage } from './rows';
import './variables.css';

/**
 * Para el diálogo de inicio: cuántas piezas con datos variables salen y de qué filas del CSV, y qué
 * queda por grabar de las filas elegidas. Solo informa: el inicio sigue siendo el del diálogo (con su
 * lista de comprobación); si el trabajo pide más filas de las que quedan, el envío ya se bloquea al resolver.
 */
export function StartPieces() {
  const doc = useStore((s) => s.doc);
  const csv = useVariablesUi((s) => s.csv);
  const path = variableTextOf(doc).csv_path;
  const table = path !== null && csv.path === path ? csv.table : null;
  const plan = useMemo(() => jobPlan(doc, table), [doc, table]);
  if (!plan) return null;
  const { firstRow, lastRow } = plan;
  return (
    <section className="vt-start" aria-label={t('variables.start.title')} data-testid="variable-pieces">
      <p>
        <strong>{t('variables.start.title')}</strong>{' '}
        <span className="num">{tn('variables.start.pieces', plan.pieces, { count: plan.pieces })}</span>
        {firstRow !== null && lastRow !== null && (
          <>
            {' '}
            <span className="num">
              {firstRow === lastRow ? t('variables.start.row', { from: firstRow }) : t('variables.start.rows', { from: firstRow, to: lastRow })}
            </span>
          </>
        )}
      </p>
      {plan.filter !== '' && plan.remaining !== null && (
        <p className="hint num">{tn('variables.start.left', plan.remaining, { count: plan.remaining, filter: plan.filter })}</p>
      )}
      {plan.filter === '' && plan.skipDone && plan.remaining !== null && (
        <p className="hint num">{tn('variables.start.leftSkipDone', plan.remaining, { count: plan.remaining })}</p>
      )}
      {plan.layerVars && <p className="hint">{t('variables.start.layerVars')}</p>}
      {plan.error && (
        <p className="warn-line" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{rowsErrorMessage(plan.error)}</span>
        </p>
      )}
      {plan.short && plan.remaining !== null && (
        <p className="warn-line" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{t('variables.start.short', { pieces: plan.pieces, remaining: plan.remaining })}</span>
        </p>
      )}
    </section>
  );
}
