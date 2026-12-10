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
import { handleRequest } from './handlers';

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
