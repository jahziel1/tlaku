import { readPref, writePref } from '@/lib/platform';
import { MAX_ITEMS, MAX_COPIES, makeItem, type QueueItem, type QueueItemStatus, type QueueRun, type QueueState } from './queueModel';

/**
 * La cola se recuerda entre sesiones en `localStorage` (clave `tlaku.queue`): su definición (qué archivos, cuántas
 * copias, qué aviso) y, desde la versión 2, su AVANCE (copias hechas, en qué trabajo iba y si había uno en la
 * máquina al cerrar) más una huella del contenido de cada archivo para avisar si cambió.
 *
 * SEGURIDAD: recordar el avance no manda nada. Al abrir la app, una cola a medias solo se OFRECE retomar
 * (`QueueResumeDialog`); retomar la deja en el paso donde iba, que sigue pidiendo su confirmación y el diálogo de
 * inicio de siempre. El estado `running` nunca se restaura: un trabajo que estaba en la máquina al cerrar no
 * cuenta como hecho y su copia se vuelve a pedir. Solo se recuerdan los trabajos que tienen archivo (una pestaña
 * sin guardar no se puede reabrir; se cuentan en `dropped` para avisarlo).
 */
export const QUEUE_KEY = 'queue';

/** Un trabajo recordado. */
export interface SavedItem {
  name: string;
  path: string;
  copies: number;
  note: string;
  /** Copias terminadas. */
  done: number;
  status: QueueItemStatus;
  /** Huella del contenido del archivo la última vez que la cola avanzó; `null` si no se conoce. */
  fp: string | null;
}

export interface SavedQueue {
  items: SavedItem[];
  /** Estado de la cola al guardar (`idle` si viene del formato viejo, que no lo guardaba). */
  run: QueueRun;
  /** Posición, entre `items`, del trabajo que corría o esperaba confirmación; `null` si ninguno. */
  current: number | null;
  /** Trabajos sin archivo (pestañas sin guardar) con copias por hacer que no se pudieron recordar. */
  dropped: number;
}

const STATUSES: readonly QueueItemStatus[] = ['pending', 'done', 'skipped', 'failed'];
const RUNS: readonly QueueRun[] = ['idle', 'awaiting', 'running', 'paused', 'stopped', 'done'];

/** Guarda la cola (la lista, su avance y las huellas conocidas de los archivos). */
export function saveQueue(q: QueueState, prints: ReadonlyMap<string, string> = new Map()): void {
  const withPath = q.items.filter((i): i is QueueItem & { path: string } => i.path !== null);
  const dropped = q.items.filter((i) => i.path === null && i.status !== 'skipped' && i.status !== 'done').length;
  const items = withPath.map((i) => ({
    name: i.name,
    path: i.path,
    copies: i.copies,
    note: i.note,
    done: i.done,
    status: i.status,
    fp: prints.get(i.path) ?? null,
  }));
  const current = q.currentId === null ? -1 : withPath.findIndex((i) => i.id === q.currentId);
  writePref(QUEUE_KEY, JSON.stringify({ v: 2, run: q.run, current: current >= 0 ? current : null, dropped, items }));
}

const clampInt = (n: unknown, lo: number, hi: number, fallback: number): number => (typeof n === 'number' && Number.isFinite(n) ? Math.min(hi, Math.max(lo, Math.round(n))) : fallback);

function parseItem(r: unknown, withProgress: boolean): SavedItem | null {
  const o = r && typeof r === 'object' ? (r as Record<string, unknown>) : null;
  if (!o || typeof o.path !== 'string' || !o.path) return null;
  const path = o.path.slice(0, 1000);
  const copies = clampInt(o.copies, 1, MAX_COPIES, 1);
  const status = withProgress && STATUSES.includes(o.status as QueueItemStatus) ? (o.status as QueueItemStatus) : 'pending';
  return {
    path,
    name: typeof o.name === 'string' && o.name ? o.name.slice(0, 200) : (path.split(/[\\/]/).pop() ?? path),
    copies,
    note: typeof o.note === 'string' ? o.note.slice(0, 200) : '',
    done: withProgress ? clampInt(o.done, 0, copies, 0) : 0,
    status,
    fp: withProgress && typeof o.fp === 'string' && o.fp.length <= 64 ? o.fp : null,
  };
}

/** Lo recordado (lo dañado se descarta); `null` si no hay nada. Entiende también el formato viejo (solo la lista). */
export function loadQueue(): SavedQueue | null {
  let raw: unknown;
  try {
    raw = JSON.parse(readPref(QUEUE_KEY) ?? 'null');
  } catch {
    return null;
  }
  if (Array.isArray(raw)) {
    // Versión 1: solo la definición, sin avance ni los saltados.
    const items = raw.slice(0, MAX_ITEMS).map((r) => parseItem(r, false)).filter((i): i is SavedItem => i !== null);
    return items.length > 0 ? { items, run: 'idle', current: null, dropped: 0 } : null;
  }
  if (!raw || typeof raw !== 'object') return null;
  const o = raw as Record<string, unknown>;
  if (o.v !== 2 || !Array.isArray(o.items)) return null;
  const items = o.items.slice(0, MAX_ITEMS).map((r) => parseItem(r, true)).filter((i): i is SavedItem => i !== null);
  if (items.length === 0) return null;
  const current = typeof o.current === 'number' && Number.isInteger(o.current) && o.current >= 0 && o.current < items.length ? o.current : null;
  return {
    items,
    run: RUNS.includes(o.run as QueueRun) ? (o.run as QueueRun) : 'idle',
    current,
    dropped: clampInt(o.dropped, 0, MAX_ITEMS, 0),
  };
}

/**
 * ¿Quedó una cola a medias? Sí si ya se hizo al menos una copia o había un trabajo en la máquina al cerrar, y
 * todavía queda algo por hacer. Una cola que solo estaba definida (o recién empezada, sin copias) se restaura como
 * siempre: detenida y sin copias hechas.
 */
export function isResumable(s: SavedQueue): boolean {
  const left = s.items.some((i) => (i.status === 'pending' || i.status === 'failed') && i.done < i.copies);
  const progress = s.items.some((i) => i.done > 0) || s.run === 'running';
  return left && progress;
}

/** Trabajo en la máquina al cerrar: su copia en curso NO cuenta como hecha. */
export const wasRunning = (s: SavedQueue): boolean => s.run === 'running';

/**
 * Los elementos recordados. `keepProgress` conserva copias hechas y saltados (retomar); sin él vuelven en limpio,
 * como la definición de siempre (sin copias hechas ni saltados). Un fallido vuelve a pendiente: retomar es
 * intentarlo de nuevo.
 */
export function restoreItems(s: SavedQueue, keepProgress: boolean): QueueItem[] {
  return s.items
    .filter((i) => keepProgress || i.status !== 'skipped')
    .map((i) =>
      makeItem({
        source: 'file',
        path: i.path,
        name: i.name,
        copies: i.copies,
        note: i.note,
        ...(keepProgress ? { done: i.done, status: i.status === 'failed' ? 'pending' : i.status === 'done' && i.done < i.copies ? 'pending' : i.status } : {}),
      }),
    );
}

/** Id (ya restaurado) del trabajo en que iba la cola, para `resumedQueue`. */
export function currentIdOf(s: SavedQueue, items: readonly QueueItem[]): string | null {
  if (s.current === null) return null;
  const saved = s.items[s.current];
  return saved ? (items.find((i) => i.path === saved.path)?.id ?? null) : null;
}
