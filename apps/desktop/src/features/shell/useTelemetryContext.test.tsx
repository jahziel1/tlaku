// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act } from 'react';
import { createMockApi } from '@/api/mock';
import { setApi } from '@/api';
import { useStore } from '@/store';
import { cleanup, mount } from '@/test/dom';
import { useTelemetryContext } from './useTelemetryContext';

function Probe() {
  useTelemetryContext();
  return null;
}

afterEach(async () => {
  await cleanup();
  useStore.getState().setPref('language', 'es');
  useStore.getState().setPref('uiMode', 'ask');
});

describe('telemetría: contexto de la interfaz', () => {
  it('manda el idioma y el modo, y de nuevo solo cuando cambian', async () => {
    const calls: unknown[] = [];
    setApi({ ...createMockApi(), telemetrySetContext: (a) => (calls.push(a), Promise.resolve()) });
    useStore.getState().setPref('language', 'es');
    useStore.getState().setPref('uiMode', 'ask');
    await mount(<Probe />);
    expect(calls).toEqual([{ locale: 'es', ui: 'full' }]);
    await act(async () => useStore.getState().setPref('uiMode', 'simple'));
    await act(async () => useStore.getState().setPref('language', 'en'));
    expect(calls).toEqual([
      { locale: 'es', ui: 'full' },
      { locale: 'es', ui: 'simple' },
      { locale: 'en', ui: 'simple' },
    ]);
  });

  it('una falla del comando no llega a la interfaz', async () => {
    const unhandled = vi.fn();
    process.on('unhandledRejection', unhandled);
    setApi({ ...createMockApi(), telemetrySetContext: () => Promise.reject(new Error('no disponible')) });
    await mount(<Probe />);
    await new Promise((r) => setTimeout(r, 10));
    process.off('unhandledRejection', unhandled);
    expect(unhandled).not.toHaveBeenCalled();
  });
});
