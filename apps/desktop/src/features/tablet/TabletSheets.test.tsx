// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import '@/commands';
import { rectObj } from '@/features/canvas/testUtil';
import { resetPartsUi } from '@/features/parts/partsStore';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { CodeSheet } from './CodeSheet';
import { LayersSheet } from './LayersSheet';
import { PartsSheet } from './PartsSheet';
import { TabletEditorView } from './TabletEditor';
import { TabletToolbar } from './TabletToolbar';
import type { SyncView } from './sync';

beforeEach(() => {
  setApi(createMockApi({ latencyMs: 0 }), 'remote');
  setLanguage('es');
  resetPartsUi();
  const s = useStore.getState();
  s.replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
  s.setViewport(800, 500);
  s.setTool('select');
});
afterEach(cleanup);

const byText = (text: string) => [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.textContent?.includes(text));
const field = (label: string) => {
  const l = [...document.querySelectorAll('label')].find((x) => x.textContent === label);
  return l ? document.querySelector<HTMLInputElement>(`input[id="${l.getAttribute('for')}"]`) : null;
};
const pastCount = () => useStore.getState().past.length;
const wait = (ms: number) => act(async () => void (await new Promise((r) => setTimeout(r, ms))));

/** Escribe en un campo como el teclado de la tablet y lo confirma al salir. */
async function type(input: HTMLInputElement | HTMLTextAreaElement, value: string, blur = true) {
  await act(async () => {
    input.focus();
    const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, 'value')!.set!.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  if (blur) await act(async () => input.blur());
}

function withLayer() {
  const s = useStore.getState();
  s.addObjects([rectObj('r1', 10, 10, 30, 20)]);
  s.select(['r1']);
}

describe('hoja Capas', () => {
  it('cambiar la potencia o la velocidad de la capa de la selección es un paso de historial cada vez', async () => {
    withLayer();
    const layerColor = useStore.getState().doc.objects[0]!.layer;
    const before = pastCount();
    await mount(<LayersSheet onClose={() => undefined} />);
    const power = field('Potencia')!;
    expect(power.getAttribute('inputmode')).toBe('decimal');
    await type(power, '42,5');
    expect(useStore.getState().doc.layers.find((l) => l.color === layerColor)!.power).toBe(42.5);
    expect(pastCount()).toBe(before + 1);
    await type(field('Velocidad')!, '1500');
    expect(useStore.getState().doc.layers.find((l) => l.color === layerColor)!.speed).toBe(1500);
    expect(pastCount()).toBe(before + 2);
    // Deshacer vuelve al último valor, no a todo a la vez.
    await act(async () => useStore.getState().undo());
    expect(useStore.getState().doc.layers.find((l) => l.color === layerColor)!.speed).not.toBe(1500);
    expect(useStore.getState().doc.layers.find((l) => l.color === layerColor)!.power).toBe(42.5);
  });

  it('la potencia se acota a 0-100 y el modo y la visibilidad se cambian de un toque', async () => {
    withLayer();
    const layerColor = useStore.getState().doc.objects[0]!.layer;
    const layer = () => useStore.getState().doc.layers.find((l) => l.color === layerColor)!;
    await mount(<LayersSheet onClose={() => undefined} />);
    await type(field('Potencia')!, '250');
    expect(layer().power).toBe(100);
    await click(byText('Relleno (grabado)')!);
    expect(layer().mode).toBe('fill');
    await type(field('Pasadas')!, '3');
    expect(layer().passes).toBe(3);
    await click(byText('Visible en el lienzo')!);
    expect(layer().visible).toBe(false);
  });

  it('elegir otra capa edita esa capa y la selección se puede pasar a ella en un paso', async () => {
    withLayer();
    const s = useStore.getState();
    s.ensureLayer('#00aa00');
    const other = '#00aa00';
    await mount(<LayersSheet onClose={() => undefined} />);
    const chips = [...document.querySelectorAll<HTMLElement>('.tablet-chip')];
    expect(chips.length).toBeGreaterThanOrEqual(2);
    const chip = chips.find((c) => c.querySelector<HTMLElement>('.tablet-chip__swatch')?.style.background.includes('0, 170, 0') || c.querySelector<HTMLElement>('.tablet-chip__swatch')?.style.background === other)!;
    await click(chip);
    await type(field('Potencia')!, '10');
    expect(useStore.getState().doc.layers.find((l) => l.color === other)!.power).toBe(10);
    const before = pastCount();
    await click([...document.querySelectorAll<HTMLElement>('button')].find((b) => b.textContent?.startsWith('Pasar la selección'))!);
    expect(useStore.getState().doc.objects[0]!.layer).toBe(other);
    expect(pastCount()).toBe(before + 1);
  });

  it('sin capas lo dice y pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<LayersSheet onClose={() => undefined} />);
    expect(m.host.textContent).toContain('Todavía no hay capas');
    withLayer();
    await m.rerender(<LayersSheet onClose={() => undefined} />);
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('hoja Piezas', () => {
  it('lista los generadores y crea una pieza con los valores de fábrica en un solo paso de historial', async () => {
    const before = pastCount();
    await mount(<PartsSheet onClose={() => undefined} />);
    await wait(300);
    expect(document.querySelectorAll('.tablet-chip').length).toBeGreaterThan(3);
    const insert = byText('Insertar') as HTMLButtonElement;
    expect(insert.disabled).toBe(false);
    await click(insert);
    await wait(50);
    expect(useStore.getState().doc.objects.length).toBeGreaterThan(0);
    expect(pastCount()).toBe(before + 1);
    expect(useStore.getState().selectedIds.length).toBeGreaterThan(0);
  });

  it('un parámetro numérico usa el teclado decimal y cambia lo que se crea', async () => {
    await mount(<PartsSheet onClose={() => undefined} />);
    await wait(300);
    const inputs = [...document.querySelectorAll<HTMLInputElement>('.tablet-parts__form input[inputmode="decimal"]')];
    expect(inputs.length).toBeGreaterThan(2);
    const first = inputs[0]!;
    const old = first.value;
    await type(first, String(Number(old) + 10));
    await wait(300);
    expect(first.value).not.toBe(old);
  });
});

describe('hoja Código', () => {
  it('escribe un texto, pide el QR a la computadora y lo inserta en un solo paso', async () => {
    const before = pastCount();
    await mount(<CodeSheet onClose={() => undefined} />);
    const insert = byText('Insertar') as HTMLButtonElement;
    expect(insert.disabled).toBe(true);
    await type(document.querySelector<HTMLTextAreaElement>('textarea')!, 'https://tlaku.example', false);
    await wait(500);
    expect(insert.disabled).toBe(false);
    await click(insert);
    const doc = useStore.getState().doc;
    expect(doc.objects).toHaveLength(1);
    expect(doc.objects[0]!.kind.type).toBe('vector');
    expect(pastCount()).toBe(before + 1);
  });

  it('ofrece los tipos de código del motor y sin variables ni columnas de archivos', async () => {
    const m = await mount(<CodeSheet onClose={() => undefined} />);
    const options = [...m.host.querySelectorAll('select option')].map((o) => o.textContent);
    expect(options).toContain('QR');
    expect(options.length).toBeGreaterThan(5);
    expect(m.host.textContent).not.toMatch(/CSV|variable/i);
  });
});

describe('botón Más en la barra', () => {
  const props = { canUndo: false, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onTrace: () => undefined };

  it('despliega Capas, Piezas y Código y abre la hoja elegida', async () => {
    withLayer();
    await mount(<TabletToolbar {...props} />);
    expect(byText('Capas')).toBeUndefined();
    await click(document.querySelector('[aria-label="Más"]')!);
    for (const name of ['Capas', 'Piezas', 'Código']) expect(byText(name), name).toBeTruthy();
    await click(byText('Capas')!);
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Capas: velocidad y potencia');
    await click(document.querySelector('[aria-label="Cerrar"]')!);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('en el editor completo la hoja flota sobre el lienzo', async () => {
    const view: SyncView = { status: 'ready', name: 'plano.tlaku', tabId: 't1', revision: 1, unsent: false, error: null, gaveUp: false };
    await mount(<TabletEditorView view={view} canUndo={false} canRedo={false} onUndo={() => undefined} onRedo={() => undefined} onRetry={() => undefined} />);
    await click(document.querySelector('[aria-label="Más"]')!);
    await click(byText('Código')!);
    const sheet = document.querySelector('.tablet-sheet--code')!;
    expect(sheet.parentElement?.classList.contains('tablet-editor__main')).toBe(true);
  });
});
