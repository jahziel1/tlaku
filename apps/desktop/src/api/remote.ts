/**
 * Tercer transporte de la capa `api/`: la interfaz que corre en el navegador de una **tablet** y
 * llama a la computadora por WebSocket (ver `docs/diseno-tablet-t2.md` y `src-tauri/src/design_remote/`).
 *
 * - Solo viajan los comandos de la lista blanca ([`REMOTE_COMMANDS`], idéntica a `ALLOWED` en
 *   `design_remote/dispatch.rs`; una prueba compara ambas): cálculo puro de edición. Cualquier otro
 *   método de `LaserApi` falla aquí mismo con `not_available` y, si alguien lo forzara, el servidor lo
 *   rechaza con `forbidden`. **La máquina y los archivos del disco nunca salen de la computadora.**
 * - Protocolo v1 (JSON de texto). Cliente a servidor: `{id, cmd, args}`. Servidor a cliente:
 *   `{id, ok: true, result}` o `{id, ok: false, error: {code, message, data?}}`, y eventos `{event: ...}`:
 *   `hello` (entró), `unauthorized` / `busy` (no entró; el servidor cierra con 4401 / 4409), `closed`
 *   (la PC expulsó esta sesión, o otra conexión de la misma tablet tomó el candado) y `document` (el
 *   documento de la pestaña cargada cambió en la PC; ver `features/tablet/sync.ts`). Al entrar, la tablet
 *   responde con su idioma (`{event: 'hello', lang}`) para que los errores del motor salgan en él.
 * - `get_document` y `apply_document` viajan con el mismo formato de petición, pero **no son comandos de
 *   Tauri** ni están en `REMOTE_COMMANDS`: son mensajes del transporte (`getDocument`, `applyDocument`).
 * - El WebSocket se inyecta (`open`), así que todo se prueba con un socket falso.
 */
import { getLanguage, t } from '@/i18n';
import { COMMAND_NAMES, type LaserApi } from './api';

/** Versión del protocolo que habla este cliente. */
export const REMOTE_PROTOCOL = 1;

/** Comandos de Tauri que una tablet puede llamar. Debe coincidir con `ALLOWED` de `dispatch.rs`. */
export const REMOTE_COMMANDS: readonly string[] = [
  'freehand_fit',
  'recognize_shape',
  'geometry_op',
  'shape_op',
  'warp_objects',
  'hull_outline',
  'tangent_circles',
  'text_outline',
  'font_capabilities',
  'list_fonts',
  'generate_code',
  'list_generators',
  'generate_part',
  'review_design',
  'trace_image_bytes',
  'design_cut_preview',
  'script_inspect',
  'script_run',
];

const ALLOWED = new Set(REMOTE_COMMANDS);

/** ¿Puede una tablet llamar a este comando? */
export function isRemoteCommand(cmd: string): boolean {
  return ALLOWED.has(cmd);
}

export type RemoteErrorCode =
  // del servidor, por comando
  | 'forbidden'
  | 'bad_args'
  | 'failed'
  | 'bad_request'
  | 'too_many_requests'
  // de la sincronización del documento
  | 'conflict'
  | 'job_running'
  | 'not_found'
  | 'invalid'
  | 'internal'
  // del canal
  | 'unauthorized'
  | 'busy'
  | 'revoked'
  | 'closed'
  // de este cliente
  | 'not_available'
  | 'timeout'
  | 'network'
  // del emparejamiento
  | 'bad_code'
  | 'locked';

/** Error de la tablet: `code` dice qué pasó, `message` ya viene en el idioma de la persona. */
export class RemoteError extends Error {
  constructor(
    readonly code: RemoteErrorCode,
    message: string,
    /** Si `code` es `busy`: la tablet que está editando. */
    readonly holder?: string,
    /** Datos del error del servidor (en `conflict`, `{ current_revision }`). */
    readonly data?: unknown,
  ) {
    super(message);
    this.name = 'RemoteError';
  }
}

// ---------------------------------------------------------------------------
// Socket
// ---------------------------------------------------------------------------

/** Lo que se usa de un `WebSocket` (el navegador y el doble de las pruebas lo cumplen). */
export interface SocketLike {
  send(data: string): void;
  close(code?: number, reason?: string): void;
  onopen: ((ev: Event) => void) | null;
  onmessage: ((ev: MessageEvent) => void) | null;
  onclose: ((ev: CloseEvent) => void) | null;
  onerror: ((ev: Event) => void) | null;
}

export interface Hello {
  protocol: number;
  app_version: string;
  session: string;
}

/** Estado del enlace con la computadora. */
export type LinkState =
  | { kind: 'idle' }
  | { kind: 'connecting' }
  | { kind: 'open'; hello: Hello }
  | { kind: 'closed'; reason: 'unauthorized' | 'busy' | 'revoked' | 'lost' | 'local'; message?: string; holder?: string };

interface Pending {
  resolve: (value: unknown) => void;
  reject: (error: RemoteError) => void;
  timer: ReturnType<typeof setTimeout>;
}

export interface TransportOptions {
  /** Abre el socket (en el navegador, `new WebSocket(url)`). */
  open: () => SocketLike;
  /** Cuánto se espera la respuesta de un comando (ms). Por omisión, 2 minutos: un texto largo tarda. */
  requestTimeoutMs?: number;
}

/** El WebSocket de edición: una conexión, peticiones con `id` y estado observable. */
export class RemoteTransport {
  private socket: SocketLike | null = null;
  private nextId = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly listeners = new Set<(s: LinkState) => void>();
  private readonly eventListeners = new Set<(event: string, msg: Record<string, unknown>) => void>();
  private refusal: Extract<LinkState, { kind: 'closed' }> | null = null;
  private hello: ((h: Hello) => void) | null = null;
  private helloFail: ((e: RemoteError) => void) | null = null;
  private current: LinkState = { kind: 'idle' };

  constructor(private readonly options: TransportOptions) {}

  get state(): LinkState {
    return this.current;
  }

  /** Avisa de cada cambio de estado. Devuelve la función para cancelar. */
  onState(listener: (s: LinkState) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** Avisa de cada evento del servidor que no es del canal (hoy, `document`). Devuelve la función para cancelar. */
  onServerEvent(listener: (event: string, msg: Record<string, unknown>) => void): () => void {
    this.eventListeners.add(listener);
    return () => this.eventListeners.delete(listener);
  }

  private set(state: LinkState): void {
    this.current = state;
    for (const l of [...this.listeners]) l(state);
  }

  /** Abre el canal y espera el `hello`. Rechaza con `unauthorized`, `busy` o `network`. */
  connect(): Promise<Hello> {
    if (this.current.kind === 'open') return Promise.resolve(this.current.hello);
    this.disposeSocket();
    this.refusal = null;
    this.set({ kind: 'connecting' });
    return new Promise<Hello>((resolve, reject) => {
      this.hello = resolve;
      this.helloFail = reject;
      let socket: SocketLike;
      try {
        socket = this.options.open();
      } catch {
        this.fail('lost', new RemoteError('network', t('tablet.err.network')));
        return;
      }
      this.socket = socket;
      socket.onmessage = (ev) => this.receive(ev.data);
      socket.onerror = () => undefined; // el detalle llega en `onclose`
      socket.onclose = () => {
        if (this.socket === socket) this.closed();
      };
    });
  }

  /** Cierra el canal por decisión de esta tablet. */
  close(): void {
    this.disposeSocket();
    this.rejectAll(new RemoteError('closed', t('tablet.err.closed')));
    if (this.current.kind !== 'closed') this.set({ kind: 'closed', reason: 'local' });
  }

  /** Llama a un comando. Rechaza con `RemoteError`. No filtra: el servidor aplica la lista blanca. */
  request<T = unknown>(cmd: string, args?: object): Promise<T> {
    const socket = this.socket;
    if (!socket || this.current.kind !== 'open') {
      return Promise.reject(new RemoteError('closed', t('tablet.err.closed')));
    }
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new RemoteError('timeout', t('tablet.err.timeout', { cmd })));
      }, this.options.requestTimeoutMs ?? 120_000);
      this.pending.set(id, { resolve: resolve as (v: unknown) => void, reject, timer });
      try {
        socket.send(JSON.stringify(args === undefined ? { id, cmd } : { id, cmd, args }));
      } catch {
        clearTimeout(timer);
        this.pending.delete(id);
        reject(new RemoteError('closed', t('tablet.err.closed')));
      }
    });
  }

  // --- recepción ---

  private receive(raw: unknown): void {
    if (typeof raw !== 'string') return;
    let msg: Record<string, unknown>;
    try {
      const parsed: unknown = JSON.parse(raw);
      if (typeof parsed !== 'object' || parsed === null) return;
      msg = parsed as Record<string, unknown>;
    } catch {
      return;
    }
    if (typeof msg.event === 'string') {
      this.onEvent(msg.event, msg);
      return;
    }
    const id = msg.id;
    if (typeof id !== 'number') return;
    const p = this.pending.get(id);
    if (!p) return;
    this.pending.delete(id);
    clearTimeout(p.timer);
    if (msg.ok === true) {
      p.resolve(msg.result);
      return;
    }
    const e = (msg.error ?? {}) as { code?: unknown; message?: unknown; data?: unknown };
    p.reject(new RemoteError(knownCode(e.code), typeof e.message === 'string' ? e.message : t('tablet.err.unknown'), undefined, e.data));
  }

  private onEvent(event: string, msg: Record<string, unknown>): void {
    const text = typeof msg.message === 'string' ? msg.message : undefined;
    switch (event) {
      case 'hello': {
        const hello: Hello = {
          protocol: Number(msg.protocol ?? 0),
          app_version: String(msg.app_version ?? ''),
          session: String(msg.session ?? ''),
        };
        if (hello.protocol !== REMOTE_PROTOCOL) {
          this.fail('lost', new RemoteError('network', t('tablet.err.protocol', { version: hello.protocol })));
          return;
        }
        this.set({ kind: 'open', hello });
        this.hello?.(hello);
        this.hello = this.helloFail = null;
        // El servidor responde los errores en este idioma (si no, en el de la computadora).
        try {
          this.socket?.send(JSON.stringify({ event: 'hello', lang: getLanguage() }));
        } catch {
          /* si el canal ya se cayó, `onclose` lo cuenta */
        }
        return;
      }
      case 'unauthorized':
        this.refusal = { kind: 'closed', reason: 'unauthorized', message: text };
        return;
      case 'busy':
        this.refusal = {
          kind: 'closed',
          reason: 'busy',
          message: text,
          holder: typeof msg.holder === 'string' ? msg.holder : undefined,
        };
        return;
      case 'closed':
        this.refusal = { kind: 'closed', reason: 'revoked', message: text };
        return;
      default:
        // Los que no son del canal (`document`) van a quien los escuche; los desconocidos se ignoran.
        for (const l of [...this.eventListeners]) l(event, msg);
        return;
    }
  }

  private closed(): void {
    const why = this.refusal ?? { kind: 'closed' as const, reason: 'lost' as const };
    this.socket = null;
    const error =
      why.reason === 'unauthorized'
        ? new RemoteError('unauthorized', why.message ?? t('tablet.err.unauthorized'))
        : why.reason === 'busy'
          ? new RemoteError('busy', why.message ?? t('tablet.err.busy', { who: why.holder ?? '?' }), why.holder)
          : why.reason === 'revoked'
            ? new RemoteError('revoked', why.message ?? t('tablet.err.revoked'))
            : new RemoteError('network', t('tablet.err.network'));
    this.fail(why.reason, error, why);
  }

  private fail(reason: Extract<LinkState, { kind: 'closed' }>['reason'], error: RemoteError, state?: Extract<LinkState, { kind: 'closed' }>): void {
    this.disposeSocket();
    this.helloFail?.(error);
    this.hello = this.helloFail = null;
    this.rejectAll(error.code === 'network' ? new RemoteError('closed', t('tablet.err.closed')) : error);
    this.set(state ?? { kind: 'closed', reason, message: error.message });
  }

  private rejectAll(error: RemoteError): void {
    for (const p of this.pending.values()) {
      clearTimeout(p.timer);
      p.reject(error);
    }
    this.pending.clear();
  }

  private disposeSocket(): void {
    const s = this.socket;
    this.socket = null;
    if (!s) return;
    s.onmessage = s.onclose = s.onerror = s.onopen = null;
    try {
      s.close();
    } catch {
      /* ya estaba cerrado */
    }
  }
}

const CODES: ReadonlySet<string> = new Set<RemoteErrorCode>([
  'forbidden',
  'bad_args',
  'failed',
  'bad_request',
  'too_many_requests',
  'conflict',
  'job_running',
  'not_found',
  'invalid',
  'internal',
]);

function knownCode(raw: unknown): RemoteErrorCode {
  return typeof raw === 'string' && CODES.has(raw) ? (raw as RemoteErrorCode) : 'failed';
}

// ---------------------------------------------------------------------------
// La API
// ---------------------------------------------------------------------------

/**
 * `LaserApi` sobre el WebSocket. Los comandos de la lista blanca viajan; el resto de los métodos
 * (máquina, archivos, preferencias...) falla al instante con `not_available`, sin tocar la red.
 * `on` no entrega eventos de la máquina: una tablet no está conectada a ninguna.
 */
export function createRemoteApi(transport: Pick<RemoteTransport, 'request'>): LaserApi {
  const api: Record<string, unknown> = {};
  for (const [method, cmd] of Object.entries(COMMAND_NAMES)) {
    api[method] = isRemoteCommand(cmd)
      ? (args?: object) => transport.request(cmd, args)
      : () => Promise.reject(new RemoteError('not_available', t('tablet.err.notAvailable', { cmd })));
  }
  api.on = () => Promise.resolve(() => undefined);
  // Los métodos salen de COMMAND_NAMES y la prueba de contrato comprueba que son los mismos que
  // los de LaserApi, así que el molde es seguro.
  return api as unknown as LaserApi;
}

// ---------------------------------------------------------------------------
// Emparejamiento y arranque en el navegador de la tablet
// ---------------------------------------------------------------------------

/** El código del QR viaja en el fragmento: `#pair=<hex>`. */
export function readPairCode(hash: string): string | null {
  const m = /^#?pair=([0-9a-fA-F]{16,64})$/.exec(hash.trim());
  return m ? m[1]! : null;
}

/** `http://ip:puerto/` a `ws://ip:puerto/design/ws`. */
export function socketUrl(loc: { protocol: string; host: string }): string {
  return `${loc.protocol === 'https:' ? 'wss' : 'ws'}://${loc.host}/design/ws`;
}

/** Canjea el código de un solo uso por la sesión (la cookie la pone el servidor). */
export async function pairWithCode(code: string, doFetch: typeof fetch = (...a) => fetch(...a)): Promise<void> {
  let res: Response;
  try {
    res = await doFetch('/design/pair', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Requested-With': 'tlaku' },
      credentials: 'same-origin',
      body: JSON.stringify({ code }),
    });
  } catch {
    throw new RemoteError('network', t('tablet.err.network'));
  }
  if (res.ok) return;
  const body = (await res.json().catch(() => ({}))) as { code?: unknown; message?: unknown };
  const message = typeof body.message === 'string' ? body.message : t('tablet.err.unknown');
  throw new RemoteError(res.status === 429 || body.code === 'locked' ? 'locked' : 'bad_code', message);
}

let tablet: RemoteTransport | null = null;

/** El enlace de esta pestaña con la computadora (uno solo). Abre el WebSocket del mismo servidor que sirvió la página. */
export function getTabletTransport(): RemoteTransport {
  tablet ??= new RemoteTransport({ open: () => new WebSocket(socketUrl(window.location)) });
  return tablet;
}

/** Para pruebas: olvida el enlace. */
export function resetTabletTransport(): void {
  tablet?.close();
  tablet = null;
}
