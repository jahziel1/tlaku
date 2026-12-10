import { create } from 'zustand';
import { RemoteError, type LinkState, type RemoteTransport } from '@/api/remote';
import type { DeviceProfile, Document } from '@/api/types';
import { t } from '@/i18n';
import { FALLBACK_DEVICE } from '@/lib/device';
import { useStore, type AppState } from '@/store';

/**
 * Sincronización del documento en la **tablet** (fase T2b-1): trae el documento de la pestaña de la
 * computadora, lo mete en el store (la misma maquinaria de edición de la app) y manda cada cambio de
 * vuelta al terminar el gesto. Protocolo y razones: `docs/diseno-tablet-t2.md` (sección 8) y
 * `docs/app-api/diseno-tablet.md`. El lado de la computadora es `deskSync.ts`.
 *
 * - **Una pestaña**: la que la computadora tenía activa al cargar (`get_document` sin `tab_id`); a esa
 *   se atan los envíos y los avisos.
 * - **Al terminar el gesto**: los cambios del store se agrupan (espera de calma) y no se manda nada
 *   mientras un lápiz o dedo siga apoyado. Un solo envío en vuelo: lo que cambie mientras tanto sale
 *   en el siguiente.
 * - **Revisión base**: cada envío lleva la revisión que la tablet conoce. Si la computadora cambió
 *   algo (evento `document`, o `conflict` al enviar) se **recarga** el documento y se avisa; lo que la
 *   tablet tenía sin enviar se pierde (por eso el aviso).
 * - **Reconexión**: si se cae la red, el editor sigue a la vista, reintenta con espera creciente y,
 *   al volver, pide el documento otra vez: si la computadora no cambió, manda lo pendiente; si cambió,
 *   recarga y avisa.
 * - La tablet nunca ve rutas del disco (el servidor las quita) y no puede traer imágenes nuevas.
 */

/** Lo que devuelve `get_document` a la tablet. */
export interface RemoteDocument {
  tab_id: string;
  name: string;
  revision: number;
  document: Document;
  device?: { id: string; name: string; bed: [number, number]; origin: DeviceProfile['origin'] };
}

export type SyncStatus = 'idle' | 'loading' | 'ready' | 'saving' | 'offline' | 'error';

export interface SyncView {
  status: SyncStatus;
  /** Nombre de la pestaña de la computadora. */
  name: string;
  tabId: string | null;
  /** Revisión de la computadora que la tablet conoce. */
  revision: number;
  /** Hay cambios en la tablet que todavía no llegaron a la computadora. */
  unsent: boolean;
  /** Texto del último problema (con `status: 'error'`). */
  error: string | null;
  /** La reconexión se rindió: ofrece reintentar a mano. */
  gaveUp: boolean;
}

const INITIAL: SyncView = { status: 'idle', name: '', tabId: null, revision: 0, unsent: false, error: null, gaveUp: false };

/** Estado visible de la sincronización (lo muestra el editor). */
export const useTabletSync = create<SyncView>()(() => INITIAL);

type Transport = Pick<RemoteTransport, 'request' | 'connect' | 'onState' | 'onServerEvent'>;

export interface SyncDeps {
  transport: Transport;
  /** Por omisión, el store de la app. */
  store?: typeof useStore;
  /** Espera de calma antes de enviar (ms). */
  quietMs?: number;
  /** Esperas entre reintentos de conexión (ms); la última se repite. */
  backoffMs?: number[];
  /** Cuántos reintentos seguidos antes de rendirse. */
  maxAttempts?: number;
  /** De dónde salen los eventos de lápiz o dedo (el navegador; en pruebas, un doble). */
  pointers?: Pick<Window, 'addEventListener' | 'removeEventListener'> | null;
}

const BACKOFF = [1000, 2000, 4000, 8000, 10_000];
const MAX_ATTEMPTS = 40;

export class TabletSync {
  private readonly transport: Transport;
  private readonly store: typeof useStore;
  private readonly quietMs: number;
  private readonly backoff: number[];
  private readonly maxAttempts: number;
  private readonly pointers: SyncDeps['pointers'];

  private tabId: string | null = null;
  private remoteRevision = 0;
  /** `revision` del store de la tablet en el último punto en que coincidía con la computadora. */
  private syncedLocal = 0;
  private applyingRemote = false;
  private sending = false;
  private reloadPending = false;
  private resyncPending = false;
  private waitingGesture = false;
  private down = new Set<number>();
  private pendingLabel: string | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private attempts = 0;
  private offs: (() => void)[] = [];
  private running = false;
  private deviceId: string | null = null;

  constructor(deps: SyncDeps) {
    this.transport = deps.transport;
    this.store = deps.store ?? useStore;
    this.quietMs = deps.quietMs ?? 250;
    this.backoff = deps.backoffMs ?? BACKOFF;
    this.maxAttempts = deps.maxAttempts ?? MAX_ATTEMPTS;
    this.pointers = deps.pointers === undefined ? (typeof window === 'undefined' ? null : window) : deps.pointers;
  }

  // ---------------------------------------------------------------- ciclo de vida

  /** Empieza: carga el documento y se pone a escuchar cambios locales, avisos de la computadora y el estado del enlace. */
  start(): void {
    if (this.running) return;
    this.running = true;
    this.set({ ...INITIAL, status: 'loading' });
    this.offs.push(this.store.subscribe((s, prev) => this.onStore(s, prev)));
    this.offs.push(this.transport.onServerEvent((ev, msg) => this.onEvent(ev, msg)));
    this.offs.push(this.transport.onState((s) => this.onLink(s)));
    const p = this.pointers;
    if (p) {
      const down = (e: Event) => this.down.add((e as PointerEvent).pointerId ?? 0);
      const up = (e: Event) => this.pointerUp((e as PointerEvent).pointerId ?? 0);
      const clear = () => this.pointerUp(null);
      p.addEventListener('pointerdown', down, true);
      p.addEventListener('pointerup', up, true);
      p.addEventListener('pointercancel', up, true);
      p.addEventListener('blur', clear);
      this.offs.push(() => {
        p.removeEventListener('pointerdown', down, true);
        p.removeEventListener('pointerup', up, true);
        p.removeEventListener('pointercancel', up, true);
        p.removeEventListener('blur', clear);
      });
    }
    void this.load();
  }

  stop(): void {
    this.running = false;
    for (const off of this.offs.splice(0)) off();
    if (this.timer) clearTimeout(this.timer);
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.timer = this.retryTimer = null;
    this.down.clear();
    this.tabId = null;
    this.set(INITIAL);
  }

  /** Reintento a mano (después de rendirse). */
  retry(): void {
    this.attempts = 0;
    this.set({ gaveUp: false, status: this.tabId ? 'offline' : 'loading' });
    void this.transport.connect().catch(() => undefined);
  }

  private set(patch: Partial<SyncView>): void {
    useTabletSync.setState(patch);
  }

  private dirty(): boolean {
    return this.tabId !== null && this.store.getState().revision !== this.syncedLocal;
  }

  // ---------------------------------------------------------------- cargar

  /** `get_document` y lo deja en el store. `false` si falló (el estado ya lo dice). */
  private async fetch(tabId: string | undefined): Promise<RemoteDocument | null> {
    try {
      const got = await this.transport.request<RemoteDocument>('get_document', tabId ? { tab_id: tabId } : {});
      return got;
    } catch (e) {
      this.fail(e);
      return null;
    }
  }

  private install(got: RemoteDocument): void {
    this.applyingRemote = true;
    try {
      const s = this.store.getState();
      if (got.device && got.device.id !== this.deviceId) {
        // Solo la cama de la máquina: la tablet no tiene la lista de máquinas ni puede pedirla.
        const device = { ...FALLBACK_DEVICE, id: got.device.id, name: got.device.name, bed: got.device.bed, origin: got.device.origin } as DeviceProfile;
        this.store.setState({ devices: [device], activeDeviceId: device.id });
        this.deviceId = device.id;
        s.replaceDocument(got.document, null);
        this.store.getState().fitBed();
      } else {
        s.replaceDocument(got.document, null);
      }
    } finally {
      this.applyingRemote = false;
    }
    this.tabId = got.tab_id;
    this.remoteRevision = got.revision;
    this.syncedLocal = this.store.getState().revision;
    this.pendingLabel = null;
    this.set({ status: 'ready', name: got.name, tabId: got.tab_id, revision: got.revision, unsent: false, error: null, gaveUp: false });
  }

  /** Primera carga: la pestaña activa de la computadora. */
  private async load(): Promise<void> {
    const got = await this.fetch(undefined);
    if (got && this.running) this.install(got);
  }

  /** Recarga el documento de la pestaña (la computadora cambió). Lo que no se había enviado se pierde: se avisa. */
  private async reload(why: 'event' | 'conflict' | 'job' | 'invalid'): Promise<void> {
    const had = this.dirty();
    if (this.timer) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    const got = await this.fetch(this.tabId ?? undefined);
    if (!got || !this.running) return;
    this.install(got);
    const notify = this.store.getState().notify;
    if (why === 'conflict') notify('warning', t('tablet.sync.conflict'));
    else if (why === 'job') notify('warning', t('tablet.sync.jobRunning'));
    else if (why === 'event') notify(had ? 'warning' : 'info', t(had ? 'tablet.sync.replaced' : 'tablet.sync.updated'));
  }

  /** Tras reconectar: el servidor no recuerda qué pestaña cargamos, así que se pide otra vez. */
  private async resync(): Promise<void> {
    const unsent = this.dirty();
    const got = await this.fetch(this.tabId ?? undefined);
    if (!got || !this.running) return;
    if (got.revision === this.remoteRevision) {
      // La computadora no cambió: se conserva lo de la tablet y se manda lo pendiente.
      this.set({ status: 'ready', error: null, gaveUp: false });
      if (unsent) void this.flush();
      return;
    }
    this.install(got);
    this.store.getState().notify(unsent ? 'warning' : 'info', t(unsent ? 'tablet.sync.replaced' : 'tablet.sync.updated'));
  }

  // ---------------------------------------------------------------- enviar

  private onStore(s: AppState, prev: AppState): void {
    if (s.revision === prev.revision || this.applyingRemote || this.tabId === null) return;
    // Cómo se llamará el cambio en el historial de la computadora («Tablet: …»).
    if (s.past.length < prev.past.length) this.pendingLabel = t('tablet.sync.undoLabel');
    else {
      const last = s.past[s.past.length - 1];
      if (last) this.pendingLabel = t(last.label, last.params);
    }
    this.set({ unsent: true });
    this.schedule();
  }

  private schedule(ms = this.quietMs): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      if (this.down.size > 0) {
        // Todavía hay un lápiz o dedo apoyado: se manda al soltarlo.
        this.waitingGesture = true;
        return;
      }
      void this.flush();
    }, ms);
  }

  private pointerUp(id: number | null): void {
    if (id === null) this.down.clear();
    else this.down.delete(id);
    if (this.down.size === 0 && this.waitingGesture) {
      this.waitingGesture = false;
      this.schedule(Math.min(this.quietMs, 60));
    }
  }

  /** Manda lo que haya sin enviar. Uno a la vez: lo que cambie mientras tanto sale en la siguiente vuelta. */
  private async flush(): Promise<void> {
    if (this.tabId === null || this.sending || !this.dirty()) return;
    this.sending = true;
    try {
      while (this.dirty()) {
        if (this.down.size > 0) {
          this.waitingGesture = true;
          return;
        }
        const s = this.store.getState();
        this.set({ status: 'saving' });
        const res = await this.transport.request<{ revision: number }>('apply_document', {
          tab_id: this.tabId,
          base_revision: this.remoteRevision,
          document: s.doc,
          label: this.pendingLabel ?? t('tablet.sync.defaultLabel'),
        });
        this.remoteRevision = res.revision;
        this.syncedLocal = s.revision;
        this.pendingLabel = null;
        this.set({ revision: res.revision });
      }
      this.set({ status: 'ready', unsent: false, error: null });
    } catch (e) {
      await this.applyFailed(e);
    } finally {
      this.sending = false;
      if (this.reloadPending) {
        this.reloadPending = false;
        void this.reload('event');
      } else if (this.resyncPending) {
        this.resyncPending = false;
        void this.resync();
      }
    }
  }

  private async applyFailed(e: unknown): Promise<void> {
    if (!(e instanceof RemoteError)) return this.fail(e);
    switch (e.code) {
      case 'conflict':
        return this.reload('conflict');
      case 'job_running':
        return this.reload('job');
      case 'invalid':
        this.store.getState().notify('error', t('tablet.sync.invalid', { error: e.message }));
        return this.reload('invalid');
      case 'bad_request':
        // El servidor perdió la pestaña cargada (otra conexión): se vuelve a pedir y se reintenta
        // cuando este envío termine de cerrarse (`flush` no admite dos a la vez).
        this.resyncPending = true;
        return;
      case 'not_found':
        this.set({ status: 'error', error: t('tablet.sync.tabGone') });
        return;
      default:
        return this.fail(e);
    }
  }

  /** Un problema al hablar con la computadora: sin red se queda esperando; lo demás se muestra. */
  private fail(e: unknown): void {
    if (e instanceof RemoteError && (e.code === 'closed' || e.code === 'network')) {
      this.set({ status: 'offline', unsent: this.dirty() });
      return;
    }
    if (e instanceof RemoteError && e.code === 'timeout') {
      // La computadora tardó: se reintenta solo en unos segundos.
      this.set({ status: 'offline', unsent: this.dirty() });
      if (this.dirty()) this.schedule(3000);
      return;
    }
    this.set({ status: 'error', error: e instanceof Error ? e.message : String(e) });
  }

  // ---------------------------------------------------------------- avisos y enlace

  private onEvent(event: string, msg: Record<string, unknown>): void {
    if (event !== 'document' || msg.tab_id !== this.tabId || typeof msg.revision !== 'number' || msg.revision <= this.remoteRevision) return;
    if (this.sending) this.reloadPending = true;
    else void this.reload('event');
  }

  private onLink(link: LinkState): void {
    if (link.kind === 'open') {
      if (this.retryTimer) clearTimeout(this.retryTimer);
      this.retryTimer = null;
      this.attempts = 0;
      if (this.tabId === null) void this.load();
      else void this.resync();
      return;
    }
    if (link.kind !== 'closed') return;
    if (link.reason === 'lost') {
      this.set({ status: this.tabId ? 'offline' : this.running ? 'loading' : 'idle', unsent: this.dirty() });
      this.scheduleReconnect();
    }
  }

  private scheduleReconnect(): void {
    if (this.retryTimer || !this.running) return;
    if (this.attempts >= this.maxAttempts) {
      this.set({ gaveUp: true });
      return;
    }
    const delay = this.backoff[Math.min(this.attempts, this.backoff.length - 1)] ?? 10_000;
    this.attempts++;
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      void this.transport.connect().catch(() => undefined);
    }, delay);
  }
}

let current: TabletSync | null = null;

/** La sincronización de esta pestaña del navegador (una sola). */
export function getTabletSync(transport: Transport): TabletSync {
  current ??= new TabletSync({ transport });
  return current;
}

/** Para pruebas: olvida la sincronización. */
export function resetTabletSync(): void {
  current?.stop();
  current = null;
}
