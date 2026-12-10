import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '@/i18n';
import { COMMAND_NAMES } from './api';
import { resolveApiKind } from './index';
import {
  createRemoteApi,
  isRemoteCommand,
  pairWithCode,
  readPairCode,
  REMOTE_COMMANDS,
  RemoteError,
  RemoteTransport,
  socketUrl,
  type SocketLike,
} from './remote';

/** WebSocket falso: guarda lo enviado y deja a la prueba hablar como el servidor. */
class FakeSocket implements SocketLike {
  sent: { id: number; cmd: string; args?: unknown }[] = [];
  /** Lo que la tablet dijo sin ser una petición (su saludo con el idioma). */
  greetings: { event: string; lang?: string }[] = [];
  closed = false;
  onopen: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: ((ev: { code?: number }) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  send(data: string): void {
    const msg = JSON.parse(data) as { id: number; cmd: string; event?: string; lang?: string };
    if (msg.event) this.greetings.push(msg as { event: string; lang?: string });
    else this.sent.push(msg);
  }
  close(): void {
    this.closed = true;
  }
  /** El servidor manda un mensaje. */
  say(msg: object): void {
    this.onmessage?.({ data: JSON.stringify(msg) });
  }
  /** El servidor cierra el canal. */
  drop(code = 1006): void {
    this.onclose?.({ code });
  }
}

const HELLO = { event: 'hello', protocol: 1, app_version: '0.1.4', session: 'ab12cd34' };

function setup(timeoutMs?: number) {
  const sockets: FakeSocket[] = [];
  const transport = new RemoteTransport({
    open: () => {
      const s = new FakeSocket();
      sockets.push(s);
      return s;
    },
    requestTimeoutMs: timeoutMs,
  });
  return { transport, sockets, last: () => sockets[sockets.length - 1]! };
}

async function opened(timeoutMs?: number) {
  const h = setup(timeoutMs);
  const p = h.transport.connect();
  h.last().say(HELLO);
  await p;
  return h;
}

beforeEach(() => setLanguage('es'));
afterEach(() => vi.useRealTimers());

describe('lista blanca del cliente', () => {
  it('coincide con ALLOWED de design_remote/dispatch.rs', () => {
    const src = readFileSync(join(__dirname, '../../src-tauri/src/design_remote/dispatch.rs'), 'utf8');
    const block = /pub const ALLOWED: &\[&str\] = &\[([\s\S]*?)\];/.exec(src);
    expect(block, 'no se encontró ALLOWED en dispatch.rs').not.toBeNull();
    const rust = [...block![1]!.matchAll(/"([a-z_]+)"/g)].map((m) => m[1]!);
    expect([...REMOTE_COMMANDS].sort()).toEqual(rust.sort());
  });

  it('todo comando permitido existe en la capa api/', () => {
    const names = new Set<string>(Object.values(COMMAND_NAMES));
    for (const cmd of REMOTE_COMMANDS) expect(names.has(cmd), cmd).toBe(true);
  });

  it('no incluye nada de máquina, archivos, preferencias ni servidores', () => {
    const forbidden = /machine|job|jog|connect|port|save|load|import|export|read_|write|pref|autosave|backup|version|remote|update|automation|camera|ruida|galvo|lhy|file|path|locale|window|template|material|device/;
    for (const cmd of REMOTE_COMMANDS) expect(cmd, cmd).not.toMatch(forbidden);
    for (const cmd of ['connect', 'start_job', 'jog', 'save_project', 'load_preferences', 'design_remote_configure', 'trace_image']) {
      expect(isRemoteCommand(cmd), cmd).toBe(false);
    }
  });
});

describe('createRemoteApi', () => {
  it('tiene los mismos métodos que la API de Tauri (más `on`)', () => {
    const api = createRemoteApi({ request: vi.fn() }) as unknown as Record<string, unknown>;
    expect(Object.keys(api).filter((k) => k !== 'on').sort()).toEqual(Object.keys(COMMAND_NAMES).sort());
    expect(typeof api.on).toBe('function');
  });

  it('manda los comandos permitidos con sus argumentos', async () => {
    const request = vi.fn().mockResolvedValue([{ id: 'box' }]);
    const api = createRemoteApi({ request });
    await expect(api.listGenerators()).resolves.toEqual([{ id: 'box' }]);
    expect(request).toHaveBeenCalledWith('list_generators', undefined);
    await api.generatePart({ generator: 'box', params: { w: 1 } } as never);
    expect(request).toHaveBeenLastCalledWith('generate_part', { generator: 'box', params: { w: 1 } });
  });

  it('rechaza al instante todo lo demás, sin tocar la red', async () => {
    const request = vi.fn();
    const api = createRemoteApi({ request }) as unknown as Record<string, (a?: object) => Promise<unknown>>;
    let rejected = 0;
    for (const [method, cmd] of Object.entries(COMMAND_NAMES)) {
      if (isRemoteCommand(cmd)) continue;
      const err = await api[method]!({ path: '/etc/passwd' }).then(
        () => null,
        (e: unknown) => e,
      );
      expect(err, method).toBeInstanceOf(RemoteError);
      expect((err as RemoteError).code, method).toBe('not_available');
      expect((err as RemoteError).message, method).toContain(cmd);
      rejected += 1;
    }
    expect(request).not.toHaveBeenCalled();
    expect(rejected).toBe(Object.keys(COMMAND_NAMES).length - REMOTE_COMMANDS.length);
    expect(rejected).toBeGreaterThan(150);
  });

  it('los mensajes de error salen en el idioma activo', async () => {
    setLanguage('en');
    const api = createRemoteApi({ request: vi.fn() });
    await expect(api.connect({} as never)).rejects.toThrow(/not available from the tablet/);
  });

  it('on no entrega eventos pero devuelve cómo cancelar', async () => {
    const off = await createRemoteApi({ request: vi.fn() }).on('machine://status' as never, () => undefined);
    expect(off()).toBeUndefined();
  });
});

describe('RemoteTransport', () => {
  it('conecta al recibir hello y pide comandos con id', async () => {
    const { transport, last } = await opened();
    expect(transport.state).toMatchObject({ kind: 'open', hello: { app_version: '0.1.4', session: 'ab12cd34' } });
    const p = transport.request('list_generators');
    expect(last().sent).toEqual([{ id: 1, cmd: 'list_generators' }]);
    last().say({ id: 1, ok: true, result: [1, 2] });
    await expect(p).resolves.toEqual([1, 2]);
    const q = transport.request('freehand_fit', { points: [] });
    expect(last().sent[1]).toEqual({ id: 2, cmd: 'freehand_fit', args: { points: [] } });
    last().say({ id: 2, ok: true, result: null });
    await expect(q).resolves.toBeNull();
  });

  it('atiende las respuestas en cualquier orden', async () => {
    const { transport, last } = await opened();
    const a = transport.request('geometry_op');
    const b = transport.request('shape_op');
    last().say({ id: 2, ok: true, result: 'b' });
    last().say({ id: 1, ok: true, result: 'a' });
    await expect(Promise.all([a, b])).resolves.toEqual(['a', 'b']);
  });

  it('un error del servidor llega con su código y su mensaje', async () => {
    const { transport, last } = await opened();
    const p = transport.request('connect', { port: 'x' });
    last().say({ id: 1, ok: false, error: { code: 'forbidden', message: 'El comando «connect» no está disponible.' } });
    const err = await p.catch((e: unknown) => e);
    expect(err).toBeInstanceOf(RemoteError);
    expect(err).toMatchObject({ code: 'forbidden', message: 'El comando «connect» no está disponible.' });
    // Un código desconocido se trata como fallo del comando.
    const q = transport.request('shape_op');
    last().say({ id: 2, ok: false, error: { code: 'rarisimo', message: 'x' } });
    await expect(q).rejects.toMatchObject({ code: 'failed' });
  });

  it('ignora mensajes que no entiende', async () => {
    const { transport, last } = await opened();
    const p = transport.request('list_fonts');
    last().onmessage?.({ data: 'esto no es json' });
    last().onmessage?.({ data: 42 });
    last().say({ event: 'algo-nuevo' });
    last().say({ id: 99, ok: true, result: 'de otro' });
    last().say({ id: 1, ok: true, result: 'ok' });
    await expect(p).resolves.toBe('ok');
  });

  it('sin conexión abierta, pedir falla con closed', async () => {
    const { transport } = setup();
    await expect(transport.request('list_fonts')).rejects.toMatchObject({ code: 'closed' });
  });

  it('un comando sin respuesta vence por tiempo', async () => {
    vi.useFakeTimers();
    const { transport } = await opened(5000);
    const p = transport.request('text_outline');
    const caught = p.catch((e: unknown) => e);
    await vi.advanceTimersByTimeAsync(5001);
    expect(await caught).toMatchObject({ code: 'timeout' });
  });

  it('si el canal se cae, lo pendiente falla y el estado lo dice', async () => {
    const { transport, last } = await opened();
    const states: string[] = [];
    transport.onState((s) => states.push(s.kind === 'closed' ? `closed:${s.reason}` : s.kind));
    const p = transport.request('review_design');
    last().drop();
    await expect(p).rejects.toMatchObject({ code: 'closed' });
    expect(transport.state).toMatchObject({ kind: 'closed', reason: 'lost' });
    expect(states).toEqual(['closed:lost']);
    await expect(transport.request('list_fonts')).rejects.toMatchObject({ code: 'closed' });
  });

  it('la computadora puede expulsar a la tablet', async () => {
    const { transport, last } = await opened();
    const p = transport.request('review_design');
    last().say({ event: 'closed', reason: 'revoked' });
    last().drop(1005);
    await expect(p).rejects.toMatchObject({ code: 'revoked' });
    expect(transport.state).toMatchObject({ kind: 'closed', reason: 'revoked' });
  });

  it('sin emparejar: connect rechaza con unauthorized', async () => {
    const { transport, last } = setup();
    const p = transport.connect();
    last().say({ event: 'unauthorized', message: 'No emparejada.' });
    last().drop(4401);
    await expect(p).rejects.toMatchObject({ code: 'unauthorized', message: 'No emparejada.' });
    expect(transport.state).toMatchObject({ kind: 'closed', reason: 'unauthorized' });
  });

  it('otra tablet edita: connect rechaza con busy y dice cuál', async () => {
    const { transport, last } = setup();
    const p = transport.connect();
    last().say({ event: 'busy', holder: 'iPad · Safari', message: 'Otra tablet está editando.' });
    last().drop(4409);
    const err = (await p.catch((e: unknown) => e)) as RemoteError;
    expect(err.code).toBe('busy');
    expect(err.holder).toBe('iPad · Safari');
    expect(transport.state).toMatchObject({ kind: 'closed', reason: 'busy', holder: 'iPad · Safari' });
  });

  it('sin red: connect rechaza con network', async () => {
    const { transport, last } = setup();
    const p = transport.connect();
    last().drop(1006);
    await expect(p).rejects.toMatchObject({ code: 'network' });
  });

  it('un protocolo desconocido no se acepta', async () => {
    const { transport, last } = setup();
    const p = transport.connect();
    last().say({ ...HELLO, protocol: 9 });
    await expect(p).rejects.toMatchObject({ code: 'network' });
    expect(last().closed).toBe(true);
    expect(transport.state.kind).toBe('closed');
  });

  it('reconectar abre un socket nuevo', async () => {
    const { transport, sockets, last } = await opened();
    last().drop();
    const p = transport.connect();
    expect(sockets).toHaveLength(2);
    last().say(HELLO);
    await p;
    expect(transport.state.kind).toBe('open');
  });

  it('al entrar saluda con su idioma para que los errores salgan en él', async () => {
    setLanguage('en');
    const { last } = await opened();
    expect(last().greetings).toEqual([{ event: 'hello', lang: 'en' }]);
    // Una reconexión vuelve a saludar (el servidor no recuerda nada entre conexiones).
    setLanguage('es');
    const h = await opened();
    expect(h.last().greetings).toEqual([{ event: 'hello', lang: 'es' }]);
  });

  it('los avisos `document` del servidor llegan a quien los escucha, y se puede dejar de escuchar', async () => {
    const { transport, last } = await opened();
    const seen: [string, Record<string, unknown>][] = [];
    const off = transport.onServerEvent((ev, msg) => seen.push([ev, msg]));
    last().say({ event: 'document', tab_id: 't1', revision: 8 });
    // Los eventos del canal (hello, closed...) no se reparten: tienen su propio estado.
    last().say({ event: 'closed', reason: 'revoked' });
    expect(seen).toEqual([['document', { event: 'document', tab_id: 't1', revision: 8 }]]);
    off();
    last().say({ event: 'document', tab_id: 't1', revision: 9 });
    expect(seen).toHaveLength(1);
  });

  it('los errores de sincronización conservan su código y sus datos', async () => {
    const { transport, last } = await opened();
    const p = transport.request('apply_document', { tab_id: 't1' });
    last().say({ id: 1, ok: false, error: { code: 'conflict', message: 'x', data: { current_revision: 9 } } });
    const err = await p.catch((e: unknown) => e);
    expect(err).toMatchObject({ code: 'conflict', data: { current_revision: 9 } });
    for (const [i, code] of (['job_running', 'not_found', 'invalid', 'internal'] as const).entries()) {
      const q = transport.request('get_document');
      last().say({ id: i + 2, ok: false, error: { code, message: 'x' } });
      await expect(q).rejects.toMatchObject({ code });
    }
  });

  it('los mensajes del documento no son comandos de la lista blanca', () => {
    expect(isRemoteCommand('get_document')).toBe(false);
    expect(isRemoteCommand('apply_document')).toBe(false);
    expect(isRemoteCommand('trace_image_bytes')).toBe(true);
    expect(isRemoteCommand('trace_image')).toBe(false);
  });

  it('close() cierra por decisión propia', async () => {
    const { transport, last } = await opened();
    const p = transport.request('list_fonts');
    transport.close();
    expect(last().closed).toBe(true);
    await expect(p).rejects.toMatchObject({ code: 'closed' });
    expect(transport.state).toMatchObject({ kind: 'closed', reason: 'local' });
  });

  it('un servidor que no deja abrir el socket cuenta como falta de red', async () => {
    const t = new RemoteTransport({
      open: () => {
        throw new Error('bloqueado');
      },
    });
    await expect(t.connect()).rejects.toMatchObject({ code: 'network' });
  });
});

describe('arranque en el navegador de la tablet', () => {
  it('lee el código del fragmento', () => {
    const code = 'a'.repeat(32);
    expect(readPairCode(`#pair=${code}`)).toBe(code);
    expect(readPairCode(`pair=${code}`)).toBe(code);
    for (const bad of ['', '#', '#pair=', '#pair=xyz', `#pair=${code}&x=1`, `#${code}`, '#pair=' + 'a'.repeat(15), '#pair=' + 'a'.repeat(65)]) {
      expect(readPairCode(bad), bad).toBeNull();
    }
  });

  it('arma la dirección del WebSocket con el mismo servidor', () => {
    expect(socketUrl({ protocol: 'http:', host: '192.168.1.20:47803' })).toBe('ws://192.168.1.20:47803/design/ws');
    expect(socketUrl({ protocol: 'https:', host: 'x:1' })).toBe('wss://x:1/design/ws');
  });

  it('canjea el código con las marcas que exige el servidor', async () => {
    const doFetch = vi.fn().mockResolvedValue(new Response('{"ok":true}', { status: 200 }));
    await pairWithCode('abc', doFetch as unknown as typeof fetch);
    const [url, init] = doFetch.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('/design/pair');
    expect(init).toMatchObject({ method: 'POST', credentials: 'same-origin' });
    expect((init.headers as Record<string, string>)['X-Requested-With']).toBe('tlaku');
    expect(JSON.parse(init.body as string)).toEqual({ code: 'abc' });
  });

  it('un código malo, bloqueado o sin red fallan con su código', async () => {
    const bad = vi.fn().mockResolvedValue(new Response('{"code":"bad_code","message":"Caducó."}', { status: 401 }));
    await expect(pairWithCode('x', bad as unknown as typeof fetch)).rejects.toMatchObject({ code: 'bad_code', message: 'Caducó.' });
    const locked = vi.fn().mockResolvedValue(new Response('{"code":"locked","message":"Espera."}', { status: 429 }));
    await expect(pairWithCode('x', locked as unknown as typeof fetch)).rejects.toMatchObject({ code: 'locked' });
    const down = vi.fn().mockRejectedValue(new TypeError('fallo'));
    await expect(pairWithCode('x', down as unknown as typeof fetch)).rejects.toMatchObject({ code: 'network' });
  });
});

describe('selección del transporte', () => {
  it('mock sin VITE_API; tauri con motor de Tauri; remote en un navegador sin Tauri', () => {
    expect(resolveApiKind(undefined, true)).toBe('mock');
    expect(resolveApiKind('mock', false)).toBe('mock');
    expect(resolveApiKind('tauri', true)).toBe('tauri');
    expect(resolveApiKind('tauri', false)).toBe('remote');
    expect(resolveApiKind('otra-cosa' as never, false)).toBe('mock');
  });
});
