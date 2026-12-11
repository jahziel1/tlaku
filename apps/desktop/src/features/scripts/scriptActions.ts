import { getApi } from '@/api';
import type { ScriptFailure } from '@/api/types';
import { proposeScriptResult, tabRevision } from '@/features/mcpLive/handlers';
import { t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { tabDoc, useStore } from '@/store';
import { closeScriptsDialog, useScripts } from './scriptsStore';

const fail = (message: string): ScriptFailure => ({ message, line: null, column: null });

/** Texto de un fallo con su posición: «Línea 12, columna 5: …». */
export function describeFailure(f: ScriptFailure): string {
  if (f.line !== null && f.column !== null) return t('scripts.errorAt', { line: f.line, column: f.column, message: f.message });
  if (f.line !== null) return t('scripts.errorAtLine', { line: f.line, message: f.message });
  return f.message;
}

/**
 * «Vista previa»: corre el script sobre una **copia** del diseño de la pestaña activa (con la selección actual) y
 * abre la ventana Antes/Propuesta. Es lo único que ejecuta código del script, y solo cuando la persona lo pide.
 * Aplicar es una sola entrada de historial («Script: …»); Descartar no cambia nada. Nunca toca la máquina.
 */
export async function previewScript(): Promise<void> {
  const state = useScripts.getState();
  if (state.running) return;
  const s = useStore.getState();
  const tabId = s.activeTabId;
  const doc = tabDoc(s, tabId);
  if (!doc) {
    useScripts.setState({ error: fail(t('scripts.error.noDesign')), result: null });
    return;
  }
  const revision = tabRevision(s, tabId);
  useScripts.setState({ running: true, error: null, result: null });
  let reply;
  try {
    reply = await getApi().scriptRun({ source: state.source, document: doc, selection: [...s.selectedIds] });
  } catch (e) {
    useScripts.setState({ running: false, error: fail(t('scripts.error.run', { error: errorMessage(e) })) });
    return;
  }
  if (reply.status === 'error') {
    useScripts.setState({ running: false, error: reply.error });
    return;
  }
  const result = { ms: reply.stats.ms, ops: reply.stats.ops, notes: reply.notes };
  const { created, changed, deleted } = reply.summary;
  if (created + changed + deleted === 0) {
    useScripts.setState({ running: false, result });
    return;
  }
  // El diseño cambió mientras se calculaba: la propuesta ya no corresponde a lo que hay.
  if (tabRevision(useStore.getState(), tabId) !== revision) {
    useScripts.setState({ running: false });
    useStore.getState().notify('info', t('scripts.proposal.expiredChange'));
    return;
  }
  const decision = proposeScriptResult({ tabId, name: reply.name, document: reply.document });
  if (decision === null) {
    useScripts.setState({ running: false, error: fail(t('scripts.error.blocked')) });
    return;
  }
  useScripts.setState({ running: false, result });
  // Aplicado: el diseño ya cambió, el diálogo sobra. Descartado o caducado: vuelve el diálogo con el código.
  if ((await decision) === 'applied') closeScriptsDialog();
}
