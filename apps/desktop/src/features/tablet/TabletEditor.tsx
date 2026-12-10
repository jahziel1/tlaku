import { ScanEye } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { getTabletTransport } from '@/api/remote';
import { CanvasView } from '@/features/canvas';
import { Toasts } from '@/features/shell/Toasts';
import { useOutlineSync } from '@/features/text/outlineSync';
import type { Document, JobOptions } from '@/api/types';
import { t } from '@/i18n';
import { useStore } from '@/store';
import { liveCameraSupported } from './camera';
import { FullscreenButton } from './FullscreenButton';
import { attachLongPress } from './longPress';
import { PreviewSheet } from './PreviewSheet';
import type { CutPreviewResult } from './previewRun';
import { SelectionBar } from './SelectionBar';
import { getTabletSync, useTabletSync, type SyncView } from './sync';
import { TabletFields } from './TabletFields';
import { TabletToolbar } from './TabletToolbar';
import { TextSheet } from './TextSheet';
import { TraceSheet } from './TraceSheet';
import { keepScreenAwake } from './wakeLock';
// Registra los comandos de la app: la paleta de herramientas y el lienzo los leen por id.
import '@/commands';

/** Texto de cómo va la sincronización. */
export function syncText(view: Pick<SyncView, 'status' | 'unsent' | 'error' | 'gaveUp'>): string {
  switch (view.status) {
    case 'loading':
    case 'idle':
      return t('tablet.sync.loading');
    case 'saving':
      return t('tablet.sync.saving');
    case 'offline':
      return view.gaveUp ? t('tablet.sync.gaveUp') : t(view.unsent ? 'tablet.sync.offlineUnsent' : 'tablet.sync.offline');
    case 'error':
      return t('tablet.sync.error', { error: view.error ?? '' });
    default:
      return view.unsent ? t('tablet.sync.pending') : t('tablet.sync.saved');
  }
}

export interface TabletEditorViewProps {
  view: SyncView;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  onRetry: () => void;
  /** Lo que se ve en el centro (el lienzo; en pruebas, un marcador). */
  children?: React.ReactNode;
  /** Cómo calcula la vista previa del corte (en pruebas, un doble). */
  loadPreview?: (doc: Document, options: JobOptions) => Promise<CutPreviewResult>;
}

/**
 * El editor táctil de la tablet: arriba el nombre y el estado de la sincronización; en el centro el
 * lienzo con la barra flotante de la selección y las hojas de texto y de calco, y a la derecha el botón
 * «Vista previa» (pantalla del recorrido de corte: solo mira, sin enviar nada); abajo, al alcance del
 * pulgar, los campos en mm de la selección y la barra de herramientas con deshacer y rehacer siempre a
 * la vista. No hay menús, ni archivos, ni máquina: la tablet solo dibuja (ver `docs/diseno-tablet-t2.md`).
 */
export function TabletEditorView({ view, canUndo, canRedo, onUndo, onRedo, onRetry, children, loadPreview }: TabletEditorViewProps) {
  const loaded = view.tabId !== null;
  const mainRef = useRef<HTMLElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const [traceOpen, setTraceOpen] = useState(false);
  const [photo, setPhoto] = useState<Blob | null>(null);
  const [previewOpen, setPreviewOpen] = useState(false);

  // Los menús (portal en el `body`) y los controles de la tablet leen esta marca para crecer a zonas táctiles.
  useEffect(() => {
    document.documentElement.classList.add('tablet-ui');
    return () => document.documentElement.classList.remove('tablet-ui');
  }, []);
  // Con HTTPS, la pantalla no se apaga mientras el editor está abierto (se vuelve a pedir al volver a verla).
  useEffect(() => (loaded ? keepScreenAwake() : undefined), [loaded]);
  // Pulsación larga con el dedo sobre el lienzo = menú contextual.
  useEffect(() => {
    const area = mainRef.current?.querySelector<HTMLElement>('[data-testid="canvas-area"]');
    return area ? attachLongPress(area) : undefined;
  }, [loaded]);

  const pick = () => fileRef.current?.click();
  const openTrace = () => {
    setTraceOpen(true);
    // Con cámara en vivo (HTTPS) la hoja la abre sola; sin ella, el selector de archivos con cámara.
    if (!liveCameraSupported()) pick();
  };
  return (
    <div className="tablet-editor">
      <header className="tablet-editor__bar">
        <strong className="tablet-editor__name">{loaded ? view.name : t('tablet.app.title')}</strong>
        <span className="tablet-editor__sync" role="status" data-status={view.status}>
          {syncText(view)}
        </span>
        {view.gaveUp && (
          <button type="button" className="btn tablet-btn" onClick={onRetry}>
            {t('tablet.app.retry')}
          </button>
        )}
        {loaded && (
          <button type="button" className="btn tablet-btn tablet-preview-btn" title={t('tablet.preview.openHint')} onClick={() => setPreviewOpen(true)}>
            <ScanEye size={20} aria-hidden="true" />
            {t('tablet.preview.open')}
          </button>
        )}
        <FullscreenButton />
      </header>
      {loaded ? (
        <>
          <main ref={mainRef} className="tablet-editor__main">
            {children}
            <SelectionBar />
            {!traceOpen && <TextSheet />}
            {traceOpen && <TraceSheet file={photo} onPick={pick} onClose={() => setTraceOpen(false)} onPhoto={setPhoto} />}
          </main>
          <footer className="tablet-editor__foot">
            <TabletFields />
            <TabletToolbar canUndo={canUndo} canRedo={canRedo} onUndo={onUndo} onRedo={onRedo} onTrace={openTrace} />
          </footer>
          {previewOpen && <PreviewSheet onClose={() => setPreviewOpen(false)} load={loadPreview} />}
          <input
            ref={fileRef}
            type="file"
            accept="image/png,image/jpeg"
            capture="environment"
            hidden
            aria-label={t('tablet.bar.trace')}
            onChange={(e) => {
              const f = e.target.files?.[0] ?? null;
              e.target.value = '';
              if (f) {
                setPhoto(f);
                setTraceOpen(true);
              }
            }}
          />
        </>
      ) : (
        <p className="tablet-editor__loading" role="status">
          {t('tablet.sync.loading')}
        </p>
      )}
    </div>
  );
}

/** El editor de la tablet: carga el documento de la computadora y lo mantiene al día (ver `sync.ts`). */
export function TabletEditor() {
  const sync = getTabletSync(getTabletTransport());
  const view = useTabletSync();
  const canUndo = useStore((s) => s.past.length > 0);
  const canRedo = useStore((s) => s.future.length > 0);
  // Los contornos de los textos del documento (`text_outline`, en la lista blanca), como en el escritorio.
  useOutlineSync();
  useEffect(() => {
    sync.start();
    return () => sync.stop();
  }, [sync]);
  return (
    <>
      <TabletEditorView
        view={view}
        canUndo={canUndo}
        canRedo={canRedo}
        onUndo={() => useStore.getState().undo()}
        onRedo={() => useStore.getState().redo()}
        onRetry={() => sync.retry()}
      >
        <CanvasView />
      </TabletEditorView>
      <Toasts />
    </>
  );
}
