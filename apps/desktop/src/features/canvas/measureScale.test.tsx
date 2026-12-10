// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import '@/commands';
import { setLanguage } from '@/i18n';
import { objectBounds } from '@/lib/geometry';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { clearGesture, patchInteraction, useInteraction } from './interaction';
import { MeasureReadout } from './MeasureReadout';
import { measuredLength, parseLength, scaleToMeasure } from './measureScale';
import { rectObj } from './testUtil';

const st = () => useStore.getState();
const bounds = (id: string) => objectBounds(st().doc.objects.find((o) => o.id === id)!)!;

beforeEach(() => {
  setLanguage('es');
  st().replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
  st().addObjects([rectObj('a', 10, 10, 30, 20), rectObj('b', 50, 10, 70, 30)]);
  st().clearHistory();
  st().clearSelection();
  clearGesture();
  patchInteraction({ measure: { a: [0, 0], b: [10, 0], objectId: null } });
});
afterEach(cleanup);

describe('Escalar a una medida real', () => {
  it('la selección se escala por real / medida desde su centro, en un solo paso de deshacer', () => {
    st().select(['a']);
    expect(measuredLength()).toBeCloseTo(10);
    expect(scaleToMeasure(25)).toBeCloseTo(2.5);
    const b = bounds('a');
    // 20 × 10 mm de caja, ×2,5, con el mismo centro (20, 15)
    expect(b[1][0] - b[0][0]).toBeCloseTo(50);
    expect(b[1][1] - b[0][1]).toBeCloseTo(25);
    expect((b[0][0] + b[1][0]) / 2).toBeCloseTo(20);
    expect((b[0][1] + b[1][1]) / 2).toBeCloseTo(15);
    expect(bounds('b')[0][0]).toBeCloseTo(50); // lo que no estaba seleccionado no se toca
    expect(st().past).toHaveLength(1);
    st().undo();
    expect(bounds('a')[1][0] - bounds('a')[0][0]).toBeCloseTo(20);
  });

  it('sin selección escala todo el diseño desde el centro del conjunto', () => {
    expect(scaleToMeasure(20)).toBeCloseTo(2);
    // el conjunto va de (10, 10) a (70, 30): centro (40, 20)
    const a = bounds('a');
    const b = bounds('b');
    expect(Math.min(a[0][0], b[0][0])).toBeCloseTo(-20);
    expect(Math.max(a[1][0], b[1][0])).toBeCloseTo(100);
    expect(st().past).toHaveLength(1);
  });

  it('la línea de medida se escala con el diseño y sigue leyendo el valor real', () => {
    scaleToMeasure(20);
    expect(measuredLength()).toBeCloseTo(20);
  });

  it('sin medida, con valor inválido o sin objetos no hace nada', () => {
    patchInteraction({ measure: null });
    expect(scaleToMeasure(20)).toBeNull();
    patchInteraction({ measure: { a: [0, 0], b: [10, 0], objectId: null } });
    expect(scaleToMeasure(0)).toBeNull();
    expect(scaleToMeasure(-3)).toBeNull();
    expect(st().past).toHaveLength(0);
    st().replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
    expect(scaleToMeasure(5)).toBeNull();
  });

  it('una medida de una forma (clic) no sirve de referencia', () => {
    patchInteraction({ measure: { a: [0, 0], b: [10, 0], objectId: 'a' } });
    expect(measuredLength()).toBeNull();
  });

  it('el número se lee con coma o punto y en la unidad elegida', () => {
    expect(parseLength('12,5')).toBe(12.5);
    expect(parseLength(' 3.5 ')).toBe(3.5);
    expect(parseLength('1', 'in')).toBeCloseTo(25.4);
    expect(parseLength('abc')).toBeNull();
    expect(parseLength('0')).toBeNull();
    expect(parseLength('-2')).toBeNull();
    expect(parseLength('')).toBeNull();
  });
});

async function typeInto(input: HTMLInputElement, value: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

describe('Botón «Escalar a…» del panel de medida', () => {
  it('pide la longitud real y escala la selección', async () => {
    st().select(['a']);
    st().setTool('measure');
    const m = await mount(<MeasureReadout />);
    const open = [...m.host.querySelectorAll('button')].find((b) => b.textContent === 'Escalar a…')!;
    await click(open);
    const input = m.host.querySelector<HTMLInputElement>('input')!;
    expect(input.inputMode).toBe('decimal');
    expect(describeViolations(await audit(m.host.querySelector('form')!))).toEqual([]);
    await typeInto(input, '30');
    await click([...m.host.querySelectorAll('button')].find((b) => b.textContent === 'Escalar')!);
    const b = bounds('a');
    expect(b[1][0] - b[0][0]).toBeCloseTo(60);
    expect(st().past).toHaveLength(1);
    expect(useInteraction.getState().measure).not.toBeNull();
  });

  it('un valor que no es número se rechaza y no cambia nada', async () => {
    st().setTool('measure');
    const m = await mount(<MeasureReadout />);
    await click([...m.host.querySelectorAll('button')].find((b) => b.textContent === 'Escalar a…')!);
    await typeInto(m.host.querySelector<HTMLInputElement>('input')!, 'doce');
    await click([...m.host.querySelectorAll('button')].find((b) => b.textContent === 'Escalar')!);
    expect(m.host.querySelector('[role="alert"]')?.textContent).toContain('número');
    expect(st().past).toHaveLength(0);
  });

  it('sin una línea de medida no hay botón', async () => {
    patchInteraction({ measure: null });
    st().setTool('measure');
    const m = await mount(<MeasureReadout />);
    expect([...m.host.querySelectorAll('button')]).toHaveLength(0);
  });
});
