import type { LaserApi } from '../api';
import type { McpBridgeReply } from '../types';

type Lag = <T>(value: () => T) => Promise<T>;

/** Lo que el puente del MCP simulado recibió de la ventana (para las pruebas). */
export interface MockMcpBridge {
  /** Último valor de `mcpBridgeConfigure` (`null` si nunca se llamó). */
  enabled: boolean | null;
  /** Cuántas veces se configuró. */
  configures: number;
  /** Respuestas que la ventana dio a peticiones del cliente. */
  replies: { req: number; reply: McpBridgeReply }[];
  /** Si no es `null`, `mcpBridgeConfigure` falla al encender con este texto (puerto ocupado, etc.). */
  failWith: string | null;
  /** Archivos «con los que se lanzó» la app: los devuelve `openRequestsTake` una sola vez. */
  launchFiles: string[];
}

/** Puente del MCP simulado: no abre ningún socket, solo guarda lo que la ventana le manda. */
export function mockMcpBridge(lag: Lag): Pick<LaserApi, 'mcpBridgeConfigure' | 'mcpBridgeReply' | 'openRequestsTake'> & { mcpBridge: MockMcpBridge } {
  const mcpBridge: MockMcpBridge = { enabled: null, configures: 0, replies: [], failWith: null, launchFiles: [] };
  return {
    mcpBridge,
    mcpBridgeConfigure: ({ enabled }) =>
      lag(() => {
        mcpBridge.enabled = enabled;
        mcpBridge.configures++;
        if (enabled && mcpBridge.failWith) return { running: false, error: mcpBridge.failWith };
        return { running: enabled, error: null };
      }),
    mcpBridgeReply: ({ req, reply }) =>
      lag(() => {
        mcpBridge.replies.push({ req, reply });
        return true;
      }),
    openRequestsTake: () =>
      lag(() => {
        const files = mcpBridge.launchFiles;
        mcpBridge.launchFiles = [];
        return files;
      }),
  };
}
