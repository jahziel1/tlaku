// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getApi } from '@/api';
import { setLanguage } from '@/i18n';
import { makeLayer } from '@/lib/layers';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { NestDialog } from './NestDialog';
import { useNestUi } from './nestStore';
import { DEFAULT_NEST_OPTIONS } from './request';
import { rectObject } from './testUtils';

const layers = [makeLayer('#ff0000', 'Rojo'), makeLayer('#0000ff', 'Azul')];

beforeEach(() => {
  setLanguage('es');
  act(() => {
    useNestUi.setState({ options: DEFAULT_NEST_OPTIONS, open: true });
    useStore.setState({
      doc: {
        version: 2,
        layers,
        device_id: null,
        objects: [rectObject('r', 20, 10), rectObject('b', 20, 10, [40, 0], { layer: '#0000ff' })],
      },
      selectedIds: ['b', 'r'],
    });
  });
});

afterEach(async () => {
  await cleanup();
  vi.restoreAllMocks();
  act(() => useNestUi.setState({ options: DEFAULT_NEST_OPTIONS, open: false }));
});

const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')!;
const box = () => {
  const label = [...dialog().querySelectorAll('label')].find((l) => l.textContent === 'Agrupar por capa');
  if (!label) throw new Error('No hay la casilla «Agrupar por capa»');
  return label.querySelector('input')!;
};
const start = () => [...dialog().querySelectorAll('button')].find((b) => b.textContent === 'Empezar')!;

describe('«Agrupar por capa» en el diálogo de acomodo', () => {
  it('apagada de fábrica: no se manda ningún grupo', async () => {
    const spy = vi.spyOn(getApi(), 'nestStart');
    await mount(<NestDialog />);
    expect(box().checked).toBe(false);
    expect(dialog().querySelector('[data-testid="nest-group-hint"]')).toBeNull();
    await click(start());
    expect(spy).toHaveBeenCalledOnce();
    const { request } = spy.mock.calls[0]![0];
    expect(request.pieces.every((p) => p.group === undefined)).toBe(true);
  });

  it('encendida: dice el orden de las capas y manda a cada pieza el lugar de su capa', async () => {
    const spy = vi.spyOn(getApi(), 'nestStart');
    await mount(<NestDialog />);
    await click(box());
    // Orden de la lista de capas (Rojo, Azul), no el de la selección.
    expect(dialog().querySelector('[data-testid="nest-group-hint"]')!.textContent).toContain('Rojo → Azul');
    await click(start());
    const { request } = spy.mock.calls[0]![0];
    expect(request.pieces.map((p) => [p.id, p.group])).toEqual([['b', 1], ['r', 0]]);
  });

  it('con piezas de una sola capa avisa que no cambia nada', async () => {
    act(() => useStore.setState({ selectedIds: ['r'] }));
    await mount(<NestDialog />);
    await click(box());
    expect(dialog().querySelector('[data-testid="nest-group-hint"]')!.textContent).toContain('misma capa');
  });

  it('en inglés los textos cambian', async () => {
    setLanguage('en');
    await mount(<NestDialog />);
    const label = [...dialog().querySelectorAll('label')].find((l) => l.textContent === 'Group by layer')!;
    await click(label.querySelector('input')!);
    expect(dialog().querySelector('[data-testid="nest-group-hint"]')!.textContent).toContain('One layer is nested at a time');
  });

  it('pasa la auditoría de accesibilidad con la opción encendida', async () => {
    await mount(<NestDialog />);
    await click(box());
    const res = await audit(dialog());
    expect(res.violations, describeViolations(res).join('\n')).toEqual([]);
  });
});
