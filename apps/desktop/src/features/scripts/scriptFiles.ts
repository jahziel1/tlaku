import { getApi, getApiKind } from '@/api';
import { baseName, extensionOf, withExtension } from '@/features/history/paths';
import { t } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { useStore } from '@/store';
import { loadScriptText, useScripts } from './scriptsStore';

/** Extensión de los scripts de Tlaku (texto JavaScript UTF-8). */
export const SCRIPT_EXTENSION = 'tlakuscript';
export const DEFAULT_SCRIPT_NAME = 'script.tlakuscript';

const state = () => useStore.getState();

/** ¿La ruta es un script de Tlaku? (Lo que llega desde fuera se carga en el diálogo, nunca se ejecuta.) */
export function isScriptPath(path: string): boolean {
  return extensionOf(path) === SCRIPT_EXTENSION;
}

/** Modo simulado: no hay diálogo nativo; «Abrir…» vuelve a abrir lo último que se guardó. */
let lastMockPath: string | null = null;

async function pickToOpen(): Promise<string | null> {
  if (getApiKind() !== 'tauri') return lastMockPath;
  const dialog = await import('@tauri-apps/plugin-dialog');
  const picked = await dialog.open({
    multiple: false,
    directory: false,
    filters: [{ name: t('scripts.file.filter'), extensions: [SCRIPT_EXTENSION, 'js', 'txt'] }],
    title: t('scripts.file.openTitle'),
  });
  return typeof picked === 'string' ? picked : null;
}

async function pickToSave(): Promise<string | null> {
  if (getApiKind() !== 'tauri') return DEFAULT_SCRIPT_NAME;
  const dialog = await import('@tauri-apps/plugin-dialog');
  return (await dialog.save({ filters: [{ name: t('scripts.file.filter'), extensions: [SCRIPT_EXTENSION] }], defaultPath: DEFAULT_SCRIPT_NAME, title: t('scripts.file.saveTitle') })) ?? null;
}

/** Lee un archivo de script y lo deja en el editor, con el aviso de revisarlo. No lo ejecuta. `true` si cargó. */
export async function openScriptFile(path: string): Promise<boolean> {
  try {
    const text = await getApi().readSettingsBackup({ path });
    loadScriptText(text, baseName(path));
    state().notify('info', t('scripts.notice.opened', { name: baseName(path) }));
    return true;
  } catch (e) {
    state().notify('error', t('scripts.error.read', { error: errorMessage(e) }));
    return false;
  }
}

/** «Abrir…» del diálogo: elige un archivo y lo carga. */
export async function openScriptFromDisk(): Promise<boolean> {
  const path = await pickToOpen();
  return path ? openScriptFile(path) : false;
}

/** «Guardar…»: guarda el código donde elija la persona (mismo comando atómico que los respaldos de texto). `true` si se guardó. */
export async function saveScriptToDisk(): Promise<boolean> {
  const source = useScripts.getState().source;
  const picked = await pickToSave();
  if (!picked) return false;
  const path = withExtension(picked, SCRIPT_EXTENSION);
  try {
    await getApi().writeSettingsBackup({ path, text: source });
  } catch (e) {
    state().notify('error', t('scripts.error.save', { error: errorMessage(e) }));
    return false;
  }
  lastMockPath = path;
  useScripts.setState({ fileName: baseName(path) });
  state().notify('success', t('scripts.notice.saved', { path }));
  return true;
}
