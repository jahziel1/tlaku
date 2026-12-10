import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import type { Document } from '@/api/types';
import { useStore } from '@/store';
import { openExternalPaths, startExternalOpen } from './externalOpen';

const s = () => useStore.getState();
let api: MockApi;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument({ version: 2, objects: [], layers: [], device_id: null } as Document, null);
});
afterEach(() => vi.restoreAllMocks());

describe('archivos que llegan de fuera', () => {
  it('abre cada ruta una tras otra con el flujo normal', async () => {
    const open = vi.fn(async (_path: string) => true);
    await openExternalPaths(['/a.tlaku', '/b.svg'], open);
    expect(open.mock.calls).toEqual([['/a.tlaku'], ['/b.svg']]);
  });

  it('al arrancar recoge lo pendiente del motor y lo abre; después recibe lo nuevo por evento', async () => {
    const handlers: ((p: { paths: string[] }) => void)[] = [];
    vi.spyOn(api, 'on').mockImplementation(async (event, h) => {
      if (event === 'app://open-files') handlers.push(h as never);
      return () => undefined;
    });
    api.mcpBridge.launchFiles = ['/p/uno.tlaku'];
    const opened: string[] = [];
    const stop = startExternalOpen(async (p) => (opened.push(p), true));
    await vi.waitFor(() => expect(opened).toEqual(['/p/uno.tlaku']));
    expect(handlers).toHaveLength(1);
    handlers[0]!({ paths: ['/p/dos.tlaku', '/p/tres.svg'] });
    await vi.waitFor(() => expect(opened).toEqual(['/p/uno.tlaku', '/p/dos.tlaku', '/p/tres.svg']));
    // Lo pendiente se entrega una sola vez.
    expect(api.mcpBridge.launchFiles).toEqual([]);
    stop();
  });

  it('abrir un .tlaku llega a una pestaña (la activa si está vacía)', async () => {
    api.mcpBridge.launchFiles = ['/p/hola.tlaku'];
    const stop = startExternalOpen();
    await vi.waitFor(() => expect(s().filePath).toBe('/p/hola.tlaku'));
    expect(s().tabs).toHaveLength(1);
    stop();
  });
});
