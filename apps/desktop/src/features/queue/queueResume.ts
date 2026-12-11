import { getApi } from '@/api';
import type { Document } from '@/api/types';
import { findTabByPath, useStore } from '@/store';
import { currentIdOf, isResumable, loadQueue, restoreItems, saveQueue, wasRunning, type SavedQueue } from './queuePersist';
import { addItem, EMPTY_QUEUE, resumedQueue, type QueueItem, type QueueState } from './queueModel';
import { useQueue } from './queueStore';

/**
 * Retomar una cola tras cerrar la app (mejora 4 del plan de usuarios).
 *
 * SEGURIDAD: nada de aquí envía algo a la máquina. Retomar deja la cola PAUSADA en el paso donde iba y, si la
 * persona lo pide, `resume` la lleva a `awaiting`: el paso de confirmación (material, área, lista de
 * comprobación) y el diálogo de inicio de siempre siguen siendo la única puerta. Un trabajo que estaba en la
 * máquina al cerrar NO cuenta como hecho: su copia se vuelve a pedir.
 */

/** Cómo está un archivo de la cola frente a lo que se recordó. */
export type FileState = 'ok' | 'changed' | 'missing';

export interface FileCheck {
  path: string;
  name: string;
  state: FileState;
}

/** Lo que se le muestra a la persona al abrir la app. */
export interface ResumeOffer {
  saved: SavedQueue;
  /** Una por elemento de `saved.items`, en el mismo orden. */
  checks: FileCheck[];
  /** Huellas de los archivos tal como están ahora (pasan a ser la base de la cola retomada). */
  prints: Map<string, string>;
}

export type ResumeChoice = 'resume' | 'later' | 'restart' | 'discard';

/** Huellas conocidas de los archivos de la cola: lo que se compara al abrir la próxima vez. */
export const queuePrints = new Map<string, string>();

/**
 * Huella corta del contenido de un documento (FNV-1a de 64 bits en dos mitades de 32 sobre su JSON). No es
 * criptográfica: solo sirve para notar que el archivo cambió.
 */
export function fingerprint(doc: Document): string {
  const text = JSON.stringify(doc);
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193 ^ text.length;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    h1 = Math.imul(h1 ^ c, 0x01000193);
    h2 = Math.imul(h2 ^ c, 0x85ebca6b) ^ (h2 >>> 13);
  }
  return `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}`;
}

/** Lee `path` y devuelve su huella, o `null` si no se pudo abrir (no existe, se movió o está dañado). */
async function printOf(path: string): Promise<string | null> {
  try {
    return fingerprint(await getApi().loadProject({ path }));
  } catch {
    return null;
  }
}

/** Revisa cada archivo recordado: ¿se puede abrir? ¿es el mismo contenido de la última vez? */
export async function checkFiles(saved: SavedQueue): Promise<{ checks: FileCheck[]; prints: Map<string, string> }> {
  const prints = new Map<string, string>();
  const checks: FileCheck[] = [];
  for (const item of saved.items) {
    const now = await printOf(item.path);
    if (now !== null) prints.set(item.path, now);
    // Sin huella recordada no se puede afirmar que cambió: solo que existe.
    const state: FileState = now === null ? 'missing' : item.fp !== null && item.fp !== now ? 'changed' : 'ok';
    checks.push({ path: item.path, name: item.name, state });
  }
  return { checks, prints };
}

/** ¿Hay una cola a medias? Si sí, revisa sus archivos y devuelve lo que se le ofrece a la persona. */
export async function prepareOffer(): Promise<ResumeOffer | null> {
  const saved = loadQueue();
  if (!saved || !isResumable(saved)) return null;
  return { saved, ...(await checkFiles(saved)) };
}

/** Datos para mostrar: dónde iba, cuánto se hizo, y qué hay que avisar. */
export function describeOffer(o: ResumeOffer) {
  const items = o.saved.items;
  const total = items.reduce((n, i) => (i.status === 'skipped' ? n : n + i.copies), 0);
  const done = items.reduce((n, i) => (i.status === 'skipped' ? n : n + Math.min(i.done, i.copies)), 0);
  const next = (o.saved.current !== null ? items[o.saved.current] : null) ?? items.find((i) => i.status !== 'skipped' && i.status !== 'done' && i.done < i.copies) ?? null;
  return {
    total,
    done,
    next,
    nextCopy: next ? Math.min(next.copies, next.done + 1) : 0,
    interrupted: wasRunning(o.saved),
    missing: o.checks.filter((c) => c.state === 'missing'),
    changed: o.checks.filter((c) => c.state === 'changed'),
    dropped: o.saved.dropped,
  };
}

const app = () => useStore.getState();

/** Elementos restaurados y enlazados a su pestaña si el archivo ya está abierto. */
function bound(items: QueueItem[]): QueueItem[] {
  return items.map((i) => ({ ...i, tabId: i.path ? findTabByPath(app(), i.path) : null }));
}

/**
 * Aplica la decisión de la persona sobre la cola recordada:
 * - `resume`: la cola vuelve con su avance, en el paso donde iba y esperando su confirmación (no envía nada);
 * - `later`: igual, pero pausada y sin abrir nada (se reanuda desde la cola);
 * - `restart`: la lista de siempre, sin copias hechas y detenida;
 * - `discard`: la cola queda vacía.
 * Los archivos que ya no existen se saltan (no se puede abrir lo que no está).
 */
export function applyChoice(offer: ResumeOffer, choice: ResumeChoice): QueueState {
  const store = useQueue.getState();
  const missing = new Set(offer.checks.filter((c) => c.state === 'missing').map((c) => c.path));
  for (const [path, fp] of offer.prints) queuePrints.set(path, fp);
  let state: QueueState;
  if (choice === 'discard') {
    state = EMPTY_QUEUE;
  } else if (choice === 'restart') {
    state = bound(restoreItems(offer.saved, false)).reduce<QueueState>((q, item) => addItem(q, item), EMPTY_QUEUE);
  } else {
    const restored = bound(restoreItems(offer.saved, true)).map((i) => (i.path && missing.has(i.path) && i.status === 'pending' ? { ...i, status: 'skipped' as const } : i));
    state = resumedQueue(restored, currentIdOf(offer.saved, restored));
  }
  useQueue.setState({ offer: null });
  store.update(() => state);
  saveQueue(state, queuePrints);
  return state;
}
