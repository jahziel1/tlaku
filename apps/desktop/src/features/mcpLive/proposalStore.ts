import type { Document, McpBridgeReply } from '@/api/types';
import { create } from 'zustand';

/**
 * Propuestas del agente que esperan la decisión del usuario (modo propuesta de la conexión en vivo,
 * método `propose_document` del puente). Solo el estado: la lógica de decidir y caducar vive en
 * `proposals.ts` y la ventana con Aplicar / Descartar en `ProposalHost.tsx`.
 */
export interface Proposal {
  /** Número propio (no el de la petición del puente). */
  id: number;
  tabId: string;
  /** Texto del agente para el historial («Agente: {label}»). */
  label: string;
  /** Revisión de la pestaña sobre la que el agente basó su propuesta. */
  baseRevision: number;
  /** Diseño propuesto (ya validado por el motor). */
  document: Document;
  /** Segundos que el agente está dispuesto a esperar (para avisar al usuario). */
  timeoutS: number;
  /** Responde al agente (una sola vez). */
  settle: (reply: McpBridgeReply) => void;
}

export const useProposals = create<{ open: Proposal[] }>()(() => ({ open: [] }));

/** ¿Hay una propuesta esperando en esta pestaña? (Entonces `apply_document` en ella da `conflict`.) */
export function hasOpenProposal(tabId: string): boolean {
  return useProposals.getState().open.some((p) => p.tabId === tabId);
}
