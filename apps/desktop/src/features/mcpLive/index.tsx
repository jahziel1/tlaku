import { useEffect } from 'react';
import { isMainWindow } from '@/features/tabs/TabsHost';
import { ProposalHost } from './ProposalHost';
import { startMcpLive } from './mcpLive';

export { useMcpLive } from './mcpLive';

/**
 * Punto de montaje del modo en vivo del MCP (lo monta el shell una sola vez): mantiene el puente del
 * motor al día con la preferencia `mcpLive`, atiende al agente y muestra sus propuestas (Aplicar /
 * Descartar). Solo la ventana principal: las ventanas extra no tienen el puente (el agente trabaja
 * sobre la principal).
 */
export function McpLiveHost() {
  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    void isMainWindow().then((main) => {
      if (main && !cancelled) stop = startMcpLive();
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);
  return <ProposalHost />;
}
