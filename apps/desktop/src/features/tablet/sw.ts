/**
 * Lógica del service worker de la tablet (`/sw.js`). Es la **única fuente**: `scripts/gen-sw.mjs` transpila
 * este archivo y le agrega la llamada `installServiceWorker(self, { build, precache })` con la lista de
 * archivos de la compilación. Por eso no importa nada y solo exporta funciones y constantes.
 *
 * Reglas (`docs/diseno-tablet-t3.md`, sección 4.9):
 * - Solo se cachea código de la app: la lista de precarga. Nunca un diseño, una imagen, una respuesta de la
 *   API ni el código de emparejamiento.
 * - Navegación: red primero y, sin red, el `index.html` cacheado.
 * - Todo lo demás (`/design/*`, `POST`, el WebSocket, imágenes de calco, otros orígenes) **no se intercepta**:
 *   el service worker ni llama a `respondWith`.
 */

export const SHELL_PREFIX = 'tlaku-shell-';
/** Página que se sirve sin red; también la entrada de la lista de precarga. */
export const SHELL_PAGE = '/index.html';

/** Nombre de la caché de una compilación. */
export function cacheName(build: string): string {
  return SHELL_PREFIX + build;
}

/** ¿Es una caché del shell de otra compilación (y por tanto se borra)? Las ajenas no se tocan. */
export function isStaleCache(name: string, build: string): boolean {
  return name.startsWith(SHELL_PREFIX) && name !== cacheName(build);
}

/** Lo que el service worker hace con una petición. */
export type Decision = 'asset' | 'navigate' | 'ignore';

export interface RequestInfo {
  method: string;
  url: string;
  /** `Request.mode`: `navigate` para las navegaciones del documento. */
  mode: string;
}

/** ¿Es la ruta de la API de diseño (`/design/...`)? Nunca pasa por el service worker. */
export function isDesignPath(pathname: string): boolean {
  return pathname === '/design' || pathname.startsWith('/design/');
}

/**
 * Decide qué hacer con una petición: `asset` (de la caché de precarga, con la red de respaldo), `navigate`
 * (red primero, `index.html` sin red) o `ignore` (no se intercepta). Lo que no está en la lista de precarga
 * se ignora, y con él todo lo que no sea `GET` del mismo origen por http(s) (el WebSocket incluido).
 */
export function decide(req: RequestInfo, origin: string, precache: readonly string[]): Decision {
  if (req.method !== 'GET') return 'ignore';
  let url: URL;
  try {
    url = new URL(req.url);
  } catch {
    return 'ignore';
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return 'ignore'; // ws:, wss:, blob:, data:...
  if (url.origin !== origin) return 'ignore';
  if (isDesignPath(url.pathname)) return 'ignore';
  if (req.mode === 'navigate') {
    // Solo la página de la app: `/setup`, `/diag.html`... son del servidor y no se reemplazan por la app.
    return url.pathname === '/' || url.pathname === SHELL_PAGE ? 'navigate' : 'ignore';
  }
  return precache.includes(url.pathname) ? 'asset' : 'ignore';
}

// --- Entorno del service worker, solo lo que se usa (el lib `DOM` no trae los tipos de worker) ---

interface ExtendableEventLike {
  waitUntil(promise: Promise<unknown>): void;
}

interface FetchEventLike extends ExtendableEventLike {
  request: Request;
  respondWith(response: Promise<Response> | Response): void;
}

export interface WorkerScope {
  addEventListener(type: 'install' | 'activate', listener: (event: ExtendableEventLike) => void): void;
  addEventListener(type: 'fetch', listener: (event: FetchEventLike) => void): void;
  caches: CacheStorage;
  location: { origin: string };
  skipWaiting(): Promise<void>;
  clients: { claim(): Promise<void> };
}

export interface SwConfig {
  /** Identificador de la compilación (versión de la app + commit). */
  build: string;
  /** Rutas absolutas de los archivos de la app (`/index.html`, `/assets/...`). */
  precache: readonly string[];
}

/** Engancha `install`, `activate` y `fetch`. */
export function installServiceWorker(scope: WorkerScope, config: SwConfig): void {
  const name = cacheName(config.build);

  scope.addEventListener('install', (event) => {
    event.waitUntil(
      (async () => {
        const cache = await scope.caches.open(name);
        // `reload`: salta la caché HTTP del navegador para no guardar archivos viejos bajo la compilación nueva.
        await cache.addAll(config.precache.map((path) => new Request(new URL(path, scope.location.origin), { cache: 'reload' })));
        await scope.skipWaiting();
      })(),
    );
  });

  scope.addEventListener('activate', (event) => {
    event.waitUntil(
      (async () => {
        for (const key of await scope.caches.keys()) {
          if (isStaleCache(key, config.build)) await scope.caches.delete(key);
        }
        await scope.clients.claim();
      })(),
    );
  });

  scope.addEventListener('fetch', (event) => {
    const request = event.request;
    const decision = decide(request, scope.location.origin, config.precache);
    if (decision === 'ignore') return;
    event.respondWith(
      (async () => {
        const cache = await scope.caches.open(name);
        if (decision === 'asset') {
          const hit = await cache.match(new URL(request.url).pathname);
          return hit ?? fetch(request);
        }
        try {
          return await fetch(request);
        } catch {
          // Sin red: la app abre y dice «No encuentro la PC» en vez de la página de error del navegador.
          return (await cache.match(SHELL_PAGE)) ?? Response.error();
        }
      })(),
    );
  });
}
