import { X } from 'lucide-react';
import { useId, useMemo } from 'react';
import type { DesignObject } from '@/api/types';
import type { EdgeRole } from '@/bindings/EdgeRole';
import { t, type I18nKey } from '@/i18n';
import type { EdgeChoice } from '@/lib/edges';
import { MIN_EDGE_MM } from '@/lib/edges';
import { fmt } from '@/lib/platform';
import { useStore } from '@/store';
import { Modal } from '@/ui/Modal';
import { commitEdgeJoint } from './edgeJointsActions';
import { edgeJointArgs, resolveSelection } from './edgeJointsModel';
import { EDGE_JOINT_INFO, useEdgeJointsUi } from './edgeJointsStore';
import { EdgeJointsPreview } from './EdgeJointsPreview';
import { ParamForm } from './ParamForm';
import { useEdgeJointPreview } from './useEdgeJointPreview';
import './parts.css';

/** «Arista 2 · 60,0 mm · derecha» (con el contorno si el objeto tiene varios). */
function edgeLabel(e: EdgeChoice, contours: number): string {
  const side = t(`parts.edgeJoint.side.${e.side}` as I18nKey);
  const params = { n: e.edge + 1, c: e.subpath + 1, len: fmt(e.length, 1), side };
  return t(contours > 1 ? 'parts.edgeJoint.edgeLabelContour' : 'parts.edgeJoint.edgeLabel', params);
}

function ObjectSelect({ label, candidates, value, onChange }: { label: string; candidates: readonly DesignObject[]; value: string; onChange: (id: string) => void }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id} className="field__label">{label}</label>
      <select id={id} className="select" value={value} onChange={(e) => onChange(e.target.value)}>
        {candidates.map((o) => (
          <option key={o.id} value={o.id}>{o.id}</option>
        ))}
      </select>
    </div>
  );
}

function EdgeSelect({ label, choices, value, onChange }: { label: string; choices: readonly EdgeChoice[]; value: string; onChange: (key: string) => void }) {
  const id = useId();
  const contours = new Set(choices.map((c) => c.subpath)).size;
  return (
    <div className="field">
      <label htmlFor={id} className="field__label">{label}</label>
      <select id={id} className="select" value={value} onChange={(e) => onChange(e.target.value)}>
        {choices.map((c) => (
          <option key={c.key} value={c.key}>{edgeLabel(c, contours)}</option>
        ))}
      </select>
    </div>
  );
}

function Dialog() {
  const titleId = useId();
  const roleId = useId();
  const withBId = useId();
  const ui = useEdgeJointsUi();
  const doc = useStore((s) => s.doc);
  const sel = useMemo(
    () => resolveSelection(doc, { objectIds: ui.objectIds, aObject: ui.aObject, aKey: ui.aKey, withB: ui.withB, bObject: ui.bObject, bKey: ui.bKey }),
    [doc, ui.objectIds, ui.aObject, ui.aKey, ui.withB, ui.bObject, ui.bKey],
  );
  const args = useMemo(() => (sel ? edgeJointArgs(sel, ui.role, ui.params) : null), [sel, ui.role, ui.params]);
  const { result, loading, failure } = useEdgeJointPreview(args);
  const close = () => ui.closeDialog();

  const good = !!result && !result.error ? result : null;
  const shown: DesignObject[] = good ? good.objects : (args?.objects ?? []);
  const marks: [[number, number], [number, number]][] = [];
  if (sel?.a.edge) marks.push([sel.a.edge.from, sel.a.edge.to]);
  if (sel?.b) marks.push([sel.b.edge.from, sel.b.edge.to]);
  const ok = !!good && good.objects.length > 0 && !ui.busy;
  const generalError = result?.error && !result.error.field ? result.error.message : null;
  const roleOther: EdgeRole = ui.role === 'male' ? 'female' : 'male';

  return (
    <Modal labelId={titleId} onClose={close} portal backdropClassName="mc-backdrop" cardClassName="mc-modal parts-modal edgejoint-modal" initialFocus="[data-autofocus]" passKey={(e) => (e.metaKey || e.ctrlKey) && e.key === '.'}>
      <header className="mc-modal__head">
        <div>
          <h2 id={titleId} className="mc-modal__title">{t('parts.edgeJoint.title')}</h2>
          <p className="hint">{t('parts.edgeJoint.subtitle')}</p>
        </div>
        <button type="button" className="icon-btn" title={t('parts.close')} aria-label={t('parts.close')} onClick={close}>
          <X size={16} aria-hidden="true" />
        </button>
      </header>
      <div className="mc-modal__body edgejoint__body">
        <section className="parts__col" aria-label={t('parts.edgeJoint.form.label')}>
          {!sel || !sel.a.edge ? (
            <p className="hint hint--danger" role="alert">{t('parts.edgeJoint.noEdges', { min: MIN_EDGE_MM })}</p>
          ) : (
            <>
              <fieldset className="parts__group">
                <legend className="mc-sub">{t('parts.edgeJoint.a.title')}</legend>
                {sel.candidates.length > 1 && (
                  <ObjectSelect label={t('parts.edgeJoint.object')} candidates={sel.candidates} value={sel.a.object.id} onChange={(id) => ui.setA(id, null)} />
                )}
                <EdgeSelect label={t('parts.edgeJoint.edge')} choices={sel.a.choices} value={sel.a.edge.key} onChange={(key) => ui.setA(sel.a.object.id, key)} />
                <div className="field">
                  <label htmlFor={roleId} className="field__label">{t('parts.edgeJoint.role')}</label>
                  <select id={roleId} className="select" value={ui.role} onChange={(e) => ui.setRole(e.target.value as EdgeRole)}>
                    <option value="male">{t('parts.edgeJoint.role.male')}</option>
                    <option value="female">{t('parts.edgeJoint.role.female')}</option>
                  </select>
                </div>
              </fieldset>
              <fieldset className="parts__group">
                <legend className="mc-sub">{t('parts.edgeJoint.b.title')}</legend>
                <label className="parts__check" htmlFor={withBId}>
                  <input id={withBId} type="checkbox" checked={ui.withB} onChange={(e) => ui.setWithB(e.target.checked)} />
                  {t('parts.edgeJoint.b.enable')}
                </label>
                {ui.withB && sel.b && (
                  <>
                    {sel.bCandidates.length > 1 && (
                      <ObjectSelect label={t('parts.edgeJoint.object')} candidates={sel.bCandidates} value={sel.b.object.id} onChange={(id) => ui.setB(id, null)} />
                    )}
                    <EdgeSelect label={t('parts.edgeJoint.edge')} choices={sel.b.choices} value={sel.b.edge.key} onChange={(key) => ui.setB(sel.b!.object.id, key)} />
                    <p className="hint">{t('parts.edgeJoint.b.hint', { len: fmt(sel.a.edge.length, 1), role: t(`parts.edgeJoint.role.${roleOther}` as I18nKey) })}</p>
                  </>
                )}
                {ui.withB && !sel.b && <p className="hint" role="status">{t('parts.edgeJoint.b.none', { len: fmt(sel.a.edge.length, 1) })}</p>}
              </fieldset>
              <ParamForm info={EDGE_JOINT_INFO} values={ui.params as unknown as Record<string, unknown>} error={result?.error ?? null} onChange={(k, v) => ui.setParam(k, v)} />
            </>
          )}
        </section>
        <section className="parts__col parts__result" aria-label={t('parts.edgeJoint.preview.label')}>
          <div className="parts__stage" aria-busy={loading}>
            {shown.length > 0 ? (
              <EdgeJointsPreview objects={shown} marks={marks} done={!!good} />
            ) : (
              <p className="hint parts__empty" role="status">{loading ? t('parts.preview.loading') : (failure ?? t('parts.edgeJoint.preview.empty'))}</p>
            )}
          </div>
          {generalError && <p className="hint hint--danger" role="alert">{generalError}</p>}
          {failure && <p className="hint hint--danger" role="alert">{failure}</p>}
          {good?.warnings.map((w, i) => (
            <p key={i} className="hint parts__warn">{w}</p>
          ))}
        </section>
      </div>
      <footer className="mc-modal__foot">
        <button type="button" className="btn" onClick={() => ui.resetParams()}>{t('parts.reset')}</button>
        <span className="parts__spacer" />
        <button type="button" className="btn" onClick={close}>{t('parts.cancel')}</button>
        <button
          type="button"
          className="btn btn--accent"
          data-autofocus
          disabled={!ok}
          onClick={() => args && void commitEdgeJoint(args).then((done) => done && useEdgeJointsUi.getState().closeDialog())}
        >
          {ui.busy ? t('parts.edgeJoint.working') : t('parts.edgeJoint.apply')}
        </button>
      </footer>
    </Modal>
  );
}

/** Diálogo «Uniones en arista…» (menú Herramientas). Se monta una vez en `AppShell`. */
export function EdgeJointsDialog() {
  const open = useEdgeJointsUi((s) => s.open);
  return open ? <Dialog /> : null;
}
