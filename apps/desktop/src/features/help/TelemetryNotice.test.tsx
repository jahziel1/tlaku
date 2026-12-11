// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { exampleTelemetryPreview } from '@/api/mock/telemetry';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { useHelpUi } from './helpStore';
import { TelemetryNotice } from './TelemetryNotice';

/** Un API simulado cuya compilación manda (`enabled`) o no. */
function useApi(enabled: boolean) {
  const preview = vi.fn(() => Promise.resolve({ ...exampleTelemetryPreview(), enabled }));
  setApi({ ...createMockApi({ latencyMs: 0 }), telemetryPreview: preview });
  return preview;
}

beforeEach(() => {
  setLanguage('es');
  useStore.setState({ prefsLoaded: true });
  useStore.getState().setPref('uiMode', 'full');
  useStore.getState().setPref('telemetryNoticeSeen', false);
  useHelpUi.setState({ dialog: null });
});
afterEach(async () => {
  await cleanup();
  useStore.getState().setPref('uiMode', 'ask');
  useStore.getState().setPref('telemetryNoticeSeen', false);
  useStore.setState({ prefsLoaded: false });
});

const card = () => document.querySelector('.telemetry-notice');
const button = (label: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(label))!;

describe('tarjeta del primer arranque (telemetría)', () => {
  it('aparece con la compilación que manda y sin la preferencia, con el texto del diseño', async () => {
    useApi(true);
    await mount(<TelemetryNotice />);
    await vi.waitFor(() => expect(card()).not.toBeNull());
    expect(card()!.textContent).toContain('Tlaku manda datos anónimos de uso y errores para mejorar. Nunca tus diseños ni archivos.');
    expect(button('Ver qué se manda')).toBeDefined();
    expect(button('Entendido')).toBeDefined();
  });

  it('no aparece si la compilación no manda nada', async () => {
    const preview = useApi(false);
    await mount(<TelemetryNotice />);
    await vi.waitFor(() => expect(preview).toHaveBeenCalled());
    await Promise.resolve();
    expect(card()).toBeNull();
  });

  it('no aparece si ya se vio, y ni siquiera pregunta a Rust', async () => {
    const preview = useApi(true);
    useStore.getState().setPref('telemetryNoticeSeen', true);
    await mount(<TelemetryNotice />);
    expect(card()).toBeNull();
    expect(preview).not.toHaveBeenCalled();
  });

  it('espera a que se lean las preferencias y a que se elija el modo (la pregunta del primer arranque va antes)', async () => {
    const preview = useApi(true);
    useStore.setState({ prefsLoaded: false });
    await mount(<TelemetryNotice />);
    expect(card()).toBeNull();
    useStore.setState({ prefsLoaded: true });
    useStore.getState().setPref('uiMode', 'ask');
    await Promise.resolve();
    expect(card()).toBeNull();
    expect(preview).not.toHaveBeenCalled();
    useStore.getState().setPref('uiMode', 'simple');
    await vi.waitFor(() => expect(card()).not.toBeNull());
  });

  it('no aparece en la ventana aparte de la vista en vivo', async () => {
    const preview = useApi(true);
    window.history.replaceState(null, '', '/?liveWindow=1');
    try {
      await mount(<TelemetryNotice />);
      expect(card()).toBeNull();
      expect(preview).not.toHaveBeenCalled();
    } finally {
      window.history.replaceState(null, '', '/');
    }
  });

  it('no aparece en la tablet (transporte remoto)', async () => {
    const api = createMockApi({ latencyMs: 0 });
    const preview = vi.fn(() => Promise.resolve({ ...exampleTelemetryPreview(), enabled: true }));
    setApi({ ...api, telemetryPreview: preview }, 'remote');
    await mount(<TelemetryNotice />);
    expect(card()).toBeNull();
    expect(preview).not.toHaveBeenCalled();
  });

  it('«Entendido» guarda la preferencia y quita la tarjeta', async () => {
    useApi(true);
    await mount(<TelemetryNotice />);
    await vi.waitFor(() => expect(card()).not.toBeNull());
    await click(button('Entendido'));
    expect(useStore.getState().prefs.telemetryNoticeSeen).toBe(true);
    expect(card()).toBeNull();
    expect(useHelpUi.getState().dialog).toBeNull();
  });

  it('«Ver qué se manda» abre el diálogo y no vuelve a salir', async () => {
    useApi(true);
    await mount(<TelemetryNotice />);
    await vi.waitFor(() => expect(card()).not.toBeNull());
    await click(button('Ver qué se manda'));
    expect(useHelpUi.getState().dialog).toBe('telemetry');
    expect(useStore.getState().prefs.telemetryNoticeSeen).toBe(true);
    expect(card()).toBeNull();
  });

  it('sale en inglés con el idioma de la interfaz', async () => {
    setLanguage('en');
    useApi(true);
    await mount(<TelemetryNotice />);
    await vi.waitFor(() => expect(card()).not.toBeNull());
    expect(card()!.textContent).toContain('Tlaku sends anonymous usage and error data');
    expect(card()!.textContent).not.toContain('Tlaku manda');
  });

  it('pasa la auditoría de accesibilidad', async () => {
    useApi(true);
    const m = await mount(<TelemetryNotice />);
    await vi.waitFor(() => expect(card()).not.toBeNull());
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});
