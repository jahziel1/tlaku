import { useEffect, useId, useRef } from 'react';
import { useHelpUi } from '@/features/help/helpStore';
import { t, tn } from '@/i18n';
import { useProposals } from '@/features/mcpLive/proposalStore';
import { useStore } from '@/store';
import { Modal } from '@/ui/Modal';
import { ScriptEditor } from './ScriptEditor';
import { ScriptParams } from './ScriptParams';
import { describeFailure, INSPECT_DELAY_MS, inspectScript, loadExample, previewScript } from './scriptActions';
import { SCRIPT_EXAMPLES } from './scriptExamples';
import { openScriptFromDisk, saveScriptToDisk } from './scriptFiles';
import { closeScriptsDialog, setScriptSource, useScripts } from './scriptsStore';
import './scripts.css';

/**
 * Diálogo «Scripts de diseño»: editor de código, abrir y guardar `.tlakuscript` y «Vista previa». El script
 * solo **propone** operaciones de diseño: la vista previa usa la ventana Antes/Propuesta del MCP y Aplicar es una
 * sola entrada de historial. Nunca toca la máquina. Diseño: `docs/diseno-scripts.md`.
 */
function Dialog() {
  const titleId = useId();
  const noteId = useId();
  const errorId = useId();
  const { source, fileName, running, error, result, fromFile, autoInspect, metaFor, pendingExample, focusForm } = useScripts();
  const selected = useStore((s) => s.selectedIds.length);
  const openManual = useHelpUi((s) => s.openManual);
  const body = useRef<HTMLDivElement>(null);

  // El formulario se vuelve a leer, con retardo, al escribir (nunca corre `run`). Un script de un archivo espera a que lo pidan.
  useEffect(() => {
    if (!autoInspect || metaFor === source) return;
    const timer = setTimeout(() => void inspectScript(), INSPECT_DELAY_MS);
    return () => clearTimeout(timer);
  }, [source, autoInspect, metaFor]);

  // «Ajustar» en la propuesta: el foco vuelve al primer campo del formulario (o al editor si no hay).
  useEffect(() => {
    if (!focusForm) return;
    useScripts.setState({ focusForm: false });
    const field = body.current?.querySelector<HTMLElement>('[data-testid="script-params"] input, [data-testid="script-params"] select, [data-testid="script-params"] textarea');
    (field ?? body.current?.querySelector<HTMLElement>('.script-editor__text'))?.focus();
  }, [focusForm]);

  return (
    <Modal labelId={titleId} onClose={closeScriptsDialog} portal backdropClassName="mc-backdrop" cardClassName="mc-modal scripts-modal" initialFocus="[data-autofocus]" guardOutside>
      <header className="mc-modal__head">
        <h2 id={titleId} className="mc-modal__title">
          {t('scripts.title')}
        </h2>
        <span className="hint scripts__file">{fileName ? t('scripts.file', { name: fileName }) : t('scripts.file.none')}</span>
      </header>
      <div ref={body} className="mc-modal__body scripts__body">
        <p className="hint">{t('scripts.intro')}</p>
        <p className="hint">{t('scripts.safety')}</p>
        {fromFile && (
          <p className="hint hint--danger" role="note">
            {t('scripts.review')}
          </p>
        )}
        <div className="scripts__examples" role="group" aria-label={t('scripts.examples.label')}>
          <span className="hint">{t('scripts.examples.label')}</span>
          {SCRIPT_EXAMPLES.map((ex) => (
            <button key={ex.id} type="button" className="btn" onClick={() => loadExample(ex.id)} disabled={running}>
              {t(ex.title)}
            </button>
          ))}
        </div>
        {pendingExample && (
          <p className="hint hint--danger" role="status">
            {t('scripts.examples.replace', { name: t(SCRIPT_EXAMPLES.find((e) => e.id === pendingExample)?.title ?? 'scripts.examples.label') })}
          </p>
        )}
        <ScriptParams />
        <ScriptEditor value={source} onChange={setScriptSource} errorLine={error?.line ?? null} describedBy={error ? `${noteId} ${errorId}` : noteId} />
        <p id={noteId} className="hint">
          {selected > 0 ? tn('scripts.selection', selected) : t('scripts.selection.none')}
        </p>
        {error && (
          <div id={errorId} className="scripts__error" role="alert">
            <strong>{t('scripts.error.title')}</strong>
            <span>{describeFailure(error)}</span>
          </div>
        )}
        {result && (
          <div className="scripts__result" role="status">
            <span>{result.ops === 0 ? t('scripts.result.empty') : tn('scripts.result.ran', result.ops, { ms: result.ms })}</span>
            {result.notes.length > 0 && (
              <details open>
                <summary>{t('scripts.result.notes')}</summary>
                <ul>
                  {result.notes.map((n, i) => (
                    <li key={i}>{n}</li>
                  ))}
                </ul>
              </details>
            )}
          </div>
        )}
      </div>
      <div className="mc-modal__foot scripts__foot">
        <button type="button" className="btn" onClick={() => openManual('06d-scripts.md')}>
          {t('scripts.manual')}
        </button>
        <span className="scripts__spacer" />
        <button type="button" className="btn" onClick={() => void openScriptFromDisk()} disabled={running}>
          {t('scripts.open')}
        </button>
        <button type="button" className="btn" onClick={() => void saveScriptToDisk()} disabled={running}>
          {t('scripts.save')}
        </button>
        <button type="button" className="btn" onClick={closeScriptsDialog}>
          {t('scripts.close')}
        </button>
        <button type="button" className="btn btn--accent" data-autofocus="" onClick={() => void previewScript()} disabled={running || source.trim() === ''}>
          {running ? t('scripts.running') : t('scripts.preview')}
        </button>
      </div>
    </Modal>
  );
}

/**
 * Punto de montaje (lo monta el shell). Mientras la ventana Antes/Propuesta de un script está abierta, el diálogo
 * se esconde (queda su código y su estado) y vuelve al decidir.
 */
export function ScriptsDialog() {
  const open = useScripts((s) => s.open);
  const proposing = useProposals((s) => s.open.some((p) => p.source === 'script'));
  return open && !proposing ? <Dialog /> : null;
}
