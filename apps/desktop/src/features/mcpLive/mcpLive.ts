import { getApi } from '@/api';
import type { McpBridgeReply, McpBridgeRequest } from '@/api/types';
import { errorMessage } from '@/lib/errors';
import { useStore } from '@/store';
import { create } from 'zustand';
import { closeProposals, expireStaleProposals, handleRequest } from './handlers';
import { useProposals } from './proposalStore';

/**
 * Modo en vivo del servidor MCP, lado de la ventana. Mantiene el puente de `src-tauri` al día con la
 * preferencia `mcpLive` (como el control remoto con las suyas) y responde a sus peticiones con la
 * lógica de `handlers.ts`.
 */

/** Estado del puente tal como lo informó el motor al configurar. `null` mientras no se ha configurado. */
export const useMcpLive = create<{ running: boolean; error: string | null; configured: boolean }>()(() => ({ running: false, error: null, configured: false }));

/** Aplica la preferencia en el motor y guarda el resultado real (otra instancia lo tiene, etc.). */
export async function applyMcpLive(enabled: boolean): Promise<void> {
  try {
    const status = await getApi().mcpBridgeConfigure({ enabled });
    useMcpLive.setState({ running: status.running, error: status.error, configured: true });
  } catch (e) {
    useMcpLive.setState({ running: false, error: errorMessage(e), configured: true });
  }
}

/** Contesta una petición del puente; si no se puede contestar, el puente vence solo (10 s) y avisa al cliente. */
export async function answerRequest(req: McpBridgeRequest, reply: (args: { req: number; reply: McpBridgeReply }) => Promise<boolean> = (a) => getApi().mcpBridgeReply(a)): Promise<void> {
  const result = await handleRequest(req);
  await reply({ req: req.req, reply: result }).catch(() => undefined);
}

/**
 * Arranque (lo monta el shell una vez, solo en la ventana principal): sigue la preferencia `mcpLive` y
 * atiende `mcp://request` de una en una (el cliente es secuencial, pero `open_path` es asíncrono y no
 * debe cruzarse con un `apply_document`), salvo `propose_document`, que espera al usuario y no frena
 * la cola, y `decide_proposal`, que la resuelve. Devuelve cómo deshacerlo y apaga el puente.
 */
export function startMcpLive(): () => void {
  const api = getApi();
  let stopped = false;
  let off: (() => void) | undefined;
  let queue: Promise<void> = Promise.resolve();
  void api
    .on('mcp://request', (req) => {
      // Una propuesta espera al usuario (minutos): no puede frenar la cola de las demás peticiones, y
      // `decide_proposal` (la decisión desde el chat) llega justo mientras ella espera: tampoco hace cola.
      if (req.method === 'propose_document' || req.method === 'decide_proposal') void answerRequest(req);
      else queue = queue.then(() => answerRequest(req));
    })
    .then((u) => (stopped ? u() : (off = u)));

  let applied: boolean | null = null;
  const sync = () => {
    const enabled = useStore.getState().prefs.mcpLive;
    if (enabled === applied) return;
    applied = enabled;
    void applyMcpLive(enabled);
  };
  sync();
  const unsubscribe = useStore.subscribe((s, prev) => {
    if (s.prefs.mcpLive !== prev.prefs.mcpLive) sync();
    // Con el interruptor apagado no queda nada esperando del agente; si cambió el diseño, las propuestas
    // (del agente y de un script, que no dependen del interruptor) caducan.
    if (!s.prefs.mcpLive) closeProposals();
    if (useProposals.getState().open.length > 0) expireStaleProposals();
  });
  return () => {
    stopped = true;
    unsubscribe();
    closeProposals();
    off?.();
    // Al cerrar la ventana el motor apaga el puente solo; aquí se apaga también si solo se desmonta la interfaz.
    if (applied) void applyMcpLive(false);
  };
}
