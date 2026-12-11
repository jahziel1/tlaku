// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { exampleTelemetryPreview } from '@/api/mock/telemetry';
import { setLanguage } from '@/i18n';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { ALL_COMMANDS } from '@/commands';
import { useHelpUi } from './helpStore';
import { openEnv } from './openExternal';
import { batchJson, privacyUrl, TELEMETRY_MANUAL_PAGE, TelemetryDialog } from './TelemetryDialog';

beforeEach(() => {
  setApi(createMockApi({ latencyMs: 0 }));
  setLanguage('es');
  useHelpUi.setState({ dialog: 'telemetry' });
});
afterEach(cleanup);

const text = () => document.body.textContent ?? '';
const button = (label: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(label))!;
const shown = () => document.querySelector('pre code')?.textContent ?? '';

describe('Ayuda > Qué datos manda Tlaku', () => {
  it('explica qué se manda y qué nunca, y que no hay un identificador fijo', async () => {
    await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(document.querySelector('pre')).not.toBeNull());
    expect(text()).toContain('Lo que sí se manda');
    expect(text()).toContain('Lo que nunca se manda');
    expect(text()).toContain('Diseños, vistas previas ni G-code');
    expect(text()).toContain('No hay un identificador fijo');
  });

  it('muestra el lote del simulado en JSON con formato, tal cual', async () => {
    await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(shown()).not.toBe(''));
    const preview = exampleTelemetryPreview();
    expect(shown()).toBe(JSON.stringify(preview.batch, null, 2));
    expect(shown()).toContain('\n  "events": [');
    expect(JSON.parse(shown())).toEqual(preview.batch);
    expect(batchJson(preview)).toBe(shown());
  });

  it('dice que esta compilación no manda nada cuando enabled es falso, y que sí manda cuando es verdadero', async () => {
    await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(text()).toContain('no manda nada'));
    await cleanup();
    setApi({ ...createMockApi({ latencyMs: 0 }), telemetryPreview: () => Promise.resolve({ ...exampleTelemetryPreview(), enabled: true }) });
    await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(text()).toContain('Esta compilación de Tlaku manda estos datos'));
    expect(text()).not.toContain('no manda nada');
  });

  it('el botón Copiar copia el lote completo', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(shown()).not.toBe(''));
    await click(document.querySelector<HTMLButtonElement>('button[aria-label="Copiar el lote"]')!);
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledOnce());
    expect(writeText).toHaveBeenCalledWith(JSON.stringify(exampleTelemetryPreview().batch, null, 2));
  });

  it('abre la página pública del idioma de la interfaz', async () => {
    const open = vi.spyOn(openEnv, 'open').mockResolvedValue(undefined);
    try {
      await mount(<TelemetryDialog />);
      await click(button('Página pública'));
      await vi.waitFor(() => expect(open).toHaveBeenCalledWith('https://jahziel1.github.io/tlaku/privacidad/'));
      setLanguage('en');
      expect(privacyUrl()).toBe('https://jahziel1.github.io/tlaku/en/privacy/');
    } finally {
      open.mockRestore();
    }
  });

  it('si no se puede abrir el navegador, muestra la dirección', async () => {
    const open = vi.spyOn(openEnv, 'open').mockRejectedValue(new Error('no'));
    try {
      await mount(<TelemetryDialog />);
      await click(button('Página pública'));
      await vi.waitFor(() => expect(text()).toContain('https://jahziel1.github.io/tlaku/privacidad/'));
    } finally {
      open.mockRestore();
    }
  });

  it('abre el capítulo del manual', async () => {
    await mount(<TelemetryDialog />);
    await click(button('capítulo del manual'));
    expect(useHelpUi.getState().dialog).toBe('manual');
    expect(useHelpUi.getState().page).toBe(TELEMETRY_MANUAL_PAGE);
  });

  it('un fallo al leer el lote se dice y no rompe el diálogo', async () => {
    setApi({ ...createMockApi({ latencyMs: 0 }), telemetryPreview: () => Promise.reject(new Error('boom')) });
    await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(text()).toContain('No se pudo leer el próximo lote'));
    expect(document.querySelector('pre')).toBeNull();
  });

  it('el comando del menú Ayuda lo abre', () => {
    useHelpUi.setState({ dialog: null });
    const def = ALL_COMMANDS.find((c) => c.id === 'help.telemetry');
    expect(def).toBeDefined();
    void def!.run({} as never);
    expect(useHelpUi.getState().dialog).toBe('telemetry');
  });

  it('el texto cambia con el idioma', async () => {
    setLanguage('en');
    await mount(<TelemetryDialog />);
    expect(text()).toContain('What is never sent');
    expect(text()).not.toContain('Lo que nunca');
  });

  it('pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<TelemetryDialog />);
    await vi.waitFor(() => expect(document.querySelector('pre')).not.toBeNull());
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});
