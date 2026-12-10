// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import '@/commands';
import { CanvasView } from '@/features/canvas';
import { rectObj } from '@/features/canvas/testUtil';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { cleanup, mount } from '@/test/dom';

beforeEach(() => {
  // jsdom no trae ResizeObserver; el lienzo solo lo usa para medirse.
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  setLanguage('es');
  useStore.getState().replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
  useStore.getState().setTool('select');
});
afterEach(async () => {
  await cleanup();
  vi.unstubAllGlobals();
});

const body = () => document.body.textContent ?? '';

describe('el lienzo en la tablet', () => {
  it('con el estado vacío no ofrece «Importar» y propone dibujar o calcar', async () => {
    setApi(createMockApi({ latencyMs: 0 }), 'remote');
    await mount(<CanvasView />);
    expect(document.querySelector('.canvas-empty')).not.toBeNull();
    expect(body()).not.toContain('Importar');
    expect(document.querySelector('.canvas-empty button')).toBeNull();
    expect(body()).toContain('calca una foto');
  });

  it('sin la barra numérica de escritorio ni la barra de producción («Iniciar la selección»)', async () => {
    setApi(createMockApi({ latencyMs: 0 }), 'remote');
    const s = useStore.getState();
    s.addObjects([rectObj('r', 0, 0, 10, 10)]);
    s.select(['r']);
    await mount(<CanvasView />);
    expect(document.querySelector('.numeric-bar')).toBeNull();
    expect(document.querySelector('.qbar')).toBeNull();
    expect(body()).not.toContain('Iniciar la selección');
  });

  it('en el escritorio (modo mock/tauri) todo sigue como siempre', async () => {
    setApi(createMockApi({ latencyMs: 0 }), 'mock');
    const s = useStore.getState();
    s.addObjects([rectObj('r', 0, 0, 10, 10)]);
    s.select(['r']);
    await mount(<CanvasView />);
    expect(document.querySelector('.numeric-bar')).not.toBeNull();
    expect(document.querySelector('.qbar')).not.toBeNull();
    expect(body()).toContain('Iniciar la selección');
  });
});
