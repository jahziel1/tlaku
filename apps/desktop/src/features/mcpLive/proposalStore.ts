import type { Document, McpBridgeReply } from '@/api/types';
import { create } from 'zustand';

/**
 * Propuestas que esperan la decisión del usuario: las del agente (modo propuesta de la conexión en vivo,
 * método `propose_document` del puente) y las de un script (diálogo «Scripts»). Solo el estado: la lógica de decidir y caducar vive en
 * `proposals.ts` y la ventana con Aplicar / Descartar en `ProposalHost.tsx`.
 */
export interface Proposal {
  /** Número propio (no el de la petición del puente). */
  id: number;
  /**
   * Quién propone: `agent` = el agente del MCP (espera la decisión y caduca por plazo); `script` = un script
   * que la persona corrió desde el diálogo «Scripts» (se abre en local, sin plazo, y su `settle` solo cierra).
   */
  source: 'agent' | 'script';
  tabId: string;
  /** Texto del agente o nombre del script para el historial («Agente: {label}» / «Script: {label}»). */
  label: string;
  /** Revisión de la pestaña sobre la que el agente basó su propuesta. */
  baseRevision: number;
  /** Diseño propuesto (ya validado por el motor). */
  document: Document;
  /** Segundos que el agente está dispuesto a esperar (para avisar al usuario); 0 en un script (no hay plazo). */
  timeoutS: number;
  /** Responde al agente (una sola vez). */
  settle: (reply: McpBridgeReply) => void;
}

export const useProposals = create<{ open: Proposal[] }>()(() => ({ open: [] }));

/** ¿Hay una propuesta de un script esperando? (El diálogo «Scripts» se esconde mientras la persona decide.) */
export function hasScriptProposal(): boolean {
  return useProposals.getState().open.some((p) => p.source === 'script');
}

/** ¿Hay una propuesta esperando en esta pestaña? (Entonces `apply_document` en ella da `conflict`.) */
export function hasOpenProposal(tabId: string): boolean {
  return useProposals.getState().open.some((p) => p.tabId === tabId);
}
