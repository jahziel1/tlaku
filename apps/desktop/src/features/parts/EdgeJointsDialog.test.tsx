// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { getApi, setApi } from '@/api';
import type { LaserApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { commands } from '@/commands';
import { setLanguage } from '@/i18n';
import { objectBounds } from '@/lib/geometry';
import { useStore } from '@/store';
import { rectObject } from '@/test/edgeObjects';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { EdgeJointsDialog } from './EdgeJointsDialog';
import { resetEdgeJointsUi, useEdgeJointsUi } from './edgeJointsStore';

let original: LaserApi;

const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')!;
const wait = (ms: number) => act(async () => void (await new Promise((r) => setTimeout(r, ms))));
const settle = () => wait(260);
const buttons = () => [...dialog().querySelectorAll('button')];
const button = (text: string) => buttons().find((b) => b.textContent?.trim() === text)!;
const byLabel = (text: string): HTMLInputElement | HTMLSelectElement => {
  const label = [...dialog().querySelectorAll('label')].find((l) => l.textContent === text);
  if (!label) throw new Error(`No hay un campo «${text}»`);
  return dialog().querySelector<HTMLInputElement>(`#${CSS.escape(label.htmlFor)}`)!;
};
const doc = () => useStore.getState().doc;

async function choose(label: string, value: string) {
  const select = byLabel(label) as HTMLSelectElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!.call(select, value);
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await settle();
}

/** Dos placas lado a lado (A de 10 a 70, B de 70 a 130), seleccionadas, y el diálogo abierto. */
async function open(ids: string[] = ['a', 'b']) {
  await mount(<EdgeJointsDialog />);
  act(() => {
    const s = useStore.getState();
    s.addObjects([rectObject('a', 10, 5, 60, 40), rectObject('b', 70, 5, 60, 40)]);
    s.select(ids);
  });
  await act(async () => commands.run('parts.edgeJoints'));
  await settle();
}

beforeEach(() => {
  setLanguage('es');
  original = getApi();
  setApi(createMockApi({ latencyMs: 0 }));
  resetEdgeJointsUi();
  act(() => useStore.getState().newDocument());
});

afterEach(async () => {
  await cleanup();
  act(() => useEdgeJointsUi.getState().closeDialog());
  setApi(original);
});

describe('diálogo «Uniones en arista»', () => {
  it('el comando solo se habilita con un objeto vectorial con aristas rectas seleccionado', async () => {
    await mount(<EdgeJointsDialog />);
    expect(commands.get('parts.edgeJoints').enabled?.(useStore.getState())).not.toBe(true);
    act(() => {
      const s = useStore.getState();
      s.addObjects([rectObject('a', 0, 0, 60, 40)]);
      s.select(['a']);
    });
    expect(commands.get('parts.edgeJoints').enabled?.(useStore.getState())).toBe(true);
    act(() => useStore.getState().select([]));
    expect(commands.get('parts.edgeJoints').enabled?.(useStore.getState())).not.toBe(true);
  });

  it('abre con la arista de A, la contraparte de la misma longitud en B y la vista previa resaltada', async () => {
    await open();
    expect(dialog().textContent).toContain('Uniones en arista');
    const edgeA = byLabel('Arista') as HTMLSelectElement;
    expect([...edgeA.options].map((o) => o.textContent)).toEqual([
      'Arista 1 · 60,0 mm · abajo',
      'Arista 2 · 40,0 mm · derecha',
      'Arista 3 · 60,0 mm · arriba',
      'Arista 4 · 40,0 mm · izquierda',
    ]);
    const svg = dialog().querySelector('[data-testid="edge-joint-preview"]');
    expect(svg).not.toBeNull();
    // Los dos objetos y las dos aristas resaltadas.
    expect(svg!.querySelectorAll('[data-object]')).toHaveLength(2);
    expect(svg!.querySelectorAll('[data-edge-mark]')).toHaveLength(2);
  });

  it('elegir la arista de 40 mm deja en B solo las de 40 mm y aplicar es un solo paso de deshacer', async () => {
    await open();
    const selects = [...dialog().querySelectorAll<HTMLSelectElement>('select')];
    // Orden: arista de A, papel, objeto de B (no sale: un solo candidato), arista de B, tipo.
    expect(selects.length).toBeGreaterThanOrEqual(3);
    await choose('Arista', '0:1');
    const bEdges = [...dialog().querySelectorAll('label')]
      .filter((l) => l.textContent === 'Arista')
      .map((l) => dialog().querySelector<HTMLSelectElement>(`#${CSS.escape(l.htmlFor)}`)!);
    expect(bEdges).toHaveLength(2);
    expect([...bEdges[1]!.options].map((o) => o.value)).toEqual(['0:1', '0:3']);
    // La vista previa ya trae la unión (hay dedos: más de 4 vértices) y Aplicar está activo.
    expect((button('Aplicar') as HTMLButtonElement).disabled).toBe(false);
    await act(async () => click(button('Aplicar')));
    await wait(30);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    const a = doc().objects.find((o) => o.id === 'a')!;
    const b = doc().objects.find((o) => o.id === 'b')!;
    expect(objectBounds(a)![1][0]).toBeCloseTo(73);
    expect(objectBounds(b)![0][0]).toBeCloseTo(70);
    expect(a.transform).toEqual([1, 0, 0, 1, 0, 0]);
    expect(useStore.getState().selectedIds.sort()).toEqual(['a', 'b']);
    // Un solo paso de deshacer devuelve los dos objetos a como estaban.
    act(() => useStore.getState().undo());
    expect(doc().objects.map((o) => o.id)).toEqual(['a', 'b']);
    expect(objectBounds(doc().objects[0]!)![1][0]).toBeCloseTo(70);
    expect(doc().objects[0]!.transform).toEqual([1, 0, 0, 1, 10, 5]);
  });

  it('un valor que no cabe se marca en su campo y bloquea Aplicar', async () => {
    await open();
    await choose('Arista', '0:1');
    await choose('Tipo de unión', 'dovetail');
    expect((button('Aplicar') as HTMLButtonElement).disabled).toBe(false);
    const count = byLabel('Número de colas o pestañas') as HTMLInputElement;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(count, '30');
      count.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => {
      count.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    });
    await settle();
    // Treinta colas no caben en 40 mm: el motor lo dice junto al campo y no deja aplicar.
    expect(dialog().querySelector('[role="alert"]')?.textContent).toContain('no caben');
    expect((button('Aplicar') as HTMLButtonElement).disabled).toBe(true);
    expect(dialog().querySelector('[data-invalid]')).not.toBeNull();
  });

  it('con un solo objeto ofrece la contraparte en su otra arista paralela', async () => {
    await open(['a']);
    // A (60 × 40): la arista de abajo y la de arriba miden lo mismo.
    const labels = [...dialog().querySelectorAll('label')].filter((l) => l.textContent === 'Arista');
    expect(labels).toHaveLength(2);
    const bSelect = dialog().querySelector<HTMLSelectElement>(`#${CSS.escape(labels[1]!.htmlFor)}`)!;
    expect([...bSelect.options].map((o) => o.value)).toEqual(['0:2']);
  });

  it('al apagar la contraparte solo cambia el objeto de A', async () => {
    await open();
    const check = dialog().querySelector<HTMLInputElement>('.parts__check input')!;
    await act(async () => click(check));
    await settle();
    await act(async () => click(button('Aplicar')));
    await wait(30);
    expect(doc().objects.find((o) => o.id === 'a')!.transform).toEqual([1, 0, 0, 1, 0, 0]);
    expect(doc().objects.find((o) => o.id === 'b')!.transform).toEqual([1, 0, 0, 1, 70, 5]);
  });

  it('pasa la auditoría de accesibilidad', async () => {
    await open();
    expect(describeViolations(await audit(dialog()))).toEqual([]);
  });
});
