import { getApi } from '@/api';
import type { DesignRequest, Document, McpBridgeReply } from '@/api/types';
import { applyToTab, BridgeFault, getDocumentResult, tabRevision, type ApplyParams } from '@/features/mcpLive/handlers';
import { errorMessage } from '@/lib/errors';
import { selectActiveDevice, useStore, type AppState } from '@/store';
import { jsonEqual, restoreDiskPaths } from './diskPaths';

/**
 * Lado de la computadora de la sincronización del documento con la tablet (fase T2b-1). Responde a lo
 * que el servidor de diseño de `src-tauri/src/design_remote/` reenvía (evento `design://request`) y le
 * avisa cuando el documento de la pestaña que la tablet cargó cambia aquí (`document`).
 *
 * Reutiliza la lógica del puente del MCP (`features/mcpLive/handlers.ts`): misma revisión por pestaña,
 * mismo conflicto, misma regla de trabajo en curso y **una sola entrada de historial**, ahora con la
 * etiqueta «Tablet: …». Lo que añade: el servidor ya quitó las rutas del disco antes de llegar aquí
 * (y rechazó cualquier ruta nueva); aquí se devuelven las que el documento tenía (`restoreDiskPaths`).
 * Protocolo: `docs/app-api/diseno-tablet.md`. Nada de esto toca la máquina.
 */

const state = (): AppState => useStore.getState();

/** Lo que la tablet necesita saber de la máquina para dibujar la cama: nada más (sin puertos ni direcciones). */
function deviceView(s: AppState) {
  const d = selectActiveDevice(s);
  return { id: d.id, name: d.name, bed: [d.bed[0], d.bed[1]] as [number, number], origin: d.origin };
}

// La pestaña que alguna tablet tiene cargada, la última revisión que se le dio a conocer y la pestaña
// que se está cambiando por pedido de la propia tablet (a esa no se le avisa: ya lo sabe por la respuesta).
let watched: string | null = null;
let lastSeen = -1;
let applyingTab: string | null = null;

/**
 * El documento que llegó de la tablet, con las rutas del disco devueltas. Si queda igual al actual (la
 * tablet deshizo lo que había hecho, o reenvió lo mismo) se devuelve el actual tal cual, y así no hay
 * entrada de historial ni sube la revisión.
 */
function restoreFromTablet(incoming: Document, current: Document): Document {
  const restored = restoreDiskPaths(current, incoming);
  return jsonEqual(restored, current) ? current : restored;
}

/** Responde una petición de la tablet. Nunca lanza: los errores van en `error`. */
export async function handleDesignRequest(req: DesignRequest): Promise<McpBridgeReply> {
  try {
    const p = req.params ?? {};
    switch (req.method) {
      case 'get_document': {
        const s = state();
        const tab = typeof p.tab_id === 'string' ? p.tab_id : undefined;
        const out = getDocumentResult(s, tab) as { tab_id: string; revision: number };
        watched = out.tab_id;
        lastSeen = out.revision;
        return { result: { ...out, device: deviceView(s) } };
      }
      case 'get_device': {
        // El perfil activo completo (el servidor le quita los datos de conexión antes de dárselo a la tablet):
        // la tablet lo necesita para calcular la vista previa del corte. No toca nada ni cambia el estado.
        return { result: { device: selectActiveDevice(state()) } };
      }
      case 'tablet_apply_document': {
        const params = p as unknown as ApplyParams;
        applyingTab = params.tab_id;
        try {
          const { revision } = applyToTab(params, { source: 'tablet', prepare: restoreFromTablet });
          if (watched === params.tab_id) lastSeen = revision;
          return { result: { revision } };
        } finally {
          applyingTab = null;
        }
      }
      default:
        throw new BridgeFault('bad_request', `Unknown method "${String(req.method)}".`);
    }
  } catch (e) {
    if (e instanceof BridgeFault) return { error: { code: e.code, message: e.message, ...(e.data !== undefined ? { data: e.data } : {}) } };
    return { error: { code: 'internal', message: errorMessage(e) } };
  }
}

/** Contesta una petición; si no se puede, el servidor vence solo (10 s) y avisa a la tablet. */
export async function answerDesignRequest(
  req: DesignRequest,
  reply: (args: { req: number; reply: McpBridgeReply }) => Promise<boolean> = (a) => getApi().designRemoteReply(a),
): Promise<void> {
  const result = await handleDesignRequest(req);
  await reply({ req: req.req, reply: result }).catch(() => undefined);
}

/**
 * Avisa a las tablets cuando la pestaña cargada cambió **aquí**. Se llama con cada cambio del store;
 * solo hace algo si la revisión de esa pestaña cambió y no la causó la propia tablet. Si ninguna
 * tablet escucha (el servidor responde `false`), deja de avisar hasta que una pida el documento.
 */
export function notifyIfChanged(s: AppState, notify: (a: { tab_id: string; revision: number }) => Promise<boolean> = (a) => getApi().designRemoteDocumentChanged(a)): void {
  const tab = watched;
  if (tab === null) return;
  const revision = tabRevision(s, tab);
  if (revision === null) {
    // La pestaña se cerró: la tablet se enterará al intentar guardar (`not_found`).
    watched = null;
    return;
  }
  if (applyingTab === tab || revision === lastSeen) return;
  lastSeen = revision;
  void notify({ tab_id: tab, revision })
    .then((listening) => {
      if (!listening && watched === tab) watched = null;
    })
    .catch(() => undefined);
}

/**
 * Arranque (lo monta el shell una vez, solo en la ventana principal): atiende `design://request` de una
 * en una y vigila los cambios del documento. Devuelve cómo deshacerlo.
 */
export function startDeskSync(): () => void {
  const api = getApi();
  let stopped = false;
  let off: (() => void) | undefined;
  let queue: Promise<void> = Promise.resolve();
  void api
    .on('design://request', (req) => {
      queue = queue.then(() => answerDesignRequest(req));
    })
    .then((u) => (stopped ? u() : (off = u)));
  const unsubscribe = useStore.subscribe((s, prev) => {
    // Barato: la mayoría de los cambios del store no tocan ninguna revisión.
    if (s.revision !== prev.revision || s.activeTabId !== prev.activeTabId || s.tabs !== prev.tabs) notifyIfChanged(s);
  });
  return () => {
    stopped = true;
    unsubscribe();
    off?.();
    watched = null;
  };
}

/** Para pruebas: olvida lo que alguna tablet tenía cargado. */
export function resetDeskSync(): void {
  watched = null;
  lastSeen = -1;
  applyingTab = null;
}
