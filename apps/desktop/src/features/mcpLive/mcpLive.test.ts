import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document, McpBridgeRequest } from '@/api/types';
import { buildTimeline } from '@/features/history/timeline';
import { applyBundle, buildBundle } from '@/features/settings/bundle';
import { setLanguage, t } from '@/i18n';
import { DEFAULT_PREFS, useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { applyMcpLive, answerRequest, startMcpLive, useMcpLive } from './mcpLive';
import { decideProposal, expireStaleProposals, handleRequest } from './handlers';
import { useProposals } from './proposalStore';

const s = () => useStore.getState();
let api: MockApi;

const doc = (n = 1): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, n), layers: sampleLayers() });

let nextReq = 0;
const req = (method: McpBridgeRequest['method'], params: Record<string, unknown> = {}): McpBridgeRequest => ({ req: ++nextReq, method, params });
/** Resultado de un método (falla si respondió con error). */
async function ok<T = Record<string, unknown>>(method: McpBridgeRequest['method'], params: Record<string, unknown> = {}): Promise<T> {
  const r = await handleRequest(req(method, params));
  expect(r.error, JSON.stringify(r.error)).toBeUndefined();
  return r.result as T;
}
/** Error de un método (falla si respondió bien). */
async function fails(method: McpBridgeRequest['method'], params: Record<string, unknown> = {}) {
  const r = await handleRequest(req(method, params));
  expect(r.error, 'se esperaba un error').toBeDefined();
  return r.error!;
}

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
  // Una sola pestaña, vacía, con el modo en vivo encendido y sin trabajo en curso.
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(doc(1), null);
  s().setPref('mcpLive', true);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  useProposals.setState({ open: [] });
  useMcpLive.setState({ running: false, error: null, configured: false });
});

afterEach(() => {
  s().setPref('mcpLive', false);
  vi.restoreAllMocks();
});

describe('revisión por pestaña', () => {
  it('sube con cada edición, deshacer, rehacer, salto del historial y apertura; no con los cambios silenciosos', () => {
    const r0 = s().revision;
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    expect(s().revision).toBe(r0 + 1);
    s().undo();
    expect(s().revision).toBe(r0 + 2);
    s().redo();
    expect(s().revision).toBe(r0 + 3);
    s().jumpTo(0);
    expect(s().revision).toBe(r0 + 4);
    s().patchSilently((d) => ({ ...d }));
    expect(s().revision).toBe(r0 + 4);
    s().replaceDocument(doc(2), null);
    expect(s().revision).toBe(r0 + 5);
    // Un cambio que no cambia nada no cuenta.
    s().applyDocChange('history.add', (d) => d);
    expect(s().revision).toBe(r0 + 5);
  });

  it('cada pestaña lleva la suya al cambiar de una a otra', () => {
    const a = s().activeTabId;
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    const revA = s().revision;
    const b = s().openInTab(doc(2), '/p/b.tlaku');
    expect(b).not.toBe(a);
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    s().moveObjects([s().doc.objects[0]!.id], 5, 0, 'otra-clave');
    const revB = s().revision;
    s().activateTab(a);
    expect(s().revision).toBe(revA);
    s().activateTab(b);
    expect(s().revision).toBe(revB);
  });
});

describe('status y get_document', () => {
  it('lista las pestañas con su revisión, ruta, cuál está activa y cuál tiene el trabajo', async () => {
    const a = s().activeTabId;
    const b = s().openInTab(doc(2), '/p/placa.tlaku');
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: a, name: 'x', path: null, preview: null } });
    const st = await ok<{ live_enabled: boolean; tabs: { tab_id: string; name: string; path: string | null; revision: number; active: boolean; job_running: boolean }[] }>('status');
    expect(st.live_enabled).toBe(true);
    expect(st.tabs.map((x) => x.tab_id)).toEqual([a, b]);
    const [ta, tb] = st.tabs as [(typeof st.tabs)[number], (typeof st.tabs)[number]];
    expect(tb).toMatchObject({ name: 'placa.tlaku', path: '/p/placa.tlaku', active: true, job_running: false });
    expect(ta).toMatchObject({ path: null, active: false, job_running: true });
    expect(ta.revision).toBe(s().tabs.find((e) => e.id === a)!.data!.revision);
    expect(tb.revision).toBe(s().revision);
  });

  it('get_document da el documento de la activa o de la pestaña pedida, con su revisión', async () => {
    const a = s().activeTabId;
    const docA = s().doc;
    s().openInTab(doc(3), '/p/b.tlaku');
    const cur = await ok<{ tab_id: string; revision: number; path: string; document: Document }>('get_document');
    expect(cur.path).toBe('/p/b.tlaku');
    expect(cur.document).toBe(s().doc);
    const other = await ok<{ tab_id: string; revision: number; document: Document }>('get_document', { tab_id: a });
    expect(other.tab_id).toBe(a);
    expect(other.document).toBe(docA);
    expect((await fails('get_document', { tab_id: 'no-existe' })).code).toBe('not_found');
  });

  it('con el interruptor apagado todo da live_disabled', async () => {
    s().setPref('mcpLive', false);
    for (const m of ['status', 'get_document', 'apply_document', 'open_path'] as const) {
      expect((await fails(m, {})).code, m).toBe('live_disabled');
    }
  });
});

describe('apply_document', () => {
  const apply = (extra: Record<string, unknown>) =>
    handleRequest(req('apply_document', { tab_id: s().activeTabId, base_revision: s().revision, label: 'dos piezas', document: doc(3), ...extra }));

  it('aplica el lote como UNA entrada «Agente: …» y un deshacer lo quita entero', async () => {
    const before = s().doc;
    const base = s().revision;
    const r = await apply({});
    expect(r.error).toBeUndefined();
    expect(r.result).toEqual({ revision: base + 1 });
    expect(s().doc.objects).toHaveLength(3);
    expect(s().past).toHaveLength(1);
    expect(s().past[0]).toMatchObject({ label: 'history.agent', params: { label: 'dos piezas' } });
    expect(s().dirty).toBe(true);
    // El historial lo muestra con el texto del agente, en cada idioma.
    const row = buildTimeline(s().past, s().future)[1]!;
    expect(t(row.label, row.params)).toBe('Agente: dos piezas');
    setLanguage('en');
    expect(t(row.label, row.params)).toBe('Agent: dos piezas');
    setLanguage('es');
    // Un solo deshacer vuelve al estado de antes.
    s().undo();
    expect(s().doc).toBe(before);
    expect(s().revision).toBe(base + 2);
  });

  it('avisa al usuario, discretamente, de lo que hizo el agente', async () => {
    await apply({ label: 'agregué un círculo' });
    const last = s().notices.at(-1)!;
    expect(last.level).toBe('info');
    expect(last.text).toContain('agregué un círculo');
    expect(last.text).toContain('Deshacer');
  });

  it('conflicto si el usuario cambió algo desde que el agente leyó, con la revisión actual', async () => {
    const stale = s().revision;
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    const r = await apply({ base_revision: stale });
    expect(r.error?.code).toBe('conflict');
    expect(r.error?.data).toEqual({ current_revision: s().revision });
    expect(s().past).toHaveLength(1); // solo el movimiento del usuario
    // Releyendo, el siguiente intento entra.
    expect((await apply({})).error).toBeUndefined();
  });

  it('un deshacer del usuario también cuenta como cambio', async () => {
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    const read = s().revision;
    s().undo();
    expect((await apply({ base_revision: read })).error?.code).toBe('conflict');
  });

  it('se rechaza en la pestaña de donde salió el trabajo en curso, pero no en otra', async () => {
    const a = s().activeTabId;
    const b = s().openInTab(doc(2), '/p/b.tlaku');
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: a, name: 'x', path: null, preview: null } });
    const blocked = await apply({ tab_id: a, base_revision: s().tabs.find((e) => e.id === a)!.data!.revision });
    expect(blocked.error?.code).toBe('job_running');
    expect(s().tabs.find((e) => e.id === a)!.data!.doc.objects).toHaveLength(1);
    expect((await apply({ tab_id: b })).error).toBeUndefined();
    // Pausado también cuenta como en curso; terminado, ya no.
    useStore.setState({ jobState: 'paused' });
    expect((await apply({ tab_id: a, base_revision: s().tabs.find((e) => e.id === a)!.data!.revision })).error?.code).toBe('job_running');
    useStore.setState({ jobState: 'finished' });
    expect((await apply({ tab_id: a, base_revision: s().tabs.find((e) => e.id === a)!.data!.revision })).error).toBeUndefined();
  });

  it('aplica en una pestaña de fondo sin cambiar la activa ni su historial', async () => {
    const a = s().activeTabId;
    const b = s().openInTab(doc(2), '/p/b.tlaku');
    const revA = s().tabs.find((e) => e.id === a)!.data!.revision;
    const r = await apply({ tab_id: a, base_revision: revA, label: 'fondo' });
    expect(r.result).toEqual({ revision: revA + 1 });
    expect(s().activeTabId).toBe(b);
    expect(s().past).toHaveLength(0);
    const tabA = s().tabs.find((e) => e.id === a)!.data!;
    expect(tabA.doc.objects).toHaveLength(3);
    expect(tabA.past[0]).toMatchObject({ label: 'history.agent', params: { label: 'fondo' } });
  });

  it('pestaña inexistente, documento que no es un diseño y lote sin cambios', async () => {
    expect((await apply({ tab_id: 'nada' })).error?.code).toBe('not_found');
    expect((await apply({ document: { version: 2 } })).error?.code).toBe('invalid');
    const same = await apply({ document: s().doc });
    expect(same.error).toBeUndefined();
    expect(s().past).toHaveLength(0);
    expect(same.result).toEqual({ revision: s().revision });
  });

  it('una etiqueta vacía usa un texto por omisión', async () => {
    await apply({ label: '   ' });
    expect(s().past[0]!.params).toEqual({ label: 'cambios' });
  });

  it('nunca toca la máquina ni el trabajo', async () => {
    const connect = vi.spyOn(api, 'connect');
    const start = vi.spyOn(api, 'startJob');
    await apply({});
    await ok('status');
    expect(connect).not.toHaveBeenCalled();
    expect(start).not.toHaveBeenCalled();
  });
});

describe('open_path', () => {
  it('abre un .tlaku en pestaña nueva con el flujo normal y devuelve su pestaña', async () => {
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    const before = s().tabs.length;
    const r = await ok<{ tab_id: string }>('open_path', { path: '/p/nuevo.tlaku' });
    expect(s().tabs).toHaveLength(before + 1);
    expect(r.tab_id).toBe(s().activeTabId);
    expect(s().filePath).toBe('/p/nuevo.tlaku');
  });

  it('un diseño importable va a una pestaña nueva; si no entra nada, no deja una pestaña vacía', async () => {
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    const before = s().tabs.length;
    await ok('open_path', { path: '/p/figura.svg' });
    expect(s().tabs).toHaveLength(before + 1);
    expect(s().doc.objects.length).toBeGreaterThan(0);
    vi.spyOn(api, 'importFile').mockResolvedValue({ objects: [], new_layers: [], warnings: [] });
    const n = s().tabs.length;
    const err = await fails('open_path', { path: '/p/vacio.svg' });
    expect(err.code).toBe('invalid');
    expect(s().tabs).toHaveLength(n);
  });

  it('archivo inexistente es not_found; formato desconocido, invalid', async () => {
    expect((await fails('open_path', { path: '/p/no-existe.svg' })).code).toBe('not_found');
    expect((await fails('open_path', { path: '/p/cosa.xyz' })).code).toBe('invalid');
    expect((await fails('open_path', {})).code).toBe('bad_request');
  });
});

describe('el motor y las respuestas', () => {
  it('answerRequest devuelve la respuesta con el número de la petición', async () => {
    const sent: unknown[] = [];
    await answerRequest({ req: 77, method: 'status', params: {} }, async (a) => (sent.push(a), true));
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ req: 77, reply: { result: { live_enabled: true } } });
  });

  it('un método que el puente no debería reenviar se rechaza', async () => {
    const e = await handleRequest({ req: 1, method: 'start_job' as never, params: {} });
    expect(e.error?.code).toBe('bad_request');
  });

  it('el interruptor enciende y apaga el puente, y se informa el estado real', async () => {
    s().setPref('mcpLive', false);
    const stop = startMcpLive();
    await vi.waitFor(() => expect(api.mcpBridge.enabled).toBe(false));
    s().setPref('mcpLive', true);
    await vi.waitFor(() => expect(api.mcpBridge.enabled).toBe(true));
    expect(useMcpLive.getState()).toMatchObject({ running: true, error: null });
    const calls = api.mcpBridge.configures;
    s().setPref('remoteIp', null); // otra preferencia: no vuelve a configurar
    expect(api.mcpBridge.configures).toBe(calls);
    s().setPref('mcpLive', false);
    await vi.waitFor(() => expect(api.mcpBridge.enabled).toBe(false));
    stop();
  });

  it('si el puente no pudo arrancar, la interfaz guarda el motivo', async () => {
    api.mcpBridge.failWith = 'otra instancia de Tlaku ya tiene abierto el puente';
    await applyMcpLive(true);
    expect(useMcpLive.getState()).toMatchObject({ running: false, error: 'otra instancia de Tlaku ya tiene abierto el puente' });
  });

  it('atiende las peticiones que llegan por el evento mcp://request', async () => {
    // El mock no emite este evento por sí solo: se captura el manejador que registra el arranque.
    const handlers: ((r: McpBridgeRequest) => void)[] = [];
    vi.spyOn(api, 'on').mockImplementation(async (event, h) => {
      if (event === 'mcp://request') handlers.push(h as never);
      return () => undefined;
    });
    const stop2 = startMcpLive();
    await vi.waitFor(() => expect(handlers).toHaveLength(1));
    handlers[0]!({ req: 5, method: 'status', params: {} });
    await vi.waitFor(() => expect(api.mcpBridge.replies).toHaveLength(1));
    expect(api.mcpBridge.replies[0]).toMatchObject({ req: 5, reply: { result: { live_enabled: true } } });
    stop2();
  });
});

describe('preferencia mcpLive', () => {
  it('viene apagada de fábrica y un paquete .tlakuprefs ajeno nunca la enciende', () => {
    expect(DEFAULT_PREFS.mcpLive).toBe(false);
    const bundle = JSON.parse(JSON.stringify(buildBundle({ ...DEFAULT_PREFS, mcpLive: true }, {})));
    expect(bundle.prefs.mcpLive).toBe(true);
    const change = applyBundle(bundle, { prefs: DEFAULT_PREFS, shortcuts: {} }, new Set());
    expect(change.prefs.mcpLive).toBe(false);
  });
});

describe('propose_document (modo propuesta)', () => {
  const propose = (extra: Record<string, unknown> = {}) =>
    handleRequest(req('propose_document', { tab_id: s().activeTabId, base_revision: s().revision, label: 'un corazón', document: doc(3), timeout_s: 120, ...extra }));
  const open = () => useProposals.getState().open;
  /** Lanza una propuesta y espera a que quede abierta (la respuesta llega cuando el usuario decide). */
  async function begin(extra: Record<string, unknown> = {}) {
    const answer = propose(extra);
    await vi.waitFor(() => expect(open()).toHaveLength(1));
    return answer;
  }

  it('no toca el diseño ni el historial mientras espera, y no responde hasta que el usuario decide', async () => {
    const before = s().doc;
    const revision = s().revision;
    let done = false;
    const answer = begin().then((r) => ((done = true), r));
    await vi.waitFor(() => expect(open()).toHaveLength(1));
    await Promise.resolve();
    expect(done).toBe(false);
    expect(s().doc).toBe(before);
    expect(s().revision).toBe(revision);
    expect(s().past).toHaveLength(0);
    expect(open()[0]).toMatchObject({ tabId: s().activeTabId, label: 'un corazón', baseRevision: revision });
    decideProposal(open()[0]!.id, 'discarded');
    await answer;
  });

  it('Aplicar = una sola entrada «Agente: …» como apply_document, y el agente recibe applied con la revisión', async () => {
    const base = s().revision;
    const answer = begin();
    decideProposal(open()[0]!.id, 'applied');
    const r = await answer;
    expect(r.error).toBeUndefined();
    expect(r.result).toEqual({ decision: 'applied', revision: base + 1 });
    expect(s().doc.objects).toHaveLength(3);
    expect(s().past).toHaveLength(1);
    expect(s().past[0]).toMatchObject({ label: 'history.agent', params: { label: 'un corazón' } });
    expect(open()).toHaveLength(0);
    s().undo();
    expect(s().doc.objects).toHaveLength(1);
  });

  it('Descartar no cambia nada y el agente recibe discarded', async () => {
    const before = s().doc;
    const answer = begin();
    decideProposal(open()[0]!.id, 'discarded');
    expect((await answer).result).toEqual({ decision: 'discarded' });
    expect(s().doc).toBe(before);
    expect(s().past).toHaveLength(0);
    expect(open()).toHaveLength(0);
  });

  it('caduca por tiempo con el plazo pedido y el agente recibe expired', async () => {
    vi.useFakeTimers();
    try {
      const answer = propose({ timeout_s: 30 });
      expect(open()).toHaveLength(1);
      await vi.advanceTimersByTimeAsync(29_000);
      expect(open()).toHaveLength(1);
      await vi.advanceTimersByTimeAsync(1_500);
      expect((await answer).result).toEqual({ decision: 'expired' });
      expect(open()).toHaveLength(0);
      expect(s().notices.at(-1)!.text).toContain('sin respuesta');
      expect(s().past).toHaveLength(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('caduca si el usuario cambia el diseño mientras decide, y no se aplica', async () => {
    const stop = startMcpLive();
    try {
      const answer = begin();
      s().moveObjects([s().doc.objects[0]!.id], 5, 0);
      expect((await answer).result).toEqual({ decision: 'expired' });
      expect(open()).toHaveLength(0);
      expect(s().notices.at(-1)!.text).toContain('el diseño cambió');
      expect(s().doc.objects).toHaveLength(1);
    } finally {
      stop();
    }
  });

  it('caduca si se cierra la pestaña de la propuesta', async () => {
    const stop = startMcpLive();
    try {
      const first = s().activeTabId;
      const other = s().openInTab(doc(2), '/p/otra.tlaku');
      expect(other).not.toBe(first);
      const rev = (await ok<{ tabs: { tab_id: string; revision: number }[] }>('status')).tabs.find((x) => x.tab_id === first)!.revision;
      const answer = handleRequest(req('propose_document', { tab_id: first, base_revision: rev, label: 'x', document: doc(3) }));
      await vi.waitFor(() => expect(open()).toHaveLength(1));
      s().removeTab(first);
      expect((await answer).result).toEqual({ decision: 'expired' });
    } finally {
      stop();
    }
  });

  it('mientras hay una propuesta abierta en la pestaña, apply_document da conflict; después ya funciona', async () => {
    const answer = begin();
    const r = await handleRequest(req('apply_document', { tab_id: s().activeTabId, base_revision: s().revision, label: 'otro', document: doc(2) }));
    expect(r.error).toMatchObject({ code: 'conflict', data: { proposal_open: true } });
    expect(r.error!.message).toContain('proposal');
    expect(s().doc.objects).toHaveLength(1);
    decideProposal(open()[0]!.id, 'discarded');
    await answer;
    const ok2 = await handleRequest(req('apply_document', { tab_id: s().activeTabId, base_revision: s().revision, label: 'otro', document: doc(2) }));
    expect(ok2.error).toBeUndefined();
  });

  it('conflicto por revisión vieja, trabajo en curso, pestaña inexistente, documento malo y propuesta repetida', async () => {
    const stale = s().revision;
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    expect((await propose({ base_revision: stale })).error).toMatchObject({ code: 'conflict', data: { current_revision: s().revision } });
    expect((await propose({ tab_id: 'no-existe' })).error?.code).toBe('not_found');
    expect((await propose({ document: { nope: true } })).error?.code).toBe('invalid');
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: s().activeTabId } as never });
    expect((await propose()).error?.code).toBe('job_running');
    useStore.setState({ jobState: 'idle', jobOrigin: null });
    expect(open()).toHaveLength(0);
    const answer = begin();
    expect((await propose()).error).toMatchObject({ code: 'conflict' });
    decideProposal(open()[0]!.id, 'discarded');
    await answer;
  });

  it('si al aplicar hay un trabajo en curso, el agente recibe job_running y no se cambia nada', async () => {
    const answer = begin();
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: s().activeTabId } as never });
    decideProposal(open()[0]!.id, 'applied');
    expect((await answer).error?.code).toBe('job_running');
    expect(s().doc.objects).toHaveLength(1);
    expect(open()).toHaveLength(0);
  });

  it('apagar la conexión en vivo cierra la propuesta con un error claro', async () => {
    const stop = startMcpLive();
    try {
      const answer = begin();
      s().setPref('mcpLive', false);
      expect((await answer).error?.code).toBe('live_disabled');
      expect(open()).toHaveLength(0);
    } finally {
      stop();
    }
  });

  it('una propuesta abierta no frena a las demás peticiones del puente', async () => {
    const handlers: ((r: McpBridgeRequest) => void)[] = [];
    vi.spyOn(api, 'on').mockImplementation(async (event, h) => {
      if (event === 'mcp://request') handlers.push(h as never);
      return () => undefined;
    });
    const stop = startMcpLive();
    try {
      await vi.waitFor(() => expect(handlers).toHaveLength(1));
      handlers[0]!({ req: 10, method: 'propose_document', params: { tab_id: s().activeTabId, base_revision: s().revision, label: 'x', document: doc(2), timeout_s: 120 } });
      await vi.waitFor(() => expect(open()).toHaveLength(1));
      handlers[0]!({ req: 11, method: 'status', params: {} });
      await vi.waitFor(() => expect(api.mcpBridge.replies.map((r) => r.req)).toEqual([11]));
      decideProposal(open()[0]!.id, 'discarded');
      await vi.waitFor(() => expect(api.mcpBridge.replies.map((r) => r.req)).toEqual([11, 10]));
      expect(api.mcpBridge.replies[1]!.reply).toEqual({ result: { decision: 'discarded' } });
    } finally {
      stop();
    }
  });
  describe('decide_proposal (decidir desde el chat)', () => {
    const expireStale = expireStaleProposals;
    const decide = (decision: unknown, tab: unknown = s().activeTabId) => handleRequest(req('decide_proposal', { tab_id: tab, decision }));

    it('apply aplica la propuesta abierta: un solo paso de deshacer, revisión en la respuesta, y la propose_document pendiente responde igual', async () => {
      const base = s().revision;
      const answer = begin();
      const r = await decide('apply');
      expect(r.error).toBeUndefined();
      expect(r.result).toEqual({ decision: 'applied', revision: base + 1 });
      expect((await answer).result).toEqual({ decision: 'applied', revision: base + 1 });
      expect(s().doc.objects).toHaveLength(3);
      expect(s().past).toHaveLength(1);
      expect(s().past[0]).toMatchObject({ label: 'history.agent', params: { label: 'un corazón' } });
      expect(s().revision).toBe(base + 1);
      expect(open()).toHaveLength(0);
      s().undo();
      expect(s().doc.objects).toHaveLength(1);
    });

    it('discard no cambia nada y la propose_document pendiente responde discarded', async () => {
      const before = s().doc;
      const revision = s().revision;
      const answer = begin();
      const r = await decide('discard');
      expect(r.result).toEqual({ decision: 'discarded' });
      expect((await answer).result).toEqual({ decision: 'discarded' });
      expect(s().doc).toBe(before);
      expect(s().revision).toBe(revision);
      expect(s().past).toHaveLength(0);
      expect(open()).toHaveLength(0);
    });

    it('sin propuesta abierta da no_proposal (y también una vez ya decidida)', async () => {
      expect((await decide('apply')).error?.code).toBe('no_proposal');
      const answer = begin();
      expect((await decide('apply', 'otra-pestana')).error?.code).toBe('no_proposal');
      expect((await decide('discard')).error).toBeUndefined();
      await answer;
      expect((await decide('discard')).error?.code).toBe('no_proposal');
    });

    it('con un trabajo en curso, apply da busy y la propuesta sigue abierta; discard sí funciona', async () => {
      const answer = begin();
      useStore.setState({ jobState: 'running', jobOrigin: { tabId: s().activeTabId } as never });
      expect((await decide('apply')).error?.code).toBe('busy');
      expect(open()).toHaveLength(1);
      expect(s().doc.objects).toHaveLength(1);
      expect((await decide('discard')).result).toEqual({ decision: 'discarded' });
      expect((await answer).result).toEqual({ decision: 'discarded' });
    });

    it('si ya caducó porque el usuario editó, da no_proposal; si cambia durante aplicar, conflict y la propuesta recibe expired', async () => {
      const answer = begin();
      s().moveObjects([s().doc.objects[0]!.id], 5, 0);
      expireStale();
      expect((await answer).result).toEqual({ decision: 'expired' });
      expect((await decide('apply')).error?.code).toBe('no_proposal');

      // Caso de carrera: el diseño cambia sin que la caducidad automática haya corrido todavía.
      const answer2 = begin();
      s().moveObjects([s().doc.objects[0]!.id], 5, 0);
      const r = await decide('apply');
      expect(r.error).toMatchObject({ code: 'conflict', data: { current_revision: s().revision } });
      expect((await answer2).result).toEqual({ decision: 'expired' });
      expect(s().doc.objects).toHaveLength(1);
      expect(open()).toHaveLength(0);
    });

    it('valida los campos: sin tab_id o con una decisión que no es apply/discard da bad_request y no toca la propuesta', async () => {
      const answer = begin();
      expect((await decide('apply', null)).error?.code).toBe('bad_request');
      expect((await decide('applied')).error?.code).toBe('bad_request');
      expect((await decide(undefined)).error?.code).toBe('bad_request');
      expect(open()).toHaveLength(1);
      await decide('discard');
      await answer;
    });

    it('con la conexión en vivo apagada da live_disabled', async () => {
      s().setPref('mcpLive', false);
      expect((await decide('apply')).error?.code).toBe('live_disabled');
    });

    it('se atiende fuera de la cola: llega mientras la propose_document espera y las dos responden por separado', async () => {
      const handlers: ((r: McpBridgeRequest) => void)[] = [];
      vi.spyOn(api, 'on').mockImplementation(async (event, h) => {
        if (event === 'mcp://request') handlers.push(h as never);
        return () => undefined;
      });
      const stop = startMcpLive();
      try {
        await vi.waitFor(() => expect(handlers).toHaveLength(1));
        const base = s().revision;
        handlers[0]!({ req: 20, method: 'propose_document', params: { tab_id: s().activeTabId, base_revision: base, label: 'x', document: doc(2), timeout_s: 120 } });
        await vi.waitFor(() => expect(open()).toHaveLength(1));
        handlers[0]!({ req: 21, method: 'decide_proposal', params: { tab_id: s().activeTabId, decision: 'apply' } });
        await vi.waitFor(() => expect(api.mcpBridge.replies).toHaveLength(2));
        const byReq = Object.fromEntries(api.mcpBridge.replies.map((r) => [r.req, r.reply]));
        expect(byReq[21]).toEqual({ result: { decision: 'applied', revision: base + 1 } });
        expect(byReq[20]).toEqual({ result: { decision: 'applied', revision: base + 1 } });
        expect(s().doc.objects).toHaveLength(2);
      } finally {
        stop();
      }
    });
  });
});
