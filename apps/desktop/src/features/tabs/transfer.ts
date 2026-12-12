import { create } from 'zustand';
import { askChoice } from '@/features/history/prompt';
import { t } from '@/i18n';
import { tabLabel, tabViews, useStore } from '@/store';

/**
 * Mandar la selección de una pestaña a otra: arrastrando desde el lienzo hasta una pestaña de la barra o,
 * con teclado, desde el menú de la pestaña o los comandos «Copiar/Mover la selección a la pestaña…».
 * La lógica del documento vive en `sendObjectsToTab` (store/tabs.ts); aquí solo está la interfaz.
 */

const state = () => useStore.getState();

/** Estado del arrastre en curso: sobre qué pestaña está el puntero (para resaltarla) y si soltaría como «mover». */
interface DropState {
  over: string | null;
  move: boolean;
  set: (over: string | null, move: boolean) => void;
}

export const useTabDrop = create<DropState>()((set, get) => ({
  over: null,
  move: false,
  set: (over, move) => {
    if (get().over !== over || get().move !== move) set({ over, move });
  },
}));

/** Id de la pestaña (que no es la activa) que hay bajo el punto de pantalla `x`,`y`, o `null`. */
export function tabIdAt(x: number, y: number): string | null {
  const at = typeof document.elementFromPoint === 'function' ? document.elementFromPoint(x, y) : null;
  const id = at?.closest<HTMLElement>('[data-tab-id]')?.dataset.tabId ?? null;
  return id && id !== state().activeTabId ? id : null;
}

/** Nombre de una pestaña tal como lo ve el usuario. */
function nameOfTab(id: string): string {
  const views = tabViews(state());
  const v = views.find((x) => x.id === id);
  return v ? tabLabel(v, views.length > 1) : '';
}

/** Texto del consejo junto al puntero mientras se arrastra sobre una pestaña. */
export function dropTip(id: string, move: boolean): string {
  return t(move ? 'tabs.drop.move' : 'tabs.drop.copy', { name: nameOfTab(id) });
}

/** Manda la selección actual a la pestaña `targetId` (copiar o mover). `true` si se mandó algo. */
export function sendSelectionToTab(targetId: string, move: boolean): boolean {
  const s = state();
  const name = nameOfTab(targetId);
  const made = s.sendObjectsToTab(s.selectedIds, targetId, { move });
  if (!made) {
    if (move && s.selectedIds.length > 0 && s.tabs.some((e) => e.id === targetId)) s.notifyKey('info', 'tabs.send.nothing');
    return false;
  }
  s.notify('success', t(move ? 'tabs.send.moved' : 'tabs.send.copied', { name }));
  void state().computePreview();
  return true;
}

/** Pregunta a qué pestaña mandar la selección (la vía accesible, sin arrastrar) y la manda. */
export async function pickTabAndSend(move: boolean): Promise<boolean> {
  const s = state();
  if (s.selectedIds.length === 0 || s.tabs.length < 2) return false;
  const others = tabViews(s).filter((v) => !v.active);
  const id = await askChoice({
    title: t(move ? 'tabs.cmd.moveTo' : 'tabs.cmd.copyTo'),
    message: t('tabs.send.pickAsk', { n: s.selectedIds.length }),
    choices: [
      ...others.map((v) => ({ id: v.id, label: `${t(move ? 'tabs.send.pickMove' : 'tabs.send.pickCopy')} «${tabLabel(v, true)}»`, tone: 'accent' as const })),
      { id: 'cancel', label: t('tabs.send.cancel') },
    ],
    cancelId: 'cancel',
  });
  return id !== 'cancel' && sendSelectionToTab(id, move);
}
