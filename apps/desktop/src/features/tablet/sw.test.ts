import { describe, expect, it, vi } from 'vitest';
import { cacheName, decide, installServiceWorker, isDesignPath, isStaleCache, SHELL_PAGE, type WorkerScope } from './sw';

const ORIGIN = 'https://192.168.1.20:47803';
const PRECACHE = ['/assets/index-ab12.js', '/assets/index-cd34.css', '/icons/icon-192.png', '/index.html', '/manifest.webmanifest'];
const req = (url: string, over: Partial<{ method: string; mode: string }> = {}) => ({
  method: 'GET',
  mode: 'no-cors',
  url: url.startsWith('http') || url.includes(':') ? url : ORIGIN + url,
  ...over,
});

describe('qué intercepta el service worker', () => {
  it('sirve de la precarga solo los archivos de la lista', () => {
    expect(decide(req('/assets/index-ab12.js'), ORIGIN, PRECACHE)).toBe('asset');
    expect(decide(req('/assets/index-ab12.js?v=1'), ORIGIN, PRECACHE)).toBe('asset');
    expect(decide(req('/icons/icon-192.png'), ORIGIN, PRECACHE)).toBe('asset');
    expect(decide(req('/assets/otro.js'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('/sw.js'), ORIGIN, PRECACHE)).toBe('ignore');
  });

  it('nunca toca /design/*, ni siquiera una navegación o un archivo de la lista', () => {
    for (const path of ['/design/ws', '/design/pair', '/design/api/trace.png', '/design/', '/design']) {
      expect(decide(req(path), ORIGIN, PRECACHE), path).toBe('ignore');
      expect(decide(req(path, { mode: 'navigate' }), ORIGIN, PRECACHE), path).toBe('ignore');
      expect(decide(req(path), ORIGIN, [...PRECACHE, path]), path).toBe('ignore');
    }
    expect(isDesignPath('/designs')).toBe(false); // otro nombre: no es la API
    expect(isDesignPath('/design/x')).toBe(true);
  });

  it('nunca toca POST ni otros métodos', () => {
    for (const method of ['POST', 'PUT', 'DELETE', 'PATCH', 'HEAD', 'OPTIONS']) {
      expect(decide(req('/assets/index-ab12.js', { method }), ORIGIN, PRECACHE), method).toBe('ignore');
      expect(decide(req('/', { method, mode: 'navigate' }), ORIGIN, PRECACHE), method).toBe('ignore');
    }
  });

  it('nunca toca el WebSocket ni esquemas que no sean http(s)', () => {
    expect(decide(req('wss://192.168.1.20:47803/design/ws'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('ws://192.168.1.20:47803/assets/index-ab12.js'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('blob:https://192.168.1.20:47803/uuid'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('data:image/png;base64,AAAA'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('no es una dirección'), ORIGIN, PRECACHE)).toBe('ignore');
  });

  it('no toca otros orígenes', () => {
    expect(decide(req('https://example.com/assets/index-ab12.js'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('http://192.168.1.20:47803/assets/index-ab12.js'), ORIGIN, PRECACHE)).toBe('ignore');
  });

  it('en navegación solo atiende la página de la app', () => {
    expect(decide(req('/', { mode: 'navigate' }), ORIGIN, PRECACHE)).toBe('navigate');
    expect(decide(req('/index.html', { mode: 'navigate' }), ORIGIN, PRECACHE)).toBe('navigate');
    expect(decide(req('/setup', { mode: 'navigate' }), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('/diag.html', { mode: 'navigate' }), ORIGIN, PRECACHE)).toBe('ignore');
  });

  it('lo que no está en la lista no se intercepta, sea imagen de calco o respuesta de la API', () => {
    expect(decide(req('/trace/foto.png'), ORIGIN, PRECACHE)).toBe('ignore');
    expect(decide(req('/api/design'), ORIGIN, PRECACHE)).toBe('ignore');
  });
});

describe('cachés por compilación', () => {
  it('borra solo las cachés del shell de otra compilación', () => {
    expect(cacheName('0.1.4-ab12cd3')).toBe('tlaku-shell-0.1.4-ab12cd3');
    expect(isStaleCache('tlaku-shell-0.1.3-ffff', '0.1.4-ab12cd3')).toBe(true);
    expect(isStaleCache('tlaku-shell-0.1.4-ab12cd3', '0.1.4-ab12cd3')).toBe(false);
    expect(isStaleCache('otra-app', '0.1.4-ab12cd3')).toBe(false);
  });
});

// --- Un service worker de mentira para recorrer install, activate y fetch ---

class FakeCache {
  store = new Map<string, Response>();
  async addAll(requests: Request[]) {
    for (const r of requests) this.store.set(new URL(r.url).pathname, new Response('cuerpo ' + new URL(r.url).pathname));
  }
  async match(key: string) {
    return this.store.get(key);
  }
}

function fakeScope(initial: Record<string, FakeCache> = {}) {
  const caches = new Map<string, FakeCache>(Object.entries(initial));
  const handlers: Record<string, (e: never) => void> = {};
  const scope = {
    caches: {
      open: async (name: string) => {
        if (!caches.has(name)) caches.set(name, new FakeCache());
        return caches.get(name);
      },
      keys: async () => [...caches.keys()],
      delete: async (name: string) => caches.delete(name),
    },
    location: { origin: ORIGIN },
    skipWaiting: vi.fn(async () => undefined),
    clients: { claim: vi.fn(async () => undefined) },
    addEventListener: (type: string, fn: (e: never) => void) => {
      handlers[type] = fn;
    },
  };
  return { scope: scope as unknown as WorkerScope, handlers, caches, raw: scope };
}

const run = async (handler: ((e: never) => void) | undefined) => {
  const waits: Promise<unknown>[] = [];
  handler?.({ waitUntil: (p: Promise<unknown>) => waits.push(p) } as never);
  await Promise.all(waits);
};

/** Dispara un `fetch`; devuelve la respuesta, o `undefined` si el service worker no lo interceptó. */
async function doFetch(handler: ((e: never) => void) | undefined, request: { url: string; method?: string; mode?: string }) {
  let answer: Promise<Response> | Response | undefined;
  handler?.({ request: { method: 'GET', mode: 'no-cors', ...request }, respondWith: (r: Promise<Response> | Response) => (answer = r) } as never);
  return answer === undefined ? undefined : await answer;
}

describe('service worker instalado', () => {
  const config = { build: '0.1.4-ab12cd3', precache: PRECACHE };

  it('install: precarga la lista y se activa; activate: borra las cachés viejas y toma el control', async () => {
    const { scope, handlers, caches, raw } = fakeScope({ 'tlaku-shell-0.1.3-x': new FakeCache(), 'otra-app': new FakeCache() });
    installServiceWorker(scope, config);
    await run(handlers.install);
    expect([...caches.get('tlaku-shell-0.1.4-ab12cd3')!.store.keys()].sort()).toEqual(PRECACHE);
    expect(raw.skipWaiting).toHaveBeenCalled();
    await run(handlers.activate);
    expect([...caches.keys()].sort()).toEqual(['otra-app', 'tlaku-shell-0.1.4-ab12cd3']);
    expect(raw.clients.claim).toHaveBeenCalled();
  });

  it('fetch: los archivos de la lista salen de la caché; lo demás ni se intercepta', async () => {
    const { scope, handlers } = fakeScope();
    installServiceWorker(scope, config);
    await run(handlers.install);
    const hit = await doFetch(handlers.fetch, { url: ORIGIN + '/assets/index-ab12.js' });
    expect(await hit!.text()).toBe('cuerpo /assets/index-ab12.js');
    for (const r of [
      { url: ORIGIN + '/design/pair', method: 'POST' },
      { url: ORIGIN + '/design/ws' },
      { url: 'wss://192.168.1.20:47803/design/ws' },
      { url: ORIGIN + '/trace/foto.png' },
    ]) {
      expect(await doFetch(handlers.fetch, r), r.url).toBeUndefined();
    }
  });

  it('navegación: red primero; sin red, el index.html de la caché', async () => {
    const { scope, handlers } = fakeScope();
    installServiceWorker(scope, config);
    await run(handlers.install);
    const online = vi.fn(async () => new Response('desde la red'));
    vi.stubGlobal('fetch', online);
    expect(await (await doFetch(handlers.fetch, { url: ORIGIN + '/', mode: 'navigate' }))!.text()).toBe('desde la red');
    expect(online).toHaveBeenCalledTimes(1);
    vi.stubGlobal('fetch', vi.fn(async () => Promise.reject(new TypeError('Failed to fetch'))));
    expect(await (await doFetch(handlers.fetch, { url: ORIGIN + '/', mode: 'navigate' }))!.text()).toBe('cuerpo ' + SHELL_PAGE);
    vi.unstubAllGlobals();
  });
});
