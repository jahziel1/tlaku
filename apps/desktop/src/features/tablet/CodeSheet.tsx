import { X } from 'lucide-react';
import { useId, useMemo, useState } from 'react';
import type { CodeResult, CodeSpec } from '@/api/types';
import { specToSend } from '@/features/codes/CodesDialog';
import { CODE_LIMITS, DEFAULT_CODE_SPEC, ECC_LEVELS, KINDS, kindInfo } from '@/features/codes/kinds';
import { applyCodeToDoc, codeCenter, codeLayerFor } from '@/features/codes/placement';
import { useCodeRun } from '@/features/codes/useCodeRun';
import { bezToSvgD } from '@/features/trace/stats';
import { t } from '@/i18n';
import { fmt } from '@/lib/platform';
import { selectActiveDevice, useStore } from '@/store';
import { NumberField } from '@/ui/NumberField';

function Preview({ result, color }: { result: CodeResult; color: string }) {
  const d = useMemo(() => bezToSvgD(result.paths), [result.paths]);
  const { width_mm: w, height_mm: h } = result;
  const pad = Math.max(w, h) * 0.06;
  return (
    <svg className="tablet-code__svg" viewBox={`${-pad} ${-pad} ${w + 2 * pad} ${h + 2 * pad}`} preserveAspectRatio="xMidYMid meet" role="img" aria-label={t('codes.preview.label')}>
      <g transform={`translate(0 ${h}) scale(1 -1)`}>
        <path d={d} fill={color} fillRule="evenodd" />
      </g>
    </svg>
  );
}

/**
 * Hoja «Código» de la tablet: tipo (QR y los demás que ofrece `generate_code`), contenido y medidas; la
 * vista previa y el resultado los calcula la computadora con `generate_code`. «Insertar» agrega el código
 * al centro de lo que se ve, en un solo paso de historial. Sin variables ni datos de archivos (CSV).
 */
export function CodeSheet({ onClose }: { onClose: () => void }) {
  const id = useId();
  const [spec, setSpec] = useState<CodeSpec>(DEFAULT_CODE_SPEC);
  const patch = (p: Partial<CodeSpec>) => setSpec((s) => ({ ...s, ...p }));
  const layers = useStore((s) => s.doc.layers);
  const activeLayer = useStore((s) => s.activeLayer);
  const info = kindInfo(spec.kind);
  // La tablet no ofrece el texto legible (necesita fuentes del disco de la computadora).
  const toSend = useMemo(() => specToSend({ ...spec, human_readable: false }, ''), [spec]);
  const run = useCodeRun(toSend);
  const result = run.result;
  const targetColor = codeLayerFor(layers, activeLayer);
  const blocked = spec.data.length === 0 ? t('codes.insert.empty') : run.status === 'computing' ? t('codes.insert.busy') : run.status === 'error' || !result ? t('codes.insert.error') : null;

  const accept = () => {
    if (blocked || !result) return;
    const s = useStore.getState();
    const out: { id: string | null } = { id: null };
    const center = codeCenter({ zoom: s.zoom, panX: s.panX, panY: s.panY, width: s.viewport.width, height: s.viewport.height }, selectActiveDevice(s).bed);
    s.applyDocChange('codes.history.insert', (doc) => {
      const r = applyCodeToDoc(doc, { paths: result.paths, size: [result.width_mm, result.height_mm], center, layer: targetColor });
      out.id = r.id;
      return r.doc;
    });
    if (out.id) {
      s.select([out.id]);
      s.notify('success', t('codes.done', { w: fmt(result.width_mm), h: fmt(result.height_mm) }));
      onClose();
    }
  };

  const dataId = `${id}-data`;
  const kindId = `${id}-kind`;
  const [sizeMin, sizeMax] = CODE_LIMITS.size;
  const [heightMin, heightMax] = CODE_LIMITS.height;
  const [marginMin, marginMax] = CODE_LIMITS.margin;
  return (
    <section className="tablet-sheet tablet-sheet--code" role="dialog" aria-modal="false" aria-labelledby={`${id}-title`}>
      <header className="tablet-sheet__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.code.title')}
        </h2>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.sheet.close')} title={t('tablet.sheet.close')} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      <div className="tablet-parts">
        <div className="tablet-parts__form">
          <div className="field">
            <label className="field__label" htmlFor={kindId}>
              {t('codes.field.kind')}
            </label>
            <select id={kindId} className="select" value={spec.kind} onChange={(e) => patch({ kind: e.target.value as CodeSpec['kind'] })}>
              {KINDS.map((k) => (
                <option key={k.kind} value={k.kind}>
                  {t(k.label)}
                </option>
              ))}
            </select>
          </div>
          <div className="field">
            <label className="field__label" htmlFor={dataId}>
              {t('codes.field.data')}
            </label>
            <textarea
              id={dataId}
              className="tablet-textarea"
              rows={2}
              value={spec.data}
              placeholder={t('codes.field.dataPlaceholder')}
              spellCheck={false}
              autoComplete="off"
              onChange={(e) => patch({ data: e.target.value })}
            />
            <p className="tablet-sheet__text">{t(info.hint)}</p>
          </div>
          {spec.kind === 'qr' && (
            <div className="field">
              <label className="field__label" htmlFor={`${id}-ecc`}>
                {t('codes.field.ecc')}
              </label>
              <select id={`${id}-ecc`} className="select" value={spec.ecc} onChange={(e) => patch({ ecc: e.target.value as CodeSpec['ecc'] })}>
                {ECC_LEVELS.map((l) => (
                  <option key={l.value} value={l.value}>
                    {t(l.label)}
                  </option>
                ))}
              </select>
            </div>
          )}
          <div className="tablet-sheet__grid">
            <NumberField label={info.linear ? t('codes.field.sizeBars') : t('codes.field.sizeQr')} unit="mm" value={spec.size_mm} min={sizeMin} max={sizeMax} step={1} onCommit={(v) => patch({ size_mm: v })} />
            {info.linear && <NumberField label={t('codes.field.height')} unit="mm" value={spec.height_mm} min={heightMin} max={heightMax} step={1} onCommit={(v) => patch({ height_mm: v })} />}
            <NumberField label={t('codes.field.margin')} unit="mm" value={spec.margin_mm} min={marginMin} max={marginMax} step={0.5} onCommit={(v) => patch({ margin_mm: v })} />
          </div>
        </div>
        <div className="tablet-parts__side">
          <div className="tablet-parts__stage" aria-busy={run.status === 'computing'}>
            {result && result.paths.length > 0 ? (
              <Preview result={result} color={targetColor} />
            ) : (
              <p className="tablet-sheet__text" role="status">
                {spec.data.length === 0 ? t('codes.preview.empty') : run.status === 'error' ? '' : t('codes.preview.computing')}
              </p>
            )}
          </div>
          {result && (
            <p className="tablet-sheet__text num" role="status">
              {t('codes.preview.size', { w: fmt(result.width_mm), h: fmt(result.height_mm) })}
            </p>
          )}
          {run.status === 'error' && (
            <p className="tablet-sheet__status" data-kind="error" role="alert">
              {t('codes.error', { msg: run.error ?? '' })}
            </p>
          )}
          {result?.warnings.map((w) => (
            <p key={w} className="tablet-sheet__text">
              {w}
            </p>
          ))}
        </div>
      </div>
      <div className="tablet-sheet__actions">
        <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" disabled={blocked !== null} title={blocked ?? undefined} onClick={accept}>
          {t('codes.insert')}
        </button>
        <button type="button" className="tablet-btn tablet-btn--wide" onClick={onClose}>
          {t('tablet.sheet.close')}
        </button>
      </div>
    </section>
  );
}
