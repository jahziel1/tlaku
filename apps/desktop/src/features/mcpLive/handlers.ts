import { getApi } from '@/api';
import type { Document, McpBridgeReply, McpBridgeRequest } from '@/api/types';
import { openPathInTab } from '@/features/history/files';
import { baseName } from '@/features/history/paths';
import { t } from '@/i18n';
import { normalizeLayers } from '@/lib/layers';
import { errorMessage } from '@/lib/errors';
import { getPref, isJobBusy, tabDoc, tabLabel, tabViews, useStore, type AppState } from '@/store';
import { hasOpenProposal, useProposals, type Proposal } from './proposalStore';

/**
 * Lado de la interfaz del modo en vivo del MCP: responde a lo que el puente de `src-tauri` reenvía
 * (evento `mcp://request`). Aquí vive todo lo que depende del documento; el lado Rust solo valida el
 * formato y mueve mensajes. Protocolo: `docs/app-api/mcp-puente.md`.
 *
 * Reglas:
 * - Solo se atiende con el interruptor `mcpLive` encendido (si no, `live_disabled`).
 * - Cada pestaña lleva su `revision` (ver `DocumentSlice.revision`). Un `apply_document` con otra
 *   `base_revision` es un `conflict`: el usuario cambió algo mientras tanto.
 * - Un lote aplicado es UNA entrada de historial («Agente: …»): un Deshacer lo quita entero.
 * - Nunca se cambia la pestaña desde la que corre un trabajo (`job_running`).
 * - Con una propuesta abierta en una pestaña (`propose_document`, ver `proposals.ts`), `apply_document`
 *   en esa pestaña da `conflict`: el usuario está decidiendo sobre otro cambio.
 * - `decide_proposal` resuelve esa misma propuesta desde el chat (vista MCP Apps) por el mismo camino que los
 *   botones de la ventana.
 * - Nada de esto toca la máquina.
 */

/** Error del protocolo (lo que el cliente ve como `error`). */
export class BridgeFault extends Error {
  constructor(
    readonly code: 'bad_request' | 'busy' | 'conflict' | 'internal' | 'invalid' | 'job_running' | 'live_disabled' | 'no_proposal' | 'not_found',
    message: string,
    readonly data?: unknown,
  ) {
    super(message);
  }
}

const state = (): AppState => useStore.getState();

/** Revisión de una pestaña (la activa lee los slices vivos). `null` si no existe. */
export function tabRevision(s: Pick<AppState, 'tabs' | 'activeTabId' | 'revision'>, id: string): number | null {
  if (id === s.activeTabId) return s.revision;
  const data = s.tabs.find((e) => e.id === id)?.data;
  return data ? data.revision : null;
}

/** ¿El trabajo en curso salió de esta pestaña? (Entonces el agente no puede cambiarla.) */
export function isJobOrigin(s: Pick<AppState, 'jobState' | 'jobOrigin'>, id: string): boolean {
  return isJobBusy(s) && s.jobOrigin?.tabId === id;
}

/** `status`: las pestañas abiertas con su revisión. */
export function statusResult(s: AppState): unknown {
  const numbered = s.tabs.length > 1;
  return {
    live_enabled: s.prefs.mcpLive,
    tabs: tabViews(s).map((v) => ({
      tab_id: v.id,
      name: tabLabel(v, numbered),
      path: v.filePath,
      revision: tabRevision(s, v.id) ?? 0,
      active: v.active,
      job_running: isJobOrigin(s, v.id),
    })),
  };
}

/** `get_document`: el documento de una pestaña tal como lo guardaría «Guardar» (forma en memoria del `.tlaku`). */
export function getDocumentResult(s: AppState, tabId: string | undefined): unknown {
  const id = tabId ?? s.activeTabId;
  const view = tabViews(s).find((v) => v.id === id);
  const doc = view ? tabDoc(s, id) : null;
  if (!view || !doc) throw new BridgeFault('not_found', `There is no tab "${id}".`);
  return {
    tab_id: id,
    name: tabLabel(view, s.tabs.length > 1),
    path: view.filePath,
    revision: tabRevision(s, id) ?? 0,
    document: doc,
  };
}

export interface ApplyParams {
  tab_id: string;
  base_revision: number;
  label: string;
  document: Document;
}

/** Lo mínimo que debe tener algo para ser un documento (el motor ya lo validó antes de llegar aquí). */
function looksLikeDocument(d: unknown): d is Document {
  const o = d as { objects?: unknown; layers?: unknown } | null;
  return typeof o === 'object' && o !== null && Array.isArray(o.objects) && Array.isArray(o.layers);
}

/** Quién aplica el documento: cambia la etiqueta del historial y el aviso. */
export type ApplySource = 'agent' | 'tablet' | 'script';

/** Textos por quién aplica: etiqueta por omisión (si no trae una) y aviso al terminar. */
const SOURCE_TEXT = {
  agent: { label: 'help.mcp.live.defaultLabel', applied: 'help.mcp.live.applied' },
  tablet: { label: 'tablet.sync.defaultLabel', applied: 'tablet.sync.applied' },
  script: { label: 'scripts.defaultLabel', applied: 'scripts.applied' },
} as const;

export interface ApplyOptions {
  source: ApplySource;
  /**
   * Ajusta el documento que llega antes de aplicarlo (recibe el actual de la pestaña). Si lanza un
   * `BridgeFault`, no se aplica nada. La tablet lo usa para devolverle las rutas del disco que no vio.
   */
  prepare?: (incoming: Document, current: Document) => Document;
  /** Lo llama la decisión «Aplicar» de una propuesta (que ya es la dueña de la pestaña). */
  fromProposal?: boolean;
}

/**
 * Reemplaza el documento de una pestaña como UNA entrada de historial. Es el núcleo de `apply_document`
 * del MCP y de `tablet_apply_document` de la tablet: mismas reglas (pestaña existente, sin trabajo en
 * curso, revisión base al día), distinta etiqueta («Agente: …» o «Tablet: …»).
 */
export function applyToTab(params: ApplyParams, options: ApplyOptions): { revision: number } {
  const s = state();
  const view = tabViews(s).find((v) => v.id === params.tab_id);
  if (!view) throw new BridgeFault('not_found', `There is no tab "${params.tab_id}".`);
  if (isJobOrigin(s, params.tab_id)) {
    throw new BridgeFault('job_running', 'A job is running from this tab. The design cannot be changed until it finishes.');
  }
  if (!looksLikeDocument(params.document)) throw new BridgeFault('invalid', 'The document is not a valid design.');
  const current = tabRevision(s, params.tab_id) ?? 0;
  if (!options.fromProposal && hasOpenProposal(params.tab_id)) {
    throw new BridgeFault(
      'conflict',
      'A proposal of yours is waiting for the user in this tab (Apply / Discard), so the design cannot be changed now. Wait for the decision and then read the design again with get_document.',
      { current_revision: current, proposal_open: true },
    );
  }
  if (current !== params.base_revision) {
    throw new BridgeFault(
      'conflict',
      `The design changed (revision ${current}, you based your change on ${params.base_revision}). Read it again with get_document and redo the change.`,
      { current_revision: current },
    );
  }
  let document = params.document;
  if (options.prepare) {
    const now = tabDoc(s, params.tab_id);
    if (!now) throw new BridgeFault('not_found', `There is no tab "${params.tab_id}".`);
    document = options.prepare(document, now);
  }
  const label = params.label.trim() || t(SOURCE_TEXT[options.source].label);
  const changed = s.runInTab(params.tab_id, () => state().applyAgentDocument(document, label, options.source));
  if (changed === undefined) throw new BridgeFault('not_found', `There is no tab "${params.tab_id}".`);
  const after = state();
  const revision = tabRevision(after, params.tab_id) ?? current;
  if (changed) {
    const name = tabLabel(tabViews(after).find((v) => v.id === params.tab_id) ?? view, after.tabs.length > 1);
    after.notify('info', t(SOURCE_TEXT[options.source].applied, { name, label }));
  }
  return { revision };
}

// ---------------------------------------------------------------------------
// Modo propuesta
// ---------------------------------------------------------------------------

/** Espera por omisión y tope de una propuesta, en segundos (el puente ya acota; aquí se repite por si acaso). */
const PROPOSE_DEFAULT_S = 120;
const PROPOSE_MAX_S = 600;

export type Decision = 'applied' | 'discarded' | 'expired';

let nextProposal = 0;
/** Mientras «Aplicar» cambia el diseño, ese cambio no debe caducar a la propia propuesta. */
let deciding = false;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

/** Quita la propuesta de la lista y responde al agente (una sola vez). */
function settleProposal(p: Proposal, reply: McpBridgeReply): void {
  const t0 = timers.get(p.id);
  if (t0 !== undefined) clearTimeout(t0);
  timers.delete(p.id);
  if (!useProposals.getState().open.some((o) => o.id === p.id)) return;
  useProposals.setState((s) => ({ open: s.open.filter((o) => o.id !== p.id) }));
  p.settle(reply);
}

/** La propuesta caduca: el diseño cambió, la pestaña se cerró o se acabó el tiempo. El agente lo sabe por `expired`. */
export function expireProposal(p: Proposal, why: 'change' | 'time'): void {
  const open = useProposals.getState().open.some((o) => o.id === p.id);
  settleProposal(p, { result: { decision: 'expired' satisfies Decision } });
  if (open) {
    const key = p.source === 'script' ? 'scripts.proposal.expiredChange' : why === 'time' ? 'help.mcp.proposal.expiredTime' : 'help.mcp.proposal.expiredChange';
    state().notify('info', t(key));
  }
}

/** `propose_document`: muestra el diseño propuesto y espera la decisión del usuario (Aplicar / Descartar). */
export function proposeDocumentResult(params: ApplyParams & { timeout_s?: number }): Promise<McpBridgeReply> {
  const s = state();
  const view = tabViews(s).find((v) => v.id === params.tab_id);
  if (!view) throw new BridgeFault('not_found', `There is no tab "${params.tab_id}".`);
  if (isJobOrigin(s, params.tab_id)) {
    throw new BridgeFault('job_running', 'A job is running from this tab. The design cannot be changed until it finishes.');
  }
  if (!looksLikeDocument(params.document)) throw new BridgeFault('invalid', 'The document is not a valid design.');
  const current = tabRevision(s, params.tab_id) ?? 0;
  if (current !== params.base_revision) {
    throw new BridgeFault(
      'conflict',
      `The design changed (revision ${current}, you based your proposal on ${params.base_revision}). Read it again with get_document and redo the proposal.`,
      { current_revision: current },
    );
  }
  if (hasOpenProposal(params.tab_id)) {
    throw new BridgeFault('conflict', 'Another proposal is already waiting for the user in this tab.', { current_revision: current, proposal_open: true });
  }
  const timeoutS = Math.min(PROPOSE_MAX_S, Math.max(1, Number.isFinite(params.timeout_s) ? Math.floor(params.timeout_s as number) : PROPOSE_DEFAULT_S));
  return new Promise<McpBridgeReply>((settle) => {
    const proposal: Proposal = {
      id: ++nextProposal,
      source: 'agent',
      tabId: params.tab_id,
      label: params.label.trim() || t('help.mcp.live.defaultLabel'),
      baseRevision: params.base_revision,
      document: normalizeLayers(params.document),
      timeoutS,
      settle,
    };
    useProposals.setState((st) => ({ open: [...st.open, proposal] }));
    timers.set(proposal.id, setTimeout(() => expireProposal(proposal, 'time'), timeoutS * 1000));
  });
}

/**
 * Propuesta de un **script** (diálogo «Scripts»): la misma ventana Antes/Propuesta que la del agente, abierta en
 * local. No hay puente ni plazo (la persona está en la pantalla): solo caduca si el diseño cambia o se cierra la
 * pestaña. Aplicar es una sola entrada de historial («Script: {nombre}»); Descartar no cambia nada.
 * Devuelve `null` si no se pudo abrir (la pestaña no existe, hay un trabajo en curso desde ella o ya hay otra
 * propuesta abierta en ella).
 */
export function proposeScriptResult(params: { tabId: string; name: string; document: Document }): Promise<'applied' | 'discarded' | 'expired'> | null {
  const s = state();
  if (!tabViews(s).some((v) => v.id === params.tabId)) return null;
  if (isJobOrigin(s, params.tabId)) return null;
  if (hasOpenProposal(params.tabId) || !looksLikeDocument(params.document)) return null;
  const baseRevision = tabRevision(s, params.tabId) ?? 0;
  return new Promise((resolve) => {
    const proposal: Proposal = {
      id: ++nextProposal,
      source: 'script',
      tabId: params.tabId,
      label: params.name.trim() || t('scripts.defaultLabel'),
      baseRevision,
      document: normalizeLayers(params.document),
      timeoutS: 0,
      settle: (reply) => resolve(reply.error ? 'discarded' : ((reply.result as { decision: 'applied' | 'discarded' | 'expired' }).decision ?? 'discarded')),
    };
    useProposals.setState((st) => ({ open: [...st.open, proposal] }));
  });
}

/**
 * Resuelve una propuesta abierta: «Aplicar» es un `apply_document` más (una sola entrada «Agente: …»);
 * «Descartar» no toca nada. Responde a la `propose_document` que esperaba y devuelve esa misma respuesta.
 * Es el camino único: lo usan los botones de la ventana y `decide_proposal` (la vista dentro del chat).
 */
function resolveProposal(p: Proposal, decision: 'applied' | 'discarded'): McpBridgeReply {
  if (decision === 'discarded') {
    const reply: McpBridgeReply = { result: { decision: 'discarded' satisfies Decision } };
    settleProposal(p, reply);
    return reply;
  }
  try {
    deciding = true;
    const { revision } = applyToTab({ tab_id: p.tabId, base_revision: p.baseRevision, label: p.label, document: p.document }, { source: p.source === 'script' ? 'script' : 'agent', fromProposal: true });
    deciding = false;
    const reply: McpBridgeReply = { result: { decision: 'applied' satisfies Decision, revision } };
    settleProposal(p, reply);
    return reply;
  } catch (e) {
    deciding = false;
    if (e instanceof BridgeFault && e.code === 'conflict') {
      expireProposal(p, 'change');
      return { result: { decision: 'expired' satisfies Decision } };
    }
    const reply: McpBridgeReply =
      e instanceof BridgeFault ? { error: { code: e.code, message: e.message, ...(e.data !== undefined ? { data: e.data } : {}) } } : { error: { code: 'internal', message: errorMessage(e) } };
    settleProposal(p, reply);
    return reply;
  }
}

/** El usuario decide en la ventana (botones, Esc). */
export function decideProposal(id: number, decision: 'applied' | 'discarded'): void {
  const p = useProposals.getState().open.find((o) => o.id === id);
  if (p) resolveProposal(p, decision);
}

/**
 * `decide_proposal`: el usuario decide desde la vista del chat (MCP Apps). Mismo efecto que el botón de la
 * ventana: se cierra el diálogo y la `propose_document` que esperaba responde con la misma decisión.
 * Errores: `no_proposal` (esa pestaña no tiene una abierta), `busy` (hay un trabajo en curso desde la
 * pestaña: Aplicar está desactivado; la propuesta sigue abierta) y `conflict` (ya caducó porque el usuario editó).
 */
export function decideProposalResult(params: { tab_id: string; decision: 'apply' | 'discard' }): { decision: 'applied' | 'discarded'; revision?: number } {
  // Solo las del agente: una propuesta de un script la decide la persona en la ventana, nunca el chat.
  const p = useProposals.getState().open.find((o) => o.tabId === params.tab_id && o.source === 'agent');
  if (!p) throw new BridgeFault('no_proposal', `There is no proposal waiting for the user in tab "${params.tab_id}" (it may already have been decided or expired).`);
  if (params.decision === 'apply' && isJobOrigin(state(), p.tabId)) {
    throw new BridgeFault('busy', 'A job is running from this tab, so Apply is disabled. The proposal is still open; the user can apply it when the job finishes.');
  }
  const reply = resolveProposal(p, params.decision === 'apply' ? 'applied' : 'discarded');
  if (reply.error) throw new BridgeFault(reply.error.code as BridgeFault['code'], reply.error.message, reply.error.data);
  const out = reply.result as { decision: 'applied' | 'discarded' | 'expired'; revision?: number };
  if (out.decision === 'expired') {
    throw new BridgeFault('conflict', 'The proposal expired because the design changed while it was open. Nothing was applied.', { current_revision: tabRevision(state(), p.tabId) ?? 0 });
  }
  return out as { decision: 'applied' | 'discarded'; revision?: number };
}

/** Cierra las propuestas del agente con un error (se apagó la conexión en vivo o la interfaz se desmonta). */
export function closeProposals(): void {
  // Las de un script no dependen de la conexión en vivo: se quedan hasta que la persona decida o caduquen.
  for (const p of useProposals.getState().open.filter((o) => o.source === 'agent')) {
    settleProposal(p, { error: { code: 'live_disabled', message: 'Live connection was turned off in Tlaku before the user decided. Nothing was changed.' } });
  }
}

/** Caduca las propuestas cuyo diseño ya no es aquel sobre el que se basaron (el usuario editó, deshizo, cerró la pestaña…). */
export function expireStaleProposals(): void {
  if (deciding) return;
  const s = state();
  for (const p of useProposals.getState().open) {
    if (tabRevision(s, p.tabId) !== p.baseRevision) expireProposal(p, 'change');
  }
}

/**
 * `apply_document`: reemplaza el documento de la pestaña como una sola entrada de historial.
 * `fromProposal`: lo llama la decisión «Aplicar» de una propuesta (que ya es la dueña de la pestaña).
 */
export function applyDocumentResult(params: ApplyParams, fromProposal = false): unknown {
  return applyToTab(params, { source: 'agent', fromProposal });
}

/** `open_path`: abre un archivo en una pestaña con el flujo normal, sin diálogos. */
export async function openPathResult(path: string): Promise<unknown> {
  const [exists] = await getApi().pathsExist({ paths: [path] });
  if (!exists) throw new BridgeFault('not_found', `There is no file at "${path}".`);
  const ok = await openPathInTab(path);
  if (!ok) throw new BridgeFault('invalid', `"${baseName(path)}" could not be opened (unsupported format or damaged file).`);
  const s = state();
  return { tab_id: s.activeTabId };
}

function textParam(params: Record<string, unknown>, key: string): string | undefined {
  const v = params[key];
  return typeof v === 'string' ? v : undefined;
}

/** Atiende una petición del puente y devuelve la respuesta (nunca lanza: los errores van en `error`). */
export async function handleRequest(req: McpBridgeRequest): Promise<McpBridgeReply> {
  try {
    if (!getPref('mcpLive')) throw new BridgeFault('live_disabled', 'Live connection is turned off in Tlaku (Help > Connect an AI agent).');
    const p = req.params ?? {};
    switch (req.method) {
      case 'status':
        return { result: statusResult(state()) };
      case 'get_document':
        return { result: getDocumentResult(state(), textParam(p, 'tab_id')) };
      case 'apply_document':
        return { result: applyDocumentResult(p as unknown as ApplyParams) };
      case 'propose_document':
        return await proposeDocumentResult(p as unknown as ApplyParams & { timeout_s?: number });
      case 'decide_proposal': {
        const tabId = textParam(p, 'tab_id');
        const decision = textParam(p, 'decision');
        if (!tabId) throw new BridgeFault('bad_request', 'Missing "tab_id".');
        if (decision !== 'apply' && decision !== 'discard') throw new BridgeFault('bad_request', '"decision" must be "apply" or "discard".');
        return { result: decideProposalResult({ tab_id: tabId, decision }) };
      }
      case 'open_path': {
        const path = textParam(p, 'path');
        if (!path) throw new BridgeFault('bad_request', 'Missing "path".');
        return { result: await openPathResult(path) };
      }
      default:
        // El puente solo reenvía los de arriba; cualquier otra cosa no se atiende.
        throw new BridgeFault('bad_request', `Unknown method "${String(req.method)}".`);
    }
  } catch (e) {
    if (e instanceof BridgeFault) return { error: { code: e.code, message: e.message, ...(e.data !== undefined ? { data: e.data } : {}) } };
    return { error: { code: 'internal', message: errorMessage(e) } };
  }
}
