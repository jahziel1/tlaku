import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RemoteError, type LinkState } from '@/api/remote';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document } from '@/api/types';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { TabletSync, useTabletSync, type RemoteDocument } from './sync';

const s = () => useStore.getState();
const view = () => useTabletSync.getState();

/** El documento que la computadora manda a la tablet (sin rutas). */
const deskDoc = (n = 2): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, n), layers: sampleLayers() });

/** Transporte falso: contesta con lo que la prueba diga y deja ver cada petición. */
class FakeTransport {
  requests: { cmd: string; args: Record<string, unknown> }[] = [];
  connects = 0;
  remote: RemoteDocument = { tab_id: 't1', name: 'plano.tlaku', revision: 7, document: deskDoc(), device: { id: 'laser', name: 'Mi láser', bed: [300, 200], origin: 'bottom_left' } };
  /** Respuesta de `apply_document`: por omisión, sube la revisión. */
  apply: (args: Record<string, unknown>) => Promise<unknown> | unknown = () => ({ revision: ++this.remote.revision });
  offline = false;
  private stateListeners = new Set<(s: LinkState) => void>();
  private eventListeners = new Set<(e: string, m: Record<string, unknown>) => void>();

  request = <T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
    this.requests.push({ cmd, args });
    if (this.offline) return Promise.reject(new RemoteError('closed', 'sin conexión'));
    if (cmd === 'get_document') return Promise.resolve(structuredClone(this.remote) as T);
    if (cmd === 'apply_document') return Promise.resolve(this.apply(args) as T);
    return Promise.reject(new RemoteError('forbidden', cmd));
  };
  connect = () => {
    this.connects++;
    return Promise.resolve({ protocol: 1, app_version: '0', session: 'x' });
  };
  onState = (l: (s: LinkState) => void) => {
    this.stateListeners.add(l);
    return () => this.stateListeners.delete(l);
  };
  onServerEvent = (l: (e: string, m: Record<string, unknown>) => void) => {
    this.eventListeners.add(l);
    return () => this.eventListeners.delete(l);
  };
  emit(ev: string, msg: Record<string, unknown>) {
    for (const l of this.eventListeners) l(ev, msg);
  }
  link(state: LinkState) {
    for (const l of this.stateListeners) l(state);
  }
  applies = () => this.requests.filter((r) => r.cmd === 'apply_document');
  gets = () => this.requests.filter((r) => r.cmd === 'get_document');
}

const HELLO: LinkState = { kind: 'open', hello: { protocol: 1, app_version: '0', session: 'x' } };
const LOST: LinkState = { kind: 'closed', reason: 'lost' };

let tr: FakeTransport;
let pointers: EventTarget;
let sync: TabletSync;

const flushPromises = async () => {
  for (let i = 0; i < 8; i++) await Promise.resolve();
};
/** Deja pasar la espera de calma y las promesas que cuelgan de ella. */
async function settle(ms = 300) {
  await vi.advanceTimersByTimeAsync(ms);
  await flushPromises();
}
const edit = (key?: string) => s().moveObjects([s().doc.objects[0]!.id], 5, 0, key);
const press = () => pointers.dispatchEvent(Object.assign(new Event('pointerdown'), { pointerId: 1 }));
const release = () => pointers.dispatchEvent(Object.assign(new Event('pointerup'), { pointerId: 1 }));

async function started(): Promise<void> {
  sync.start();
  await flushPromises();
}

beforeEach(() => {
  vi.useFakeTimers();
  setLanguage('es');
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(emptyDocument(), null);
  useStore.setState({ notices: [] });
  tr = new FakeTransport();
  pointers = new EventTarget();
  sync = new TabletSync({ transport: tr, pointers: pointers as unknown as Window, quietMs: 100, backoffMs: [1000, 2000], maxAttempts: 3 });
});

afterEach(() => {
  sync.stop();
  vi.useRealTimers();
});

describe('cargar', () => {
  it('pide el documento de la pestaña activa, lo pone en el store y dibuja la cama de la máquina', async () => {
    await started();
    expect(tr.requests).toEqual([{ cmd: 'get_document', args: {} }]);
    expect(s().doc.objects).toHaveLength(2);
    expect(s().revision).toBeGreaterThan(0);
    expect(view()).toMatchObject({ status: 'ready', name: 'plano.tlaku', tabId: 't1', revision: 7, unsent: false });
    expect(s().devices).toHaveLength(1);
    expect(s().devices[0]).toMatchObject({ id: 'laser', name: 'Mi láser', bed: [300, 200] });
    expect(s().activeDeviceId).toBe('laser');
    // Cargar no es editar: nada se manda de vuelta.
    await settle();
    expect(tr.applies()).toEqual([]);
  });

  it('un fallo al cargar se muestra', async () => {
    tr.request = () => Promise.reject(new RemoteError('not_found', 'No hay pestañas'));
    await started();
    expect(view()).toMatchObject({ status: 'error', error: 'No hay pestañas' });
  });
});

describe('enviar al terminar el gesto', () => {
  it('manda el documento con la revisión base y una etiqueta del historial, una sola vez por ráfaga', async () => {
    await started();
    edit('a');
    edit('a');
    edit('a');
    expect(view().unsent).toBe(true);
    expect(tr.applies()).toEqual([]);
    await settle();
    expect(tr.applies()).toHaveLength(1);
    const [req] = tr.applies();
    expect(req!.args).toMatchObject({ tab_id: 't1', base_revision: 7, label: 'Mover' });
    expect(req!.args.document).toBe(s().doc);
    expect(view()).toMatchObject({ status: 'ready', unsent: false, revision: 8 });
  });

  it('no manda nada mientras el lápiz sigue apoyado; al soltarlo, un solo envío', async () => {
    await started();
    press();
    edit('arrastre');
    await settle(500);
    edit('arrastre');
    await settle(500);
    expect(tr.applies()).toEqual([]);
    release();
    await settle();
    expect(tr.applies()).toHaveLength(1);
    expect(view().unsent).toBe(false);
  });

  it('un solo envío en vuelo: lo que cambia mientras tanto sale en el siguiente, con la revisión nueva', async () => {
    await started();
    let finish!: (v: unknown) => void;
    tr.apply = () => new Promise((r) => (finish = r));
    edit('a');
    await settle();
    expect(tr.applies()).toHaveLength(1);
    expect(view().status).toBe('saving');
    edit('b');
    await settle();
    expect(tr.applies()).toHaveLength(1); // todavía espera la respuesta del primero
    tr.apply = () => ({ revision: 20 });
    finish({ revision: 8 });
    await flushPromises();
    expect(tr.applies()).toHaveLength(2);
    expect(tr.applies()[1]!.args.base_revision).toBe(8);
    expect(view()).toMatchObject({ status: 'ready', unsent: false, revision: 20 });
  });

  it('deshacer también se envía, con su propia etiqueta', async () => {
    await started();
    edit();
    await settle();
    s().undo();
    await settle();
    expect(tr.applies()).toHaveLength(2);
    expect(tr.applies()[1]!.args.label).toBe('deshacer');
  });

  it('dejar de escuchar corta los envíos', async () => {
    await started();
    sync.stop();
    edit();
    await settle();
    expect(tr.applies()).toEqual([]);
  });
});

describe('cuando la computadora cambió', () => {
  it('un conflicto recarga el documento y avisa que el último cambio no se envió', async () => {
    await started();
    tr.remote = { ...tr.remote, revision: 9, document: deskDoc(3) };
    tr.apply = () => Promise.reject(new RemoteError('conflict', 'x', undefined, { current_revision: 9 }));
    edit();
    await settle();
    expect(tr.applies()).toHaveLength(1);
    expect(tr.gets()).toHaveLength(2);
    expect(s().doc.objects).toHaveLength(3);
    expect(view()).toMatchObject({ status: 'ready', unsent: false, revision: 9 });
    expect(s().notices.some((n) => n.level === 'warning' && n.text.includes('La computadora cambió el diseño'))).toBe(true);
    // Y no reintenta solo en bucle.
    await settle(2000);
    expect(tr.applies()).toHaveLength(1);
  });

  it('un trabajo en curso en esa pestaña recarga y avisa', async () => {
    await started();
    tr.apply = () => Promise.reject(new RemoteError('job_running', 'x'));
    edit();
    await settle();
    expect(tr.gets()).toHaveLength(2);
    expect(s().notices.some((n) => n.text.includes('trabajo en curso'))).toBe(true);
  });

  it('un documento que la computadora no aceptó se avisa y se recarga', async () => {
    await started();
    tr.apply = () => Promise.reject(new RemoteError('invalid', 'The tablet cannot add images'));
    edit();
    await settle();
    expect(s().notices.some((n) => n.level === 'error' && n.text.includes('cannot add images'))).toBe(true);
    expect(tr.gets()).toHaveLength(2);
  });

  it('el aviso `document` con revisión nueva recarga el documento', async () => {
    await started();
    tr.remote = { ...tr.remote, revision: 12, document: deskDoc(3) };
    tr.emit('document', { tab_id: 't1', revision: 12 });
    await flushPromises();
    expect(s().doc.objects).toHaveLength(3);
    expect(view().revision).toBe(12);
    expect(s().notices.some((n) => n.level === 'info' && n.text.includes('se actualizó'))).toBe(true);
  });

  it('con cambios sin enviar, recargar los pierde y lo dice', async () => {
    await started();
    edit();
    expect(view().unsent).toBe(true);
    tr.remote = { ...tr.remote, revision: 12, document: deskDoc(3) };
    tr.emit('document', { tab_id: 't1', revision: 12 });
    await settle();
    expect(s().notices.some((n) => n.level === 'warning' && n.text.includes('se perdió'))).toBe(true);
    expect(tr.applies()).toEqual([]); // el envío pendiente se canceló
    expect(view().unsent).toBe(false);
  });

  it('ignora avisos de otra pestaña, de una revisión que ya conoce o mal formados', async () => {
    await started();
    tr.emit('document', { tab_id: 't9', revision: 99 });
    tr.emit('document', { tab_id: 't1', revision: 7 });
    tr.emit('document', { tab_id: 't1', revision: 3 });
    tr.emit('document', { tab_id: 't1', revision: 'x' });
    tr.emit('otra-cosa', { tab_id: 't1', revision: 99 });
    await flushPromises();
    expect(tr.gets()).toHaveLength(1);
  });

  it('un aviso que llega con un envío en vuelo espera a que termine, y entonces recarga', async () => {
    await started();
    let finish!: (v: unknown) => void;
    tr.apply = () => new Promise((r) => (finish = r));
    edit();
    await settle();
    tr.remote = { ...tr.remote, revision: 15, document: deskDoc(3) };
    tr.emit('document', { tab_id: 't1', revision: 15 });
    await flushPromises();
    expect(tr.gets()).toHaveLength(1);
    finish({ revision: 8 });
    await flushPromises();
    expect(tr.gets()).toHaveLength(2);
    expect(view().revision).toBe(15);
  });
});

describe('sin conexión', () => {
  it('el editor sigue y lo pendiente se manda al volver, si la computadora no cambió', async () => {
    await started();
    tr.offline = true;
    edit();
    await settle();
    expect(view()).toMatchObject({ status: 'offline', unsent: true });
    tr.link(LOST);
    expect(view().status).toBe('offline');
    // Reintenta con espera creciente (la última se repite).
    await settle(1000);
    expect(tr.connects).toBe(1);
    tr.link(LOST);
    await settle(1000);
    expect(tr.connects).toBe(1);
    await settle(1000);
    expect(tr.connects).toBe(2);
    // Vuelve la red: pide el documento (el servidor no recuerda la pestaña) y manda lo pendiente.
    tr.offline = false;
    tr.link(HELLO);
    await settle();
    expect(tr.gets().length).toBeGreaterThanOrEqual(2);
    expect(tr.applies().at(-1)!.args).toMatchObject({ base_revision: 7 });
    expect(view()).toMatchObject({ status: 'ready', unsent: false, revision: 8 });
    expect(s().notices).toEqual([]);
  });

  it('si la computadora cambió mientras tanto, recarga y avisa que lo pendiente se perdió', async () => {
    await started();
    tr.offline = true;
    edit();
    await settle();
    tr.link(LOST);
    tr.offline = false;
    tr.remote = { ...tr.remote, revision: 20, document: deskDoc(3) };
    tr.link(HELLO);
    await settle();
    expect(s().doc.objects).toHaveLength(3);
    expect(view()).toMatchObject({ status: 'ready', unsent: false, revision: 20 });
    expect(s().notices.some((n) => n.level === 'warning' && n.text.includes('se perdió'))).toBe(true);
    expect(tr.applies().filter((a) => a.args.base_revision === 7)).toHaveLength(1); // solo el intento sin red
  });

  it('sin cambios de ninguno de los dos lados, reconectar no avisa nada', async () => {
    await started();
    tr.link(LOST);
    tr.link(HELLO);
    await settle();
    expect(view().status).toBe('ready');
    expect(s().notices).toEqual([]);
  });

  it('tras varios reintentos fallidos se rinde y deja reintentar a mano', async () => {
    await started();
    tr.link(LOST);
    for (let i = 0; i < 3; i++) {
      await settle(2500);
      tr.link(LOST);
    }
    expect(tr.connects).toBe(3);
    expect(view().gaveUp).toBe(true);
    sync.retry();
    expect(tr.connects).toBe(4);
    expect(view().gaveUp).toBe(false);
  });

  it('el servidor que perdió la pestaña cargada (conexión nueva) se resuelve pidiéndola otra vez', async () => {
    await started();
    let first = true;
    tr.apply = () => {
      if (first) {
        first = false;
        return Promise.reject(new RemoteError('bad_request', 'Load the document first'));
      }
      return { revision: ++tr.remote.revision };
    };
    edit();
    await settle();
    expect(tr.gets()).toHaveLength(2);
    expect(tr.applies()).toHaveLength(2);
    expect(view()).toMatchObject({ status: 'ready', unsent: false });
  });

  it('una pestaña que se cerró en la computadora se dice', async () => {
    await started();
    tr.apply = () => Promise.reject(new RemoteError('not_found', 'x'));
    edit();
    await settle();
    expect(view()).toMatchObject({ status: 'error' });
    expect(view().error).toContain('pestaña se cerró');
  });
});
