/**
 * Lógica de la hoja «Scripts» de la tablet (S3-B), sin interfaz para poder probarla sola:
 * - los scripts guardados **en la tablet** (`localStorage`, con tope de cantidad y de tamaño: nada sale de
 *   la tablet ni va a la computadora);
 * - la corrida (`script_run` por el canal de la tablet) y el aplicar (un solo paso de historial).
 *
 * Abrir o cargar un script **nunca** lo ejecuta: lo único que corre `run` es `runOnTablet`, y solo cuando
 * la persona pulsa «Vista previa». Lo que se calcula no toca el diseño hasta que se aplica.
 */
import { getApi } from '@/api';
import type { Document, ScriptFailure, ScriptSummary } from '@/api/types';
import { baseName } from '@/features/history/paths';
import { activeBedMm } from '@/features/scripts/bedMm';
import { inspectScript } from '@/features/scripts/scriptActions';
import { scriptName } from '@/features/scripts/paramValues';
import { useScripts } from '@/features/scripts/scriptsStore';
import { getLanguage, t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { readPref, writePref } from '@/lib/platform';
import { tabDoc, useStore } from '@/store';

/** Cuántos scripts caben guardados en la tablet. */
export const MAX_SAVED = 20;
/** Tamaño máximo de un script (igual que el motor: 64 KiB de código). */
export const MAX_SCRIPT_BYTES = 64 * 1024;
/** Tope de todo lo guardado (el almacenamiento del navegador es chico y se comparte con lo demás). */
export const MAX_TOTAL_BYTES = 512 * 1024;
const KEY = 'tablet.scripts.v1';

export interface SavedScript {
  id: string;
  name: string;
  source: string;
  savedAt: number;
}

const bytes = (s: string): number => new TextEncoder().encode(s).length;

function isSaved(v: unknown): v is SavedScript {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  return typeof o.id === 'string' && typeof o.name === 'string' && typeof o.source === 'string' && typeof o.savedAt === 'number';
}

/** Los scripts guardados en esta tablet (lo ilegible o de más se ignora). */
export function loadSaved(): SavedScript[] {
  const raw = readPref(KEY);
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter(isSaved).slice(0, MAX_SAVED) : [];
  } catch {
    return [];
  }
}

/** Escribe y comprueba que quedó (sin almacenamiento, `writePref` no avisa). */
function persist(list: SavedScript[]): boolean {
  writePref(KEY, JSON.stringify(list));
  return readPref(KEY) === JSON.stringify(list);
}

export type SaveOutcome = { ok: true; saved: SavedScript[]; replaced: boolean } | { ok: false; reason: 'empty' | 'tooBig' | 'tooMany' | 'full' | 'noStorage' };

/** Guarda el código con ese nombre (un nombre repetido lo reemplaza). */
export function saveSource(name: string, source: string): SaveOutcome {
  const clean = name.trim().slice(0, 80) || t('tablet.scripts.untitled');
  if (source.trim() === '') return { ok: false, reason: 'empty' };
  if (bytes(source) > MAX_SCRIPT_BYTES) return { ok: false, reason: 'tooBig' };
  const list = loadSaved();
  const same = list.find((s) => s.name === clean);
  if (!same && list.length >= MAX_SAVED) return { ok: false, reason: 'tooMany' };
  const next: SavedScript = { id: same?.id ?? `s${Date.now().toString(36)}${list.length}`, name: clean, source, savedAt: Date.now() };
  const saved = same ? list.map((s) => (s.id === same.id ? next : s)) : [...list, next];
  if (saved.reduce((n, s) => n + bytes(s.source), 0) > MAX_TOTAL_BYTES) return { ok: false, reason: 'full' };
  if (!persist(saved)) return { ok: false, reason: 'noStorage' };
  return { ok: true, saved, replaced: !!same };
}

/** Borra un guardado; devuelve la lista que queda. */
export function deleteSaved(id: string): SavedScript[] {
  const rest = loadSaved().filter((s) => s.id !== id);
  persist(rest);
  return rest;
}

/** Nombre para mostrar de un archivo: sin la extensión. */
export function nameFromFile(fileName: string): string {
  return baseName(fileName).replace(/\.(tlakuscript|js|txt)$/i, '') || fileName;
}

/** Lee el texto de un archivo elegido en la tablet. **No lo ejecuta ni lo inspecciona.** */
export async function readScriptFile(file: Blob & { name?: string }): Promise<{ ok: true; text: string } | { ok: false; message: string }> {
  if (file.size > MAX_SCRIPT_BYTES) return { ok: false, message: t('tablet.scripts.fileTooBig', { kib: MAX_SCRIPT_BYTES / 1024 }) };
  try {
    return { ok: true, text: await file.text() };
  } catch (e) {
    return { ok: false, message: t('tablet.scripts.fileError', { error: errorMessage(e) }) };
  }
}

/** Lo que propuso el script, listo para mostrar y aplicar. */
export interface TabletProposal {
  name: string;
  document: Document;
  summary: ScriptSummary;
  notes: string[];
  ms: number;
  /** Revisión del diseño sobre la que se calculó: si cambió, la propuesta caducó. */
  revision: number;
}

export type RunOutcome = { kind: 'proposal'; proposal: TabletProposal } | { kind: 'empty'; ms: number; ops: number; notes: string[] } | { kind: 'error'; failure: ScriptFailure };

const fail = (message: string): RunOutcome => ({ kind: 'error', failure: { message, line: null, column: null } });

/**
 * «Vista previa»: corre el script del editor (con los valores del formulario y la selección) sobre una copia del
 * diseño de la tablet, en la computadora. Si el formulario no es de este código, lo lee antes. No cambia el diseño.
 */
export async function runOnTablet(): Promise<RunOutcome> {
  const state = useScripts.getState();
  const s = useStore.getState();
  const doc = tabDoc(s, s.activeTabId);
  if (!doc) return fail(t('scripts.error.noDesign'));
  const source = state.source;
  const meta = state.metaFor === source ? state.meta : await inspectScript();
  if (useScripts.getState().source !== source) return fail(t('tablet.scripts.changed'));
  const values = meta ? useScripts.getState().values : {};
  const revision = useStore.getState().revision;
  let reply;
  try {
    reply = await getApi().scriptRun({ source, document: doc, selection: [...s.selectedIds], values, bed_mm: activeBedMm() });
  } catch (e) {
    return fail(t('scripts.error.run', { error: errorMessage(e) }));
  }
  if (reply.status === 'error') return { kind: 'error', failure: reply.error };
  const { created, changed, deleted } = reply.summary;
  if (created + changed + deleted === 0) return { kind: 'empty', ms: reply.stats.ms, ops: reply.stats.ops, notes: reply.notes };
  const name = meta ? scriptName(meta, getLanguage()) : reply.name;
  return { kind: 'proposal', proposal: { name, document: reply.document, summary: reply.summary, notes: reply.notes, ms: reply.stats.ms, revision } };
}

/**
 * «Aplicar»: el diseño de la tablet pasa a ser la propuesta en **una sola entrada de historial** («Script: nombre»).
 * `false` si el diseño cambió mientras tanto (la propuesta caducó y no se toca nada).
 */
export function applyProposal(p: TabletProposal): boolean {
  const s = useStore.getState();
  if (s.revision !== p.revision) return false;
  const changed = s.applyAgentDocument(p.document, p.name.trim() || t('scripts.defaultLabel'), 'script');
  if (changed) useStore.getState().notify('success', t('tablet.scripts.applied', { name: p.name }));
  return true;
}
