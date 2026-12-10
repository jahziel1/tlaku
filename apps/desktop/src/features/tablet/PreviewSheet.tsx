import { TriangleAlert, X } from 'lucide-react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { getModel } from '@/features/preview/model';
import { LayerList, Notes, Stats } from '@/features/preview/Results';
import { t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { fmtClock } from '@/lib/platform';
import { useStore } from '@/store';
import { selectJobOptions } from '@/store/selectors';
import type { Document, JobOptions } from '@/api/types';
import '@/features/preview/preview.css';
import './previewSheet.css';
import { PreviewCanvas } from './PreviewCanvas';
import { loadCutPreview, type CutPreviewResult } from './previewRun';

type State = { kind: 'loading' } | { kind: 'ready'; result: CutPreviewResult } | { kind: 'error'; message: string };

interface Props {
  onClose: () => void;
  /** Cómo se calcula (en pruebas, un doble). Por omisión: `get_device` + `design_cut_preview`. */
  load?: (doc: Document, options: JobOptions) => Promise<CutPreviewResult>;
}

/**
 * Pantalla de la vista previa del corte (T2c-B): el recorrido de corte y grabado sobre la cama con zoom
 * de dos dedos, el orden de las capas, el tiempo estimado y lo que se dejó fuera. **Solo mira**: no hay
 * ningún botón para iniciar, enviar ni encuadrar; la máquina se maneja desde la computadora.
 */
export function PreviewSheet({ onClose, load = loadCutPreview }: Props) {
  const id = useId();
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [scrub, setScrub] = useState(1);
  const seq = useRef(0);
  const view = useStore((s) => s.previewView);
  const setView = useStore((s) => s.setPreviewView);
  const doc = useStore((s) => s.doc);

  const run = useCallback(() => {
    const mine = ++seq.current;
    setState({ kind: 'loading' });
    const s = useStore.getState();
    load(s.doc, selectJobOptions(s)).then(
      (result) => {
        if (mine !== seq.current) return;
        getModel(result.preview, result.device.rapid_rate);
        setScrub(1);
        setState({ kind: 'ready', result });
      },
      (e: unknown) => {
        if (mine === seq.current) setState({ kind: 'error', message: errorMessage(e) });
      },
    );
  }, [load]);

  useEffect(() => {
    run();
    return () => {
      seq.current += 1; // una respuesta que llegue después de cerrar ya no cuenta
      useStore.getState().setPreviewView({ highlightLayer: null });
    };
  }, [run]);

  const stale = state.kind === 'ready' && state.result.doc !== doc;
  const ready = state.kind === 'ready' ? state.result : null;
  const model = ready ? getModel(ready.preview, ready.device.rapid_rate) : null;
  const empty = ready !== null && ready.preview.moves.length === 0;
  // Si el cálculo falla (p. ej. un diseño que solo tiene fotos enlazadas), se sigue avisando de lo omitido.
  const linkedImages = doc.objects.filter((o) => o.kind.type === 'image').length;

  return (
    <section className="tablet-preview" role="dialog" aria-modal="true" aria-labelledby={`${id}-title`}>
      <header className="tablet-preview__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.preview.title')}
        </h2>
        <span className="tablet-preview__only">{t('tablet.preview.onlyLook')}</span>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.preview.close')} title={t('tablet.preview.close')} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      <div className="tablet-preview__body">
        <div className="tablet-preview__map">
          {ready && !empty ? (
            <PreviewCanvas preview={ready.preview} bed={ready.device.bed} rapidRate={ready.device.rapid_rate} scrub={scrub} view={view} />
          ) : (
            <p className="tablet-preview__msg" role={state.kind === 'error' ? 'alert' : 'status'} data-kind={state.kind}>
              {state.kind === 'loading' && t('tablet.preview.loading')}
              {state.kind === 'error' && t('tablet.preview.error', { error: state.message })}
              {empty && t('tablet.preview.empty')}
            </p>
          )}
          {ready && !empty && (
            <div className="tablet-preview__scrub">
              <label htmlFor={`${id}-scrub`}>
                {t('tablet.preview.progress')}
                <span className="tablet-slider__value num">{fmtClock(scrub * (model?.total ?? 0))}</span>
              </label>
              <input id={`${id}-scrub`} type="range" min={0} max={1} step={0.001} value={scrub} onChange={(e) => setScrub(Number(e.target.value))} />
            </div>
          )}
        </div>
        <aside className="tablet-preview__side" aria-label={t('tablet.preview.summary')}>
          {state.kind === 'error' && (
            <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" onClick={run}>
              {t('tablet.preview.retry')}
            </button>
          )}
          {ready && model && !empty && (
            <>
              <Stats model={model} totalS={ready.preview.total_s} />
              {ready.omitted_images > 0 && (
                <p className="warn-line" role="status" data-testid="tablet-preview-omitted">
                  <TriangleAlert size={14} aria-hidden="true" />
                  {t('tablet.preview.omitted', { n: ready.omitted_images })}
                </p>
              )}
              <div className="tablet-preview__toggles">
                <button type="button" className="tablet-btn tablet-btn--wide" aria-pressed={view.showTravel} onClick={() => setView({ showTravel: !view.showTravel })}>
                  {t('tablet.preview.travel')}
                </button>
                <button type="button" className="tablet-btn tablet-btn--wide" aria-pressed={view.showOverscan} onClick={() => setView({ showOverscan: !view.showOverscan })}>
                  {t('tablet.preview.overscan')}
                </button>
              </div>
              <LayerList layers={ready.preview.layers} model={model} totalS={ready.preview.total_s} />
              <Notes orderNote={ready.preview.order_note} warnings={ready.preview.warnings} />
              {stale && (
                <div className="tablet-preview__stale" role="status">
                  <p>{t('tablet.preview.stale')}</p>
                  <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" onClick={run}>
                    {t('tablet.preview.refresh')}
                  </button>
                </div>
              )}
            </>
          )}
          {(empty ? ready.omitted_images : state.kind === 'error' ? linkedImages : 0) > 0 && (
            <p className="warn-line" role="status" data-testid="tablet-preview-omitted">
              <TriangleAlert size={14} aria-hidden="true" />
              {t('tablet.preview.omitted', { n: empty ? ready.omitted_images : linkedImages })}
            </p>
          )}
        </aside>
      </div>
    </section>
  );
}
