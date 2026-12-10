import { X } from 'lucide-react';
import { useEffect, useId } from 'react';
import { ParamForm } from '@/features/parts/ParamForm';
import { bedWidthForParts, commitParts, defaultCutLayer, loadGenerators } from '@/features/parts/actions';
import { PartsPreview } from '@/features/parts/PartsPreview';
import { usePartsUi, valuesFor } from '@/features/parts/partsStore';
import { usePartsPreview } from '@/features/parts/usePartsPreview';
import '@/features/parts/parts.css';
import { t, tn, type I18nKey } from '@/i18n';
import { selectActiveDevice, useStore } from '@/store';

/**
 * Hoja «Piezas» de la tablet: la lista de generadores (`list_generators`), sus parámetros con campos
 * grandes (valores de fábrica del generador) y «Insertar», que calcula con `generate_part` y mete las
 * piezas en un solo paso de historial. Reutiliza el estado, el formulario y la inserción del diálogo de
 * escritorio (`features/parts`); la capa de corte es la activa y los rótulos van a una capa nueva.
 */
export function PartsSheet({ onClose }: { onClose: () => void }) {
  const id = useId();
  const ui = usePartsUi();
  const doc = useStore((s) => s.doc);
  const activeLayer = useStore((s) => s.activeLayer);
  const bed = useStore((s) => selectActiveDevice(s).bed);
  const info = ui.generators.find((g) => g.id === ui.generator);
  const values = valuesFor(ui, ui.generator);
  const lineLayers = doc.layers.filter((l) => l.mode === 'line');
  const cutLayer = ui.cutLayer ?? defaultCutLayer(doc, activeLayer);
  const maxWidth = bedWidthForParts();
  useEffect(() => {
    void loadGenerators();
  }, []);
  const { result, loading, failure } = usePartsPreview(ui.generator, values, maxWidth, !!info);
  const ready = !!result && !result.error && result.parts.length > 0 && !ui.busy;
  const tooBig = !!result && !result.error && (result.width > bed[0] || result.height > bed[1]);
  const cutColor = lineLayers.find((l) => l.color.toLowerCase() === cutLayer.toLowerCase())?.color ?? cutLayer;

  return (
    <section className="tablet-sheet tablet-sheet--parts" role="dialog" aria-modal="false" aria-labelledby={`${id}-title`}>
      <header className="tablet-sheet__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.parts.title')}
        </h2>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.sheet.close')} title={t('tablet.sheet.close')} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      <div className="tablet-chips" role="group" aria-label={t('parts.list.label')}>
        {ui.generators.map((g) => (
          <button key={g.id} type="button" className="tablet-chip" aria-pressed={g.id === ui.generator} onClick={() => ui.setGenerator(g.id)}>
            {t(`parts.generator.${g.id}` as I18nKey)}
          </button>
        ))}
      </div>
      {!info ? (
        <p className="tablet-sheet__text" role="status">
          {t('tablet.parts.loading')}
        </p>
      ) : (
        <div className="tablet-parts">
          <div className="tablet-parts__form">
            <p className="tablet-sheet__text">{t(`parts.generator.${info.id}.desc` as I18nKey)}</p>
            <ParamForm info={info} values={values} error={result?.error ?? null} onChange={(k, v) => ui.setValue(ui.generator, k, v)} />
          </div>
          <div className="tablet-parts__side">
            <div className="tablet-parts__stage" aria-busy={loading}>
              {result && !result.error && result.parts.length > 0 ? (
                <PartsPreview result={result} cutColor={cutColor} engraveColor="var(--accent)" />
              ) : (
                <p className="tablet-sheet__text" role="status">
                  {loading ? t('parts.preview.loading') : (failure ?? t('parts.preview.empty'))}
                </p>
              )}
            </div>
            {result && !result.error && result.parts.length > 0 && (
              <p className="tablet-sheet__text num" role="status">
                {tn('parts.preview.size', result.parts.length, { w: Math.round(result.width * 10) / 10, h: Math.round(result.height * 10) / 10 })}
              </p>
            )}
            {tooBig && result && (
              <p className="tablet-sheet__status" data-kind="error" role="alert">
                {t('parts.warn.bed', { w: Math.round(result.width), h: Math.round(result.height), bw: Math.round(bed[0]), bh: Math.round(bed[1]) })}
              </p>
            )}
            {result?.warnings.map((w, i) => (
              <p key={i} className="tablet-sheet__text">
                {w}
              </p>
            ))}
          </div>
        </div>
      )}
      <div className="tablet-sheet__actions">
        <button
          type="button"
          className="tablet-btn tablet-btn--accent tablet-btn--wide"
          disabled={!ready}
          onClick={() => void commitParts().then((done) => done && onClose())}
        >
          {ui.busy ? t('parts.working') : t('parts.insert')}
        </button>
        <button type="button" className="tablet-btn tablet-btn--wide" onClick={() => ui.resetValues(ui.generator)}>
          {t('parts.reset')}
        </button>
      </div>
    </section>
  );
}
