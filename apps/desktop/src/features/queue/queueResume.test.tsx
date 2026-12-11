// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getApi, setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { sampleDocument } from '@/api/mock/sample';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount, press } from '@/test/dom';
import { resolveResume, startQueuePersistence } from './queue';
import { makeItem, resumedQueue, EMPTY_QUEUE, type QueueItem, type QueueState } from './queueModel';
import { isResumable, loadQueue, restoreItems, saveQueue, type SavedQueue } from './queuePersist';
import { QueueResumeDialog } from './QueueResumeDialog';
import { checkFiles, describeOffer, fingerprint, queuePrints } from './queueResume';
import { resetQueue, useQueue } from './queueStore';

const memory = new Map<string, string>();
const KEY = 'tlaku.queue';
const q = () => useQueue.getState().q;

/** Una cola de tres archivos con avance: `uno` hecho, `dos` (3 copias) con 1 hecha, `tres` sin empezar. */
function midQueue(over: Partial<QueueState> = {}, tweak: (items: QueueItem[]) => QueueItem[] = (i) => i): QueueState {
  const items = tweak([
    makeItem({ id: 'a', source: 'file', path: '/p/uno.tlaku', name: 'uno.tlaku', copies: 1, done: 1, status: 'done' }),
    makeItem({ id: 'b', source: 'file', path: '/p/dos.tlaku', name: 'dos.tlaku', copies: 3, done: 1, note: 'MDF 3 mm' }),
    makeItem({ id: 'c', source: 'file', path: '/p/tres.tlaku', name: 'tres.tlaku', copies: 2 }),
  ]);
  return { ...EMPTY_QUEUE, items, run: 'awaiting', currentId: 'b', ...over };
}

const doc = sampleDocument();
/** El mismo documento con un cambio mínimo: su huella es otra. */
const edited = () => ({ ...sampleDocument(), device_id: 'otra-maquina' });

beforeEach(() => {
  memory.clear();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => memory.get(k) ?? null,
    setItem: (k: string, v: string) => void memory.set(k, v),
    removeItem: (k: string) => void memory.delete(k),
  });
  setLanguage('es');
  setApi(createMockApi({ latencyMs: 0, statusIntervalMs: 20 }));
  resetQueue();
  queuePrints.clear();
});

afterEach(async () => {
  await cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  resetQueue();
});

/** Hace que los archivos de `paths` se abran (con `doc`) y el resto no exista. */
function filesExist(paths: readonly string[], docs: Record<string, ReturnType<typeof sampleDocument>> = {}) {
  vi.spyOn(getApi(), 'loadProject').mockImplementation(async ({ path }) => {
    if (!paths.includes(path)) throw new Error('No existe');
    return docs[path] ?? doc;
  });
}

describe('lo que se recuerda de la cola', () => {
  it('guarda el avance: copias hechas, estados, el trabajo en que iba y la huella de cada archivo', () => {
    saveQueue(midQueue(), new Map([['/p/dos.tlaku', 'abc']]));
    const saved = loadQueue()!;
    expect(saved.items.map((i) => [i.path, i.done, i.status, i.fp])).toEqual([
      ['/p/uno.tlaku', 1, 'done', null],
      ['/p/dos.tlaku', 1, 'pending', 'abc'],
      ['/p/tres.tlaku', 0, 'pending', null],
    ]);
    expect(saved.run).toBe('awaiting');
    expect(saved.current).toBe(1);
    expect(isResumable(saved)).toBe(true);
  });

  it('una cola solo definida, recién empezada o ya terminada NO es «a medias»', () => {
    const defined = midQueue({ run: 'idle', currentId: null }, (items) => items.map((i) => ({ ...i, done: 0, status: 'pending' as const })));
    saveQueue(defined);
    expect(isResumable(loadQueue()!)).toBe(false);
    // Empezó (esperando el primer paso) pero no hay ninguna copia hecha.
    saveQueue({ ...defined, run: 'awaiting', currentId: 'a' });
    expect(isResumable(loadQueue()!)).toBe(false);
    // Todo hecho.
    saveQueue(midQueue({ run: 'done', currentId: null }, (items) => items.map((i) => ({ ...i, done: i.copies, status: 'done' as const }))));
    expect(isResumable(loadQueue()!)).toBe(false);
  });

  it('con un trabajo en la máquina al cerrar sí es «a medias», aunque no hubiera copias hechas', () => {
    const first = midQueue({ run: 'running', currentId: 'a' }, (items) => items.map((i) => ({ ...i, done: 0, status: 'pending' as const })));
    saveQueue(first);
    expect(isResumable(loadQueue()!)).toBe(true);
  });

  it('el estado «running» nunca se restaura: la copia en curso al cerrar no cuenta como hecha', () => {
    saveQueue(midQueue({ run: 'running' }));
    const saved = loadQueue()!;
    const items = restoreItems(saved, true);
    expect(items.find((i) => i.path === '/p/dos.tlaku')!.done).toBe(1);
    const state = resumedQueue(items, items[1]!.id);
    expect(state.run).toBe('paused');
    expect(state.currentId).toBe(items[1]!.id);
  });

  it('los fallidos vuelven a pendientes y los trabajos sin archivo se cuentan aparte', () => {
    const state = midQueue({}, (items) => [
      { ...items[0]!, status: 'failed', done: 0 },
      items[1]!,
      makeItem({ source: 'tab', tabId: 't1', name: 'sin guardar', copies: 2 }),
      makeItem({ source: 'tab', tabId: 't2', name: 'saltada', copies: 2, status: 'skipped' }),
    ]);
    saveQueue(state);
    const saved = loadQueue()!;
    expect(saved.dropped).toBe(1);
    expect(saved.items).toHaveLength(2);
    expect(restoreItems(saved, true)[0]!.status).toBe('pending');
  });

  it('el formato viejo (solo la lista) se entiende y no es «a medias»', () => {
    memory.set(KEY, JSON.stringify([{ name: 'x', path: '/p/x.tlaku', copies: 2, note: 'n' }, { nada: 1 }]));
    const saved = loadQueue()!;
    expect(saved.items).toHaveLength(1);
    expect(saved).toMatchObject({ run: 'idle', current: null, dropped: 0 });
    expect(isResumable(saved)).toBe(false);
  });

  it('lo dañado se descarta sin romper nada', () => {
    memory.set(KEY, '{no es json');
    expect(loadQueue()).toBeNull();
    memory.set(KEY, JSON.stringify({ v: 2, run: 'raro', current: 99, items: [{ path: '/p/a.tlaku', copies: 500, done: -3, status: 'x', fp: 7 }] }));
    const saved = loadQueue()!;
    expect(saved).toMatchObject({ run: 'idle', current: null });
    expect(saved.items[0]).toMatchObject({ copies: 99, done: 0, status: 'pending', fp: null });
  });
});

describe('revisar los archivos', () => {
  it('distingue el que sigue igual, el que cambió y el que ya no existe', async () => {
    const saved: SavedQueue = { items: [], run: 'awaiting', current: 1, dropped: 0 };
    saveQueue(midQueue(), new Map([
      ['/p/uno.tlaku', fingerprint(doc)],
      ['/p/dos.tlaku', fingerprint(doc)],
      ['/p/tres.tlaku', fingerprint(doc)],
    ]));
    Object.assign(saved, loadQueue()!);
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku'], { '/p/dos.tlaku': edited() });
    const { checks, prints } = await checkFiles(saved);
    expect(checks.map((c) => [c.name, c.state])).toEqual([['uno.tlaku', 'ok'], ['dos.tlaku', 'changed'], ['tres.tlaku', 'missing']]);
    expect([...prints.keys()]).toEqual(['/p/uno.tlaku', '/p/dos.tlaku']);
  });

  it('sin huella recordada no se afirma que cambió', async () => {
    saveQueue(midQueue());
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const { checks } = await checkFiles(loadQueue()!);
    expect(checks.every((c) => c.state === 'ok')).toBe(true);
  });

  it('la huella cambia con el contenido y no con el orden de los accesos', () => {
    expect(fingerprint(doc)).toBe(fingerprint(sampleDocument()));
    expect(fingerprint(doc)).not.toBe(fingerprint(edited()));
    expect(fingerprint(doc)).toMatch(/^[0-9a-f]{16}$/);
  });
});

/** Arranca la persistencia con una cola guardada y espera a que aparezca la oferta. */
async function bootWithSaved(state: QueueState, prints: Record<string, string> = {}) {
  saveQueue(state, new Map(Object.entries(prints)));
  const stop = startQueuePersistence();
  await vi.waitFor(() => expect(useQueue.getState().offer).not.toBeNull());
  return stop;
}

describe('al abrir la app con una cola a medias', () => {
  it('NO la restaura sola: deja una oferta y la cola sigue vacía', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    expect(q().items).toHaveLength(0);
    expect(q().run).toBe('idle');
    const d = describeOffer(useQueue.getState().offer!);
    expect([d.done, d.total, d.next?.name, d.nextCopy]).toEqual([2, 6, 'dos.tlaku', 2]);
    stop();
  });

  it('mientras la oferta espera, lo guardado no se pisa', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    const raw = memory.get(KEY);
    act(() => useQueue.getState().update((s) => s)); // un cambio de estado cualquiera
    expect(memory.get(KEY)).toBe(raw);
    stop();
  });

  it('una cola solo definida vuelve como siempre, sin oferta', async () => {
    saveQueue(midQueue({ run: 'idle', currentId: null }, (items) => items.map((i) => ({ ...i, done: 0, status: 'pending' as const }))));
    const stop = startQueuePersistence();
    expect(useQueue.getState().offer).toBeNull();
    expect(q().items.map((i) => [i.path, i.done])).toEqual([['/p/uno.tlaku', 0], ['/p/dos.tlaku', 0], ['/p/tres.tlaku', 0]]);
    expect(q().run).toBe('idle');
    stop();
  });

  it('Retomar: vuelve en el paso donde iba, con su avance, esperando confirmación y SIN enviar nada', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const startJob = vi.spyOn(getApi(), 'startJob');
    const stop = await bootWithSaved(midQueue());
    act(() => resolveResume('resume'));
    expect(useQueue.getState().offer).toBeNull();
    expect(q().run).toBe('awaiting');
    expect(q().items.find((i) => i.id === q().currentId)).toMatchObject({ name: 'dos.tlaku', done: 1, copies: 3, note: 'MDF 3 mm' });
    expect(useQueue.getState().stepOpen).toBe(true); // el paso de confirmación, no el inicio
    expect(startJob).not.toHaveBeenCalled();
    expect(useStore.getState().dialog?.kind).not.toBe('start');
    stop();
  });

  it('Retomar salta los archivos que ya no existen y avisa los que cambiaron', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku'], { '/p/dos.tlaku': edited() });
    const stop = await bootWithSaved(midQueue(), { '/p/uno.tlaku': fingerprint(doc), '/p/dos.tlaku': fingerprint(doc), '/p/tres.tlaku': fingerprint(doc) });
    const d = describeOffer(useQueue.getState().offer!);
    expect(d.missing.map((c) => c.name)).toEqual(['tres.tlaku']);
    expect(d.changed.map((c) => c.name)).toEqual(['dos.tlaku']);
    act(() => resolveResume('resume'));
    expect(q().items.find((i) => i.path === '/p/tres.tlaku')!.status).toBe('skipped');
    expect(q().items.find((i) => i.path === '/p/dos.tlaku')!.status).toBe('pending');
    expect(q().currentId).toBe(q().items.find((i) => i.path === '/p/dos.tlaku')!.id);
    stop();
  });

  it('si el trabajo en que iba ya no existe, sigue en el siguiente que sí', async () => {
    filesExist(['/p/uno.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    act(() => resolveResume('resume'));
    expect(q().items.find((i) => i.id === q().currentId)!.name).toBe('tres.tlaku');
    expect(q().run).toBe('awaiting');
    stop();
  });

  it('con un trabajo en la máquina al cerrar lo avisa y su copia se vuelve a pedir', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue({ run: 'running' }));
    expect(describeOffer(useQueue.getState().offer!).interrupted).toBe(true);
    act(() => resolveResume('resume'));
    const cur = q().items.find((i) => i.id === q().currentId)!;
    expect([cur.name, cur.done, cur.copies]).toEqual(['dos.tlaku', 1, 3]); // la copia 2 sigue por hacer
    expect(q().run).toBe('awaiting');
    stop();
  });

  it('Más tarde: la cola vuelve pausada con su avance y no abre ningún paso', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    act(() => resolveResume('later'));
    expect(q().run).toBe('paused');
    expect(useQueue.getState().stepOpen).toBe(false);
    expect(q().items.map((i) => i.done)).toEqual([1, 1, 0]);
    stop();
  });

  it('Empezar de nuevo: la lista en limpio, detenida y sin copias hechas', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    act(() => resolveResume('restart'));
    expect(q().run).toBe('idle');
    expect(q().items.every((i) => i.done === 0 && i.status === 'pending')).toBe(true);
    expect(useQueue.getState().stepOpen).toBe(false);
    stop();
  });

  it('Descartar: la cola queda vacía y no vuelve a ofrecerse', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    act(() => resolveResume('discard'));
    expect(q().items).toHaveLength(0);
    expect(loadQueue()).toBeNull();
    stop();
    resetQueue();
    const again = startQueuePersistence();
    await new Promise((r) => setTimeout(r, 30));
    expect(useQueue.getState().offer).toBeNull();
    again();
  });

  it('lo decidido se guarda: al volver a abrir, la cola retomada es la que se ve', async () => {
    filesExist(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku']);
    const stop = await bootWithSaved(midQueue());
    act(() => resolveResume('later'));
    stop();
    const saved = loadQueue()!;
    expect(saved.items.map((i) => i.done)).toEqual([1, 1, 0]);
    expect(saved.run).toBe('paused');
  });
});

describe('diálogo «Quedó una cola a medias»', () => {
  const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')!;
  const button = (text: string) => [...dialog().querySelectorAll('button')].find((b) => b.textContent === text)!;

  async function open(missing: string[] = [], changed = false) {
    const exist = ['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.tlaku'].filter((p) => !missing.includes(p));
    filesExist(exist, changed ? { '/p/dos.tlaku': edited() } : {});
    const fps = { '/p/uno.tlaku': fingerprint(doc), '/p/dos.tlaku': fingerprint(doc), '/p/tres.tlaku': fingerprint(doc) };
    const stop = await bootWithSaved(midQueue({ run: 'running' }), fps);
    await mount(<QueueResumeDialog />);
    return stop;
  }

  it('sin oferta no pinta nada', async () => {
    await mount(<QueueResumeDialog />);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('dice dónde iba, que había un trabajo en la máquina y que retomar no envía nada', async () => {
    const stop = await open();
    expect(dialog().textContent).toContain('Quedó una cola a medias');
    expect(dialog().textContent).toContain('Llevabas 2 de 6 trabajos');
    expect(dialog().textContent).toContain('«dos.tlaku» (copia 2 de 3)');
    expect(dialog().querySelector('[data-testid="queue-resume-interrupted"]')).not.toBeNull();
    expect(dialog().textContent).toContain('Retomar no envía nada');
    stop();
  });

  it('avisa los archivos que faltan y los que cambiaron', async () => {
    const stop = await open(['/p/tres.tlaku'], true);
    expect(dialog().querySelector('[data-testid="queue-resume-missing"]')!.textContent).toContain('«tres.tlaku»');
    expect(dialog().querySelector('[data-testid="queue-resume-changed"]')!.textContent).toContain('«dos.tlaku»');
    stop();
  });

  it('«Retomar donde iba» deja la cola esperando confirmación y cierra la oferta', async () => {
    const stop = await open();
    await click(button('Retomar donde iba'));
    expect(q().run).toBe('awaiting');
    expect(useQueue.getState().stepOpen).toBe(true);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    stop();
  });

  it('Esc equivale a «Más tarde»: no se pierde el avance', async () => {
    const stop = await open();
    await press('Escape');
    expect(q().run).toBe('paused');
    expect(q().items.map((i) => i.done)).toEqual([1, 1, 0]);
    stop();
  });

  it('los otros botones funcionan', async () => {
    let stop = await open();
    await click(button('Empezar de nuevo'));
    expect(q().items.every((i) => i.done === 0)).toBe(true);
    stop();
    await cleanup();
    resetQueue();
    stop = await open();
    await click(button('Descartar la cola'));
    expect(q().items).toHaveLength(0);
    stop();
  });

  it('en inglés los textos cambian', async () => {
    setLanguage('en');
    const stop = await open(['/p/tres.tlaku']);
    expect(dialog().textContent).toContain('A queue was left half done');
    expect(button('Resume where it left off')).toBeTruthy();
    expect(dialog().textContent).toContain('will be skipped');
    stop();
  });

  it('pasa la auditoría de accesibilidad (axe)', async () => {
    const stop = await open(['/p/tres.tlaku'], true);
    const res = await audit(dialog());
    expect(res.violations, describeViolations(res).join('\n')).toEqual([]);
    stop();
  });
});
