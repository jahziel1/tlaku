import { getApi } from '@/api';
import type { ScriptFailure, ScriptMeta } from '@/api/types';
import { proposeScriptResult, tabRevision } from '@/features/mcpLive/handlers';
import { getLanguage, t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { tabDoc, useStore } from '@/store';
import { activeBedMm } from './bedMm';
import { scriptName } from './paramValues';
import { SCRIPT_EXAMPLES } from './scriptExamples';
import { applyMeta, closeScriptsDialog, loadBuiltInScript, useScripts } from './scriptsStore';

/** Cuánto espera el formulario después de la última tecla del editor antes de volver a leer la declaración. */
export const INSPECT_DELAY_MS = 350;

const fail = (message: string): ScriptFailure => ({ message, line: null, column: null });

/** Texto de un fallo con su posición: «Línea 12, columna 5: …». */
export function describeFailure(f: ScriptFailure): string {
  if (f.line !== null && f.column !== null) return t('scripts.errorAt', { line: f.line, column: f.column, message: f.message });
  if (f.line !== null) return t('scripts.errorAtLine', { line: f.line, message: f.message });
  return f.message;
}

/**
 * Lee lo que declara el código del editor (`script_inspect`: nombre, descripción y `params`) y arma el formulario.
 * Evalúa el archivo en el motor aislado pero **no corre `run`** ni toca el diseño. Devuelve la declaración o `null`
 * si falló (el motivo queda en `inspectError`) o si el código cambió mientras se leía.
 */
export async function inspectScript(): Promise<ScriptMeta | null> {
  const source = useScripts.getState().source;
  if (source.trim() === '') {
    useScripts.setState({ meta: null, metaFor: null, inspectError: null, inspecting: false });
    return null;
  }
  useScripts.setState({ inspecting: true });
  let reply;
  try {
    reply = await getApi().scriptInspect({ source });
  } catch (e) {
    useScripts.setState({ inspecting: false, inspectError: fail(t('scripts.error.run', { error: errorMessage(e) })) });
    return null;
  }
  // El código cambió mientras se leía: ya viene otra lectura.
  if (useScripts.getState().source !== source) return null;
  if (reply.status === 'error') {
    useScripts.setState({ inspecting: false, meta: null, metaFor: null, inspectError: reply.error });
    return null;
  }
  applyMeta(source, reply.meta);
  return reply.meta;
}

/** Pone un ejemplo en el editor. Si el código tiene cambios sin guardar, pide una segunda pulsación para reemplazarlo. `true` si lo cargó. */
export function loadExample(id: string): boolean {
  const example = SCRIPT_EXAMPLES.find((e) => e.id === id);
  if (!example) return false;
  const s = useScripts.getState();
  const dirty = s.source.trim() !== '' && s.source !== s.savedSource;
  if (dirty && s.pendingExample !== id) {
    useScripts.setState({ pendingExample: id });
    return false;
  }
  loadBuiltInScript(example.source);
  return true;
}

/**
 * «Vista previa»: corre el script sobre una **copia** del diseño de la pestaña activa (con la selección actual y los
 * valores del formulario) y abre la ventana Antes/Propuesta. Es lo único que ejecuta `run`, y solo cuando la persona
 * lo pide. Aplicar es una sola entrada de historial («Script: …»); Descartar y Ajustar no cambian nada. Nunca toca
 * la máquina.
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
  useScripts.setState({ running: true, error: null, result: null });
  // El formulario tiene que ser el de este código: si todavía no se leyó (o se escribió después), se lee ahora.
  const meta = state.metaFor === state.source ? state.meta : await inspectScript();
  if (useScripts.getState().source !== state.source) {
    useScripts.setState({ running: false });
    return;
  }
  const values = meta ? useScripts.getState().values : {};
  const revision = tabRevision(useStore.getState(), tabId);
  let reply;
  try {
    reply = await getApi().scriptRun({ source: state.source, document: doc, selection: [...s.selectedIds], values, bed_mm: activeBedMm() });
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
  const label = meta ? scriptName(meta, getLanguage()) : reply.name;
  const decision = proposeScriptResult({ tabId, name: label, document: reply.document });
  if (decision === null) {
    useScripts.setState({ running: false, error: fail(t('scripts.error.blocked')) });
    return;
  }
  useScripts.setState({ running: false, result });
  // Aplicado: el diseño ya cambió, el diálogo sobra. Descartado, ajustado o caducado: vuelve el diálogo con el código y los valores.
  if ((await decision) === 'applied') closeScriptsDialog();
}
