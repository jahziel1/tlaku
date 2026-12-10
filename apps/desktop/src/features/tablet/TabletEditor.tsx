import { useEffect } from 'react';
import { Redo2, Undo2 } from 'lucide-react';
import { getTabletTransport } from '@/api/remote';
import { CanvasView } from '@/features/canvas';
import { ToolPalette } from '@/features/shell/ToolPalette';
import { Toasts } from '@/features/shell/Toasts';
import { t } from '@/i18n';
import { useStore } from '@/store';
import { getTabletSync, useTabletSync, type SyncView } from './sync';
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
}

/**
 * El editor de la tablet, sin lógica: barra con el nombre de la pestaña, el estado de la sincronización
 * y deshacer/rehacer, y el lienzo. La interfaz táctil propia (barra inferior, zonas de 44 px, barra
 * flotante) se monta encima de esto en la fase T2b-2.
 */
export function TabletEditorView({ view, canUndo, canRedo, onUndo, onRedo, onRetry, children }: TabletEditorViewProps) {
  const loaded = view.tabId !== null;
  return (
    <div className="tablet-editor">
      <header className="tablet-editor__bar">
        <strong className="tablet-editor__name">{loaded ? view.name : t('tablet.app.title')}</strong>
        <span className="tablet-editor__sync" role="status" data-status={view.status}>
          {syncText(view)}
        </span>
        {view.gaveUp && (
          <button type="button" className="btn" onClick={onRetry}>
            {t('tablet.app.retry')}
          </button>
        )}
        <span className="tablet-editor__spacer" />
        <button type="button" className="btn btn--icon" aria-label={t('tablet.editor.undo')} disabled={!canUndo} onClick={onUndo}>
          <Undo2 size={18} aria-hidden="true" />
        </button>
        <button type="button" className="btn btn--icon" aria-label={t('tablet.editor.redo')} disabled={!canRedo} onClick={onRedo}>
          <Redo2 size={18} aria-hidden="true" />
        </button>
      </header>
      {loaded ? (
        <div className="tablet-editor__body">
          <ToolPalette />
          <main className="tablet-editor__main">{children}</main>
        </div>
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
