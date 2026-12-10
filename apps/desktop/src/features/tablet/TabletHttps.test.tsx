// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import '@/commands';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { cleanup, click, mount } from '@/test/dom';
import { TabletEditorView } from './TabletEditor';
import type { SyncView } from './sync';

/** El editor de la tablet con y sin HTTPS: Wake Lock y cámara en vivo se abren solo con contexto seguro. */
const view: SyncView = { status: 'ready', name: 'plano.tlaku', tabId: 't1', revision: 1, unsent: false, error: null, gaveUp: false };
const props = { canUndo: false, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onRetry: () => undefined };
const tick = () => new Promise((r) => setTimeout(r, 0));

const secure = (v: boolean) => Object.defineProperty(window, 'isSecureContext', { configurable: true, value: v });
const setNav = (key: string, value: unknown) => Object.defineProperty(navigator, key, { configurable: true, value });

beforeEach(() => {
  // jsdom no implementa `play()` y avisa por consola.
  HTMLMediaElement.prototype.play = vi.fn(async () => undefined);
  setApi(createMockApi({ latencyMs: 0 }), 'remote');
  setLanguage('es');
  useStore.getState().replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
});
afterEach(async () => {
  await cleanup();
  Reflect.deleteProperty(navigator, 'wakeLock');
  Reflect.deleteProperty(navigator, 'mediaDevices');
  Reflect.deleteProperty(window, 'isSecureContext');
});

function wakeLock() {
  const release = vi.fn(async () => undefined);
  const request = vi.fn(async () => ({ released: false, release }));
  setNav('wakeLock', { request });
  return { request, release };
}

describe('editor de la tablet con HTTPS', () => {
  it('Wake Lock: se pide al abrir el editor y se suelta al salir', async () => {
    secure(true);
    const w = wakeLock();
    const m = await mount(<TabletEditorView {...props} view={view} />);
    await tick();
    expect(w.request).toHaveBeenCalledWith('screen');
    await m.unmount();
    expect(w.release).toHaveBeenCalledOnce();
  });

  it('Wake Lock: en contexto inseguro no se pide', async () => {
    secure(false);
    const w = wakeLock();
    await mount(<TabletEditorView {...props} view={view} />);
    await tick();
    expect(w.request).not.toHaveBeenCalled();
  });

  it('Wake Lock: no se pide mientras el documento no cargó', async () => {
    secure(true);
    const w = wakeLock();
    await mount(<TabletEditorView {...props} view={{ ...view, tabId: null }} />);
    await tick();
    expect(w.request).not.toHaveBeenCalled();
  });

  it('«Calcar una foto» con cámara en vivo no abre el selector de archivos', async () => {
    secure(true);
    setNav('mediaDevices', { getUserMedia: vi.fn(() => new Promise(() => undefined)) });
    await mount(<TabletEditorView {...props} view={view} />);
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
    const clicked = vi.fn();
    input.addEventListener('click', clicked);
    await click(document.querySelector<HTMLElement>('[aria-label="Calcar una foto"]')!);
    expect(clicked).not.toHaveBeenCalled();
    expect(document.querySelector('video')).not.toBeNull();
  });

  it('«Calcar una foto» en HTTP abre el selector con cámara, como siempre', async () => {
    secure(false);
    await mount(<TabletEditorView {...props} view={view} />);
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
    const clicked = vi.fn();
    input.addEventListener('click', clicked);
    await click(document.querySelector<HTMLElement>('[aria-label="Calcar una foto"]')!);
    expect(clicked).toHaveBeenCalledOnce();
    expect(document.querySelector('video')).toBeNull();
  });
});
