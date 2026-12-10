import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { DesignRequest, Document } from '@/api/types';
import { buildTimeline } from '@/features/history/timeline';
import { setLanguage, t } from '@/i18n';
import { selectActiveDevice, useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { answerDesignRequest, handleDesignRequest, notifyIfChanged, resetDeskSync, startDeskSync } from './deskSync';
import { restoreDiskPaths } from './diskPaths';

const s = () => useStore.getState();
let api: MockApi;

/** El documento del escritorio: tres formas y una imagen enlazada por ruta, más una fuente de datos. */
function desk(): Document {
  const objects = sampleObjects();
  return {
    ...emptyDocument(),
    objects,
    layers: sampleLayers(),
    variable_text: {
      ...emptyDocument().variable_text!,
      csv_path: '/Users/yo/datos.csv',
      sources: [{ name: 'main', path: '/Users/yo/datos.csv', on_short: 'repeat' }],
    },
  };
}

/** Lo que vio la tablet: el mismo documento sin ninguna ruta (así lo manda el servidor). */
function seenByTablet(d: Document): Document {
  return {
    ...d,
    objects: d.objects.map((o) => (o.kind.type === 'image' ? { ...o, kind: { ...o.kind, source_path: '' } } : o)),
    variable_text: { ...d.variable_text!, csv_path: null, sources: d.variable_text!.sources.map((x) => ({ ...x, path: '' })) },
  };
}

let nextReq = 0;
const get = (params: Record<string, unknown> = {}): DesignRequest => ({ req: ++nextReq, method: 'get_document', params });
const apply = (params: Record<string, unknown>): DesignRequest => ({ req: ++nextReq, method: 'tablet_apply_document', params });

async function load() {
  const r = await handleDesignRequest(get());
  expect(r.error, JSON.stringify(r.error)).toBeUndefined();
  return r.result as { tab_id: string; revision: number; document: Document; device: { id: string; bed: [number, number] } };
}

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(desk(), null);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  resetDeskSync();
});

afterEach(() => vi.restoreAllMocks());

describe('get_document para la tablet', () => {
  it('da la pestaña activa con su revisión y la cama de la máquina, sin puertos ni direcciones', async () => {
    const r = await load();
    expect(r.tab_id).toBe(s().activeTabId);
    expect(r.revision).toBe(s().revision);
    expect(r.document).toBe(s().doc);
    expect(r.device.bed).toHaveLength(2);
    // Solo lo necesario para dibujar la cama.
    expect(Object.keys(r.device).sort()).toEqual(['bed', 'id', 'name', 'origin']);
  });

  it('una pestaña que no existe es not_found', async () => {
    const r = await handleDesignRequest(get({ tab_id: 'no-existe' }));
    expect(r.error?.code).toBe('not_found');
  });
});

describe('get_device para la tablet', () => {
  it('da el perfil activo completo (el servidor le quita la conexión) y no cambia nada', async () => {
    const before = s().doc;
    const rev = s().revision;
    const r = await handleDesignRequest({ req: ++nextReq, method: 'get_device', params: {} });
    expect(r.error).toBeUndefined();
    const device = (r.result as { device: { id: string; bed: [number, number]; connection: unknown } }).device;
    expect(device.id).toBe(selectActiveDevice(s()).id);
    expect(device.bed).toHaveLength(2);
    expect(device.connection).toBeDefined();
    expect(s().doc).toBe(before);
    expect(s().revision).toBe(rev);
  });
});

describe('tablet_apply_document', () => {
  it('aplica el cambio como UNA entrada «Tablet: …», con las rutas del disco devueltas, y un deshacer lo quita', async () => {
    const before = s().doc;
    const r0 = await load();
    const edited = seenByTablet(s().doc);
    edited.objects = edited.objects.slice(0, 2).concat(edited.objects.slice(3)); // quita la tercera forma
    const base = s().revision;
    const reply = await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: base, label: 'Dibujo a mano', document: edited }));
    expect(reply.error, JSON.stringify(reply.error)).toBeUndefined();
    expect(reply.result).toEqual({ revision: base + 1 });
    expect(s().past).toHaveLength(1);
    expect(s().past[0]).toMatchObject({ label: 'history.tablet', params: { label: 'Dibujo a mano' } });
    // La imagen conserva su archivo y la fuente de datos su ruta: la tablet nunca las vio ni las tocó.
    const image = s().doc.objects.find((o) => o.kind.type === 'image')!;
    expect(image.kind.type === 'image' && image.kind.source_path).toBe('ejemplos/retrato.png');
    expect(s().doc.variable_text!.sources[0]!.path).toBe('/Users/yo/datos.csv');
    expect(s().doc.variable_text!.csv_path).toBe('/Users/yo/datos.csv');
    // El historial lo muestra en cada idioma y un solo Deshacer lo quita entero.
    const row = buildTimeline(s().past, s().future)[1]!;
    expect(t(row.label, row.params)).toBe('Tablet: Dibujo a mano');
    setLanguage('en');
    expect(t(row.label, row.params)).toBe('From tablet: Dibujo a mano');
    setLanguage('es');
    s().undo();
    expect(s().doc).toBe(before);
    // Aviso discreto en la computadora.
    expect(s().notices.some((n) => n.text.includes('La tablet cambió'))).toBe(true);
  });

  it('con otra revisión base es un conflicto que dice cuál es la actual', async () => {
    const r0 = await load();
    s().moveObjects([s().doc.objects[0]!.id], 5, 0); // la PC editó mientras tanto
    const reply = await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: r0.revision, label: 'x', document: seenByTablet(s().doc) }));
    expect(reply.error).toMatchObject({ code: 'conflict', data: { current_revision: s().revision } });
  });

  it('si la pestaña es el origen de un trabajo en curso se rechaza', async () => {
    const r0 = await load();
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: r0.tab_id, name: 'x', path: null, preview: null } });
    const reply = await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: r0.revision, label: 'x', document: seenByTablet(s().doc) }));
    expect(reply.error?.code).toBe('job_running');
    expect(s().past).toHaveLength(0);
  });

  it('una imagen nueva (sin archivo en el documento) se rechaza: la tablet no enlaza archivos', async () => {
    const r0 = await load();
    const edited = seenByTablet(s().doc);
    const image = edited.objects.find((o) => o.kind.type === 'image')!;
    edited.objects.push({ ...image, id: 'copia-de-la-foto' });
    const reply = await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: r0.revision, label: 'x', document: edited }));
    expect(reply.error?.code).toBe('invalid');
    expect(reply.error?.message).toContain('copia-de-la-foto');
    expect(s().past).toHaveLength(0);
  });

  it('el documento sin cambios no crea entrada ni sube la revisión', async () => {
    const r0 = await load();
    const reply = await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: r0.revision, label: 'x', document: seenByTablet(s().doc) }));
    expect(reply.result).toEqual({ revision: r0.revision });
    expect(s().past).toHaveLength(0);
  });

  it('una etiqueta vacía toma la de fábrica y otro método se rechaza', async () => {
    const r0 = await load();
    const edited = seenByTablet(s().doc);
    edited.notes = 'hola';
    await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: r0.revision, label: '  ', document: edited }));
    expect(s().past[0]).toMatchObject({ params: { label: 'cambios' } });
    const bad = await handleDesignRequest({ req: 1, method: 'open_path', params: {} } as unknown as DesignRequest);
    expect(bad.error?.code).toBe('bad_request');
  });
});

describe('restoreDiskPaths', () => {
  it('devuelve cada ruta por id de objeto y por nombre de fuente, también con fuentes nuevas o quitadas', () => {
    const current = desk();
    current.variable_text!.sources.push({ name: 'precios', path: '/Users/yo/precios.csv', on_short: 'repeat' });
    const incoming = seenByTablet(current);
    // La tablet quitó la fuente principal y añadió una sin ruta.
    incoming.variable_text!.sources = [incoming.variable_text!.sources[1]!, { name: 'nueva', path: '', on_short: 'repeat' }];
    const out = restoreDiskPaths(current, incoming);
    expect(out.variable_text!.sources.map((x) => [x.name, x.path])).toEqual([
      ['precios', '/Users/yo/precios.csv'],
      ['nueva', ''],
    ]);
    // `csv_path` repite la fuente principal.
    expect(out.variable_text!.csv_path).toBe('/Users/yo/precios.csv');
    // Sin fuentes no hay CSV principal.
    incoming.variable_text!.sources = [];
    expect(restoreDiskPaths(current, incoming).variable_text!.csv_path).toBeNull();
  });

  it('una imagen variable recupera su plantilla de ruta', () => {
    const current = desk();
    const img = current.objects.find((o) => o.kind.type === 'image')!;
    if (img.kind.type === 'image') img.kind.variable = { source: '/Users/yo/fotos/{csv:Logo}', fit: 'contain' };
    const out = restoreDiskPaths(current, seenByTablet(current));
    const back = out.objects.find((o) => o.id === img.id)!;
    expect(back.kind.type === 'image' && back.kind.variable?.source).toBe('/Users/yo/fotos/{csv:Logo}');
    expect(back.kind.type === 'image' && back.kind.source_path).toBe('ejemplos/retrato.png');
  });

  it('un documento sin texto variable no se inventa uno', () => {
    const current = desk();
    const incoming = seenByTablet(current);
    delete (incoming as { variable_text?: unknown }).variable_text;
    expect(restoreDiskPaths(current, incoming).variable_text).toBeUndefined();
  });
});

describe('avisar a la tablet cuando el documento cambia en la computadora', () => {
  const calls: { tab_id: string; revision: number }[] = [];
  const notify = (listening: boolean) => (a: { tab_id: string; revision: number }) => {
    calls.push(a);
    return Promise.resolve(listening);
  };
  beforeEach(() => (calls.length = 0));

  it('avisa de cada cambio de la pestaña cargada, y de ninguna otra', async () => {
    const r0 = await load();
    notifyIfChanged(s(), notify(true));
    expect(calls).toEqual([]); // nada cambió desde que se cargó
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    notifyIfChanged(s(), notify(true));
    expect(calls).toEqual([{ tab_id: r0.tab_id, revision: r0.revision + 1 }]);
    // El mismo estado no vuelve a avisar.
    notifyIfChanged(s(), notify(true));
    expect(calls).toHaveLength(1);
    s().undo();
    notifyIfChanged(s(), notify(true));
    expect(calls).toHaveLength(2);
  });

  it('no le avisa de lo que la propia tablet cambió', async () => {
    const unsubscribe = useStore.subscribe((st) => notifyIfChanged(st, notify(true)));
    const r0 = await load();
    const edited = seenByTablet(s().doc);
    edited.notes = 'desde la tablet';
    const reply = await handleDesignRequest(apply({ tab_id: r0.tab_id, base_revision: r0.revision, label: 'x', document: edited }));
    expect(reply.error).toBeUndefined();
    expect(calls).toEqual([]);
    // Pero un cambio hecho en la computadora después sí se avisa.
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    expect(calls).toEqual([{ tab_id: r0.tab_id, revision: r0.revision + 2 }]);
    unsubscribe();
  });

  it('si ninguna tablet escucha, deja de avisar hasta que una pida el documento otra vez', async () => {
    await load();
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    notifyIfChanged(s(), notify(false));
    await Promise.resolve();
    await Promise.resolve();
    s().moveObjects([s().doc.objects[0]!.id], 5, 0, 'otra');
    notifyIfChanged(s(), notify(true));
    expect(calls).toHaveLength(1);
    await load();
    s().moveObjects([s().doc.objects[0]!.id], 5, 0, 'otra-mas');
    notifyIfChanged(s(), notify(true));
    expect(calls).toHaveLength(2);
  });

  it('una pestaña cerrada deja de vigilarse', async () => {
    const first = s().activeTabId;
    await load();
    const other = s().openInTab(desk(), '/p/otra.tlaku');
    expect(other).not.toBe(first);
    s().removeTab(first);
    notifyIfChanged(s(), notify(true));
    expect(calls).toEqual([]);
  });
});

describe('arranque', () => {
  it('atiende design://request de una en una y contesta con designRemoteReply', async () => {
    const stop = startDeskSync();
    await Promise.resolve();
    await answerDesignRequest(get());
    expect(api.designRemote.replies).toHaveLength(1);
    expect(api.designRemote.replies[0]!.reply.result).toMatchObject({ revision: s().revision });
    await answerDesignRequest(apply({ tab_id: 'no-existe', base_revision: 0, label: 'x', document: desk() }));
    expect(api.designRemote.replies[1]!.reply.error?.code).toBe('not_found');
    stop();
  });

  it('avisa al motor con designRemoteDocumentChanged cuando el documento cargado cambia', async () => {
    const stop = startDeskSync();
    await load();
    s().moveObjects([s().doc.objects[0]!.id], 5, 0);
    await new Promise((r) => setTimeout(r, 5));
    expect(api.designRemote.changes).toEqual([{ tab_id: s().activeTabId, revision: s().revision }]);
    stop();
  });
});
