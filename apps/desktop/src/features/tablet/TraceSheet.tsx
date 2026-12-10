import { Camera, X } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { traceLayerFor } from '@/features/trace/placement';
import { t, type I18nKey } from '@/i18n';
import { ensureLayerIn } from '@/lib/layers';
import { errorMessage } from '@/lib/errors';
import { selectActiveDevice, useStore } from '@/store';
import { uniqueId } from '@/store/document';
import { browserCameraEnv, liveCameraSupported, type CameraEnv, type CameraFailure } from './camera';
import { LiveCamera } from './LiveCamera';
import { TraceInputError } from './traceBytes';
import { DEFAULT_TABLET_TRACE, traceFile, traceObject, type ImageBackend, type TabletTraceOptions, type TracePhase } from './traceImage';

/** Qué le pasó al calco, para el texto de la hoja. */
export type TraceOutcome =
  | { kind: 'done'; strokes: number; reduced: { w: number; h: number } | null }
  | { kind: 'nothing' }
  | { kind: 'error'; message: string };

/**
 * Calca `file` y lo agrega al documento como **un solo paso de historial** (capa y calco juntos), centrado en
 * la cama y seleccionado; la sincronización con la computadora lo manda como cualquier otro gesto.
 * Separado del componente para poder probarlo sin interfaz.
 */
export async function traceIntoDocument(
  file: Blob,
  opts: TabletTraceOptions,
  onPhase?: (p: TracePhase) => void,
  backend?: ImageBackend,
): Promise<TraceOutcome> {
  try {
    const bed = selectActiveDevice(useStore.getState()).bed;
    const { result, size, prepared } = await traceFile(file, opts, bed, onPhase, backend);
    if (result.paths.length === 0) return { kind: 'nothing' };
    const s = useStore.getState();
    const id = uniqueId('trace', new Set(s.doc.objects.map((o) => o.id)));
    const layer = traceLayerFor(s.doc.layers, s.activeLayer);
    const obj = traceObject(result, size, bed, layer, id);
    // `addObjects` crearía la capa en un paso aparte: aquí capa y calco van en el mismo.
    s.applyDocChange('tablet.trace.history', (doc) => {
      const withLayer = ensureLayerIn(doc, layer);
      return { ...withLayer, objects: [...withLayer.objects, obj] };
    });
    useStore.getState().select([id]);
    return { kind: 'done', strokes: result.paths.length, reduced: prepared.reduced ? { w: prepared.width, h: prepared.height } : null };
  } catch (e) {
    return { kind: 'error', message: e instanceof TraceInputError ? e.message : t('tablet.trace.error', { error: errorMessage(e) }) };
  }
}

function outcomeText(o: TraceOutcome): string {
  switch (o.kind) {
    case 'done':
      return t('tablet.trace.done', { n: o.strokes }) + (o.reduced ? ` ${t('tablet.trace.reduced', o.reduced)}` : '');
    case 'nothing':
      return t('tablet.trace.nothing');
    default:
      return o.message;
  }
}

interface Props {
  /** La foto elegida, o `null` mientras no hay (la hoja se ofrece a abrir el selector). */
  file: Blob | null;
  onPick: () => void;
  onClose: () => void;
  backend?: ImageBackend;
  /**
   * Recibe la foto sacada con la cámara en vivo. Sin esto, o sin contexto seguro, no hay cámara en vivo y
   * queda el selector de archivos (`onPick`, un `<input capture>`).
   */
  onPhoto?: (photo: Blob) => void;
  /** Entorno de la cámara (en pruebas, un doble); por omisión el del navegador. */
  camera?: CameraEnv;
}

/**
 * Hoja del calco: vista previa de la foto, dos controles simples (umbral y detalle), progreso, error
 * traducido y el resultado. Los demás ajustes del calco son los de siempre.
 */
export function TraceSheet({ file, onPick, onClose, backend, onPhoto, camera }: Props) {
  const id = useId();
  const [opts, setOpts] = useState<TabletTraceOptions>(DEFAULT_TABLET_TRACE);
  const [phase, setPhase] = useState<TracePhase>('idle');
  const [outcome, setOutcome] = useState<TraceOutcome | null>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [cameraWhy, setCameraWhy] = useState<CameraFailure | null>(null);
  const [retake, setRetake] = useState(false);
  const liveOk = onPhoto !== undefined && liveCameraSupported(camera ?? browserCameraEnv());
  // La cámara en vivo se ofrece mientras no haya foto (o al pedir «Otra foto») y no haya fallado.
  const live = liveOk && cameraWhy === null && (!file || retake);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  // Una foto nueva empieza de cero (los controles se quedan como estaban).
  useEffect(() => {
    setOutcome(null);
    setPhase('idle');
    if (!file || typeof URL.createObjectURL !== 'function') {
      setUrl(null);
      return;
    }
    const u = URL.createObjectURL(file);
    setUrl(u);
    return () => URL.revokeObjectURL(u);
  }, [file]);

  const busy = phase !== 'idle';
  const done = outcome?.kind === 'done';
  const run = async () => {
    if (!file || busy) return;
    setOutcome(null);
    const out = await traceIntoDocument(file, opts, (p) => alive.current && setPhase(p), backend);
    if (!alive.current) return;
    setPhase('idle');
    setOutcome(out);
  };

  return (
    <section className="tablet-sheet tablet-sheet--trace" role="dialog" aria-modal="false" aria-labelledby={`${id}-title`}>
      <header className="tablet-sheet__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.trace.title')}
        </h2>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.trace.close')} title={t('tablet.trace.close')} disabled={busy} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      {cameraWhy && (
        <p className="tablet-sheet__text" role="status" data-testid="camera-notice">
          {t(`tablet.camera.fail.${cameraWhy}` as I18nKey)}
        </p>
      )}
      {live ? (
        <>
          <LiveCamera
            env={camera}
            onShot={(photo) => {
              setRetake(false);
              onPhoto?.(photo);
            }}
            onFail={setCameraWhy}
          />
          <button type="button" className="tablet-btn tablet-btn--wide" onClick={onPick}>
            {t('tablet.camera.pickFile')}
          </button>
        </>
      ) : !file ? (
        <>
          <p className="tablet-sheet__text">{t('tablet.trace.intro')}</p>
          <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" onClick={onPick}>
            <Camera size={20} aria-hidden="true" />
            {t('tablet.trace.pick')}
          </button>
        </>
      ) : (
        <div className="tablet-trace">
          {url && <img className="tablet-trace__img" src={url} alt={t('tablet.trace.preview')} />}
          <div className="tablet-trace__side">
            <div className="tablet-slider">
              <label htmlFor={`${id}-th`}>
                {t('tablet.trace.threshold')}
                <span className="tablet-slider__value num">{t('tablet.trace.thresholdValue', { value: Math.round(opts.threshold * 100) })}</span>
              </label>
              <input id={`${id}-th`} type="range" min={0.05} max={0.95} step={0.01} value={opts.threshold} disabled={busy} onChange={(e) => setOpts({ ...opts, threshold: Number(e.target.value) })} />
            </div>
            <div className="tablet-slider">
              <label htmlFor={`${id}-dt`}>
                {t('tablet.trace.detail')}
                <span className="tablet-slider__value num">{t('tablet.trace.detailValue', { value: opts.detail })}</span>
              </label>
              <input id={`${id}-dt`} type="range" min={1} max={5} step={1} value={opts.detail} disabled={busy} onChange={(e) => setOpts({ ...opts, detail: Number(e.target.value) })} />
            </div>
            <div className="tablet-sheet__actions">
              {!done && (
                <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" disabled={busy} onClick={() => void run()}>
                  {t('tablet.trace.run')}
                </button>
              )}
              <button type="button" className="tablet-btn tablet-btn--wide" disabled={busy} onClick={liveOk && cameraWhy === null ? () => setRetake(true) : onPick}>
                <Camera size={20} aria-hidden="true" />
                {t('tablet.trace.again')}
              </button>
              <button type="button" className="tablet-btn tablet-btn--wide" disabled={busy} onClick={onClose}>
                {t(done ? 'tablet.trace.close' : 'tablet.trace.cancel')}
              </button>
            </div>
          </div>
        </div>
      )}
      <p className="tablet-sheet__status" role={outcome?.kind === 'error' ? 'alert' : 'status'} data-kind={outcome?.kind ?? phase}>
        {phase === 'preparing' ? t('tablet.trace.preparing') : phase === 'tracing' ? t('tablet.trace.tracing') : outcome ? outcomeText(outcome) : ''}
      </p>
    </section>
  );
}
