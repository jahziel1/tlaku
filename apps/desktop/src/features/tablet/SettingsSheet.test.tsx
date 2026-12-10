// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import '@/commands';
import { FREEHAND_DEFAULTS, useFreehandTool } from '@/features/canvas/freehandTool';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { SettingsSheet } from './SettingsSheet';
import { TabletToolbar } from './TabletToolbar';
import { useTabletSettings } from './tabletSettings';

beforeEach(() => {
  setApi(createMockApi({ latencyMs: 0 }), 'remote');
  setLanguage('es');
  localStorage.clear();
  useFreehandTool.setState({ ...FREEHAND_DEFAULTS });
  useTabletSettings.setState({ leftHanded: false });
  useStore.getState().setTool('select');
});
afterEach(cleanup);

const box = (label: string) => {
  const l = [...document.querySelectorAll('label')].find((x) => x.textContent === label);
  return l ? document.querySelector<HTMLInputElement>(`input[id="${l.getAttribute('for')}"]`)! : null;
};
const byText = (text: string) => [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.textContent?.includes(text));
const props = { canUndo: false, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onTrace: () => undefined };

describe('hoja de ajustes de la tablet', () => {
  it('muestra los ajustes con su estado actual y pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<SettingsSheet onClose={() => undefined} />);
    expect(box('El dedo también dibuja')!.checked).toBe(false);
    expect(box('Reconocer formas al sostener')!.checked).toBe(true);
    expect(box('Enderezar trazos a 0, 45 y 90°')!.checked).toBe(false);
    expect(box('Ajuste magnético')!.checked).toBe(true);
    expect(box('Ajustar a la cuadrícula')!.checked).toBe(true);
    expect(box('Barra para zurdos')!.checked).toBe(false);
    expect(describeViolations(await audit(m.host))).toEqual([]);
  });

  it('cada casilla cambia su preferencia y se recuerda en el navegador de la tablet', async () => {
    await mount(<SettingsSheet onClose={() => undefined} />);
    await click(box('El dedo también dibuja')!);
    await click(box('Reconocer formas al sostener')!);
    await click(box('Enderezar trazos a 0, 45 y 90°')!);
    await click(box('Ajuste magnético')!);
    await click(box('Ajustar a la cuadrícula')!);
    await click(box('Barra para zurdos')!);
    const f = useFreehandTool.getState();
    expect([f.fingerDraws, f.recognizeShapes, f.snapAngles]).toEqual([true, false, true]);
    expect(useStore.getState().snapEnabled).toBe(false);
    expect(useStore.getState().snapGrid).toBe(false);
    expect(useTabletSettings.getState().leftHanded).toBe(true);
    expect(localStorage.getItem('tlaku.freehand.fingerDraws')).toBe('1');
    expect(localStorage.getItem('tlaku.freehand.recognizeShapes')).toBe('0');
    expect(localStorage.getItem('tlaku.tablet.leftHanded')).toBe('1');
    // y se pueden volver a encender
    await click(box('Reconocer formas al sostener')!);
    expect(useFreehandTool.getState().recognizeShapes).toBe(true);
  });

  it('en inglés los textos son otros', async () => {
    setLanguage('en');
    await mount(<SettingsSheet onClose={() => undefined} />);
    expect(box('Finger draws too')).toBeTruthy();
    expect(box('Recognize shapes on hold')).toBeTruthy();
    expect(box('Left-handed bar')).toBeTruthy();
  });
});

describe('barra de la tablet: Medir, Ajustes y zurdos', () => {
  it('«Más» ofrece Medir (herramienta) y Ajustes (hoja)', async () => {
    await mount(<TabletToolbar {...props} />);
    await click(document.querySelector('[aria-label="Más"]')!);
    await click(byText('Medir')!);
    expect(useStore.getState().activeTool).toBe('measure');
    expect(document.querySelector('[role="group"][aria-label="Más herramientas"]')).toBeNull();
    await click(document.querySelector('[aria-label="Más"]')!);
    await click(byText('Ajustes')!);
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Ajustes de la tablet');
  });

  it('con la barra para zurdos activa, la barra cambia de lado', async () => {
    await mount(<TabletToolbar {...props} />);
    const nav = document.querySelector('nav.tablet-bar')!;
    expect(nav.classList.contains('tablet-bar--left')).toBe(false);
    await act(async () => useTabletSettings.getState().setLeftHanded(true));
    expect(document.querySelector('nav.tablet-bar--left')).toBeTruthy();
  });
});
