import { TriangleAlert } from 'lucide-react';
import { useId, useMemo, useState } from 'react';
import { t, tn } from '@/i18n';
import { useStore } from '@/store';
import { bakeObjects, bakeTargets } from './bake';
import { displayContext, useVariablesUi } from './context';
import { planReplace, replaceInDocument } from './replace';
import { variableTexts } from './advance';

/** Cuántas coincidencias se muestran de ejemplo en la vista previa. */
const SAMPLES = 4;

/**
 * «Buscar y reemplazar» en las plantillas de los textos variables, con vista previa de cuántos cambian, y
 * «Hornear la fila actual». Los dos son un solo paso de deshacer y no envían nada.
 */
export function BulkPanel() {
  return (
    <section className="vt-bulk" aria-label={t('variables.bulk.title')}>
      <h3 className="vt-sub">{t('variables.bulk.title')}</h3>
      <ReplaceBox />
      <BakeBox />
    </section>
  );
}

function ReplaceBox() {
  const findId = useId();
  const withId = useId();
  const doc = useStore((s) => s.doc);
  const csvState = useVariablesUi((s) => s.csv);
  const extra = useVariablesUi((s) => s.extra);
  const [find, setFind] = useState('');
  const [replace, setReplace] = useState('');
  const [matchCase, setMatchCase] = useState(false);
  const plan = useMemo(() => {
    if (find === '') return null;
    return planReplace(doc, { find, replace, matchCase }, displayContext(doc));
    // `csvState` y `extra` no se leen aquí, pero `displayContext` los toma del estado de la interfaz.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, find, replace, matchCase, csvState, extra]);
  const total = variableTexts(doc).length;
  const withIssues = plan ? plan.changes.filter((c) => c.issues > 0).length : 0;

  const apply = () => {
    if (!plan || plan.changes.length === 0) return;
    const s = useStore.getState();
    s.applyDocChange('variables.history.replace', (d) => replaceInDocument(d, { find, replace, matchCase }));
    s.notify('success', t('variables.bulk.replace.done', { n: plan.changes.length }));
    setFind('');
  };

  return (
    <fieldset className="vt-group vt-replace">
      <legend className="vt-legend">{t('variables.bulk.replace.title')}</legend>
      <p className="hint">{t('variables.bulk.replace.hint')}</p>
      <div className="vt-grid vt-grid--2">
        <div className="field">
          <label className="field__label" htmlFor={findId}>{t('variables.bulk.replace.find')}</label>
          <input id={findId} className="input" value={find} spellCheck={false} placeholder="{csv:Nombre}" onChange={(e) => setFind(e.target.value)} />
        </div>
        <div className="field">
          <label className="field__label" htmlFor={withId}>{t('variables.bulk.replace.with')}</label>
          <input id={withId} className="input" value={replace} spellCheck={false} placeholder="{csv:Cliente}" onChange={(e) => setReplace(e.target.value)} />
        </div>
      </div>
      <label className="vt-check">
        <input type="checkbox" checked={matchCase} onChange={(e) => setMatchCase(e.target.checked)} />
        {t('variables.bulk.replace.matchCase')}
      </label>
      <p className="hint num" role="status">
        {total === 0
          ? t('variables.bulk.replace.noTexts')
          : plan === null
            ? t('variables.bulk.replace.scope', { n: total })
            : plan.changes.length === 0
              ? t('variables.bulk.replace.none')
              : t('variables.bulk.replace.summary', { n: plan.changes.length, hits: plan.occurrences })}
      </p>
      {plan && plan.changes.length > 0 && (
        <ul className="vt-list">
          {plan.changes.slice(0, SAMPLES).map((c, i) => (
            <li key={i}>
              <code className="vt-code">{c.before.replace(/\n/g, ' ⏎ ')}</code>
              <span aria-hidden="true"> → </span>
              <code className="vt-code">{c.after.replace(/\n/g, ' ⏎ ')}</code>
            </li>
          ))}
          {plan.changes.length > SAMPLES && <li className="hint">{t('variables.bulk.replace.more', { n: plan.changes.length - SAMPLES })}</li>}
        </ul>
      )}
      {withIssues > 0 && (
        <p className="warn-line" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{tn('variables.bulk.replace.issues', withIssues, { count: withIssues })}</span>
        </p>
      )}
      <div className="vt-row">
        <button type="button" className="btn" disabled={!plan || plan.changes.length === 0} onClick={apply}>
          {t('variables.bulk.replace.apply')}
        </button>
      </div>
    </fieldset>
  );
}

function BakeBox() {
  const doc = useStore((s) => s.doc);
  const selected = useStore((s) => s.selectedIds);
  const targets = useMemo(() => {
    const chosen = bakeTargets(doc, selected);
    // Con selección que no toca ningún texto variable, se hornea todo el diseño.
    return chosen.length > 0 ? { n: chosen.length, ids: selected as readonly string[] | null } : { n: bakeTargets(doc, null).length, ids: null };
  }, [doc, selected]);

  const bake = () => {
    const s = useStore.getState();
    const result = bakeObjects(s.doc, targets.ids, displayContext(s.doc));
    if (result.baked.length > 0) {
      s.applyDocChange('variables.history.bake', (d) => bakeObjects(d, targets.ids, displayContext(d)).doc);
      s.notify('success', t('variables.bulk.bake.done', { n: result.baked.length }));
    }
    if (result.skipped.length > 0) s.notify('warning', t('variables.bulk.bake.skipped', { n: result.skipped.length }));
  };

  return (
    <fieldset className="vt-group vt-bake">
      <legend className="vt-legend">{t('variables.bulk.bake.title')}</legend>
      <p className="hint">{t('variables.bulk.bake.hint')}</p>
      <div className="vt-row">
        <button type="button" className="btn" disabled={targets.n === 0} onClick={bake}>
          {t('variables.bulk.bake.button')}
        </button>
        <span className="hint num">{targets.ids ? t('variables.bulk.bake.scopeSelected', { n: targets.n }) : t('variables.bulk.bake.scopeAll', { n: targets.n })}</span>
      </div>
    </fieldset>
  );
}
