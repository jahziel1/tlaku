import { getApi, getApiKind } from '@/api';
import { baseName, extensionOf } from '@/features/history/paths';
import { t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { useStore } from '@/store';
import { SCRIPT_EXTENSION } from './scriptFiles';
import { loadScriptText, useScripts } from './scriptsStore';

/**
 * «Mis scripts»: la carpeta propia de la app (`src-tauri/src/script/mine.rs`). Nada de aquí ejecuta ni inspecciona un
 * script: abrir uno de «Mis scripts» se trata como código ajeno (se carga y espera a «Leer parámetros»), igual que
 * abrir un archivo del disco. Importar y exportar usan el diálogo de archivos.
 */

const notify = (kind: 'info' | 'success' | 'error', message: string) => useStore.getState().notify(kind, message);

/** Vuelve a leer la lista (solo nombres, fechas y tamaños). */
export async function refreshMine(): Promise<void> {
  try {
    useScripts.setState({ mine: await getApi().scriptMineList() });
  } catch (e) {
    notify('error', t('scripts.mine.error.list', { error: errorMessage(e) }));
  }
}

/** Un nombre para ofrecer al guardar: el que ya tiene en «Mis scripts», el del archivo o el que declara el código. */
export function suggestedMineName(): string {
  const s = useScripts.getState();
  if (s.mineName) return s.mineName;
  if (s.fileName) return s.fileName.replace(/\.[^.]*$/, '');
  return s.meta?.name ?? '';
}

/** Abre un script de «Mis scripts»: carga el texto **sin inspeccionarlo ni ejecutarlo** y avisa que se revise. */
export async function openMine(name: string): Promise<boolean> {
  try {
    const text = await getApi().scriptMineLoad({ name });
    loadScriptText(text, name);
    useScripts.setState({ mineName: name, mineDraft: name });
    notify('info', t('scripts.notice.opened', { name }));
    return true;
  } catch (e) {
    notify('error', t('scripts.mine.error.open', { error: errorMessage(e) }));
    return false;
  }
}

/**
 * «Guardar en Mis scripts». Si el nombre ya existe y no es el del script que se abrió de ahí, pide una segunda pulsación
 * para reemplazarlo. `true` si se guardó.
 */
export async function saveToMine(): Promise<boolean> {
  const s = useScripts.getState();
  const name = (s.mineDraft.trim() || suggestedMineName()).trim();
  if (name === '') {
    notify('error', t('scripts.mine.error.noName'));
    return false;
  }
  const exists = s.mine.some((m) => m.name.toLowerCase() === name.toLowerCase());
  const same = s.mineName !== null && s.mineName.toLowerCase() === name.toLowerCase();
  if (exists && !same && !(s.minePending?.kind === 'overwrite' && s.minePending.name === name)) {
    useScripts.setState({ minePending: { kind: 'overwrite', name } });
    return false;
  }
  try {
    const info = await getApi().scriptMineSave({ name, source: s.source });
    useScripts.setState({ mineName: info.name, mineDraft: info.name, fileName: info.name, savedSource: s.source, minePending: null });
    await refreshMine();
    notify('success', t('scripts.mine.saved', { name: info.name }));
    return true;
  } catch (e) {
    useScripts.setState({ minePending: null });
    notify('error', t('scripts.mine.error.save', { error: errorMessage(e) }));
    return false;
  }
}

/** «Borrar»: pide una segunda pulsación (es un borrado normal, sin papelera). `true` si se borró. */
export async function deleteMine(name: string): Promise<boolean> {
  const s = useScripts.getState();
  if (!(s.minePending?.kind === 'delete' && s.minePending.name === name)) {
    useScripts.setState({ minePending: { kind: 'delete', name } });
    return false;
  }
  try {
    await getApi().scriptMineDelete({ name });
    useScripts.setState((cur) => ({ minePending: null, mineName: cur.mineName === name ? null : cur.mineName }));
    await refreshMine();
    notify('info', t('scripts.mine.deleted', { name }));
    return true;
  } catch (e) {
    useScripts.setState({ minePending: null });
    notify('error', t('scripts.mine.error.delete', { error: errorMessage(e) }));
    return false;
  }
}

/** La persona se arrepintió de borrar o de reemplazar. */
export function cancelMinePending(): void {
  useScripts.setState({ minePending: null });
}

/** Modo simulado: sin diálogo nativo, «Importar» y «Exportar» usan lo último que se exportó. */
let lastMockPath: string | null = null;

async function pickToImport(): Promise<string | null> {
  if (getApiKind() !== 'tauri') return lastMockPath;
  const dialog = await import('@tauri-apps/plugin-dialog');
  const picked = await dialog.open({ multiple: false, directory: false, filters: [{ name: t('scripts.file.filter'), extensions: [SCRIPT_EXTENSION, 'js', 'txt'] }], title: t('scripts.mine.importTitle') });
  return typeof picked === 'string' ? picked : null;
}

async function pickToExport(name: string): Promise<string | null> {
  if (getApiKind() !== 'tauri') return `${name}.${SCRIPT_EXTENSION}`;
  const dialog = await import('@tauri-apps/plugin-dialog');
  return (await dialog.save({ filters: [{ name: t('scripts.file.filter'), extensions: [SCRIPT_EXTENSION] }], defaultPath: `${name}.${SCRIPT_EXTENSION}`, title: t('scripts.mine.exportTitle') })) ?? null;
}

/** «Importar…»: copia un `.tlakuscript` elegido a «Mis scripts». **No lo carga, no lo inspecciona ni lo ejecuta.** */
export async function importToMine(): Promise<boolean> {
  const path = await pickToImport();
  if (!path) return false;
  try {
    const text = await getApi().readSettingsBackup({ path });
    const stem = baseName(path).replace(/\.[^.]*$/, '');
    const info = await getApi().scriptMineSave({ name: stem, source: text });
    await refreshMine();
    notify('success', t('scripts.mine.imported', { name: info.name }));
    return true;
  } catch (e) {
    notify('error', t('scripts.mine.error.import', { error: errorMessage(e) }));
    return false;
  }
}

/** «Exportar…»: guarda una copia de un script de «Mis scripts» donde elija la persona (guardar como). */
export async function exportMine(name: string): Promise<boolean> {
  const picked = await pickToExport(name);
  if (!picked) return false;
  const path = extensionOf(picked) === '' ? `${picked}.${SCRIPT_EXTENSION}` : picked;
  try {
    const text = await getApi().scriptMineLoad({ name });
    await getApi().writeSettingsBackup({ path, text });
    lastMockPath = path;
    notify('success', t('scripts.notice.saved', { path }));
    return true;
  } catch (e) {
    notify('error', t('scripts.mine.error.export', { error: errorMessage(e) }));
    return false;
  }
}
