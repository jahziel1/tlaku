// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DesignObject, JobPreview } from '@/api/types';
import { commands } from '@/commands';
import { setLanguage } from '@/i18n';
import { polylineBez } from '@/lib/bezpath';
import { makeLayer } from '@/lib/layers';
import { getPref, selectActiveDevice, useStore } from '@/store';
import { audit, click, cleanup, describeViolations, mount } from '@/test/dom';
import { CostDialog } from './CostDialog';
import { resetCostStore, useCostStore } from './costStore';

const RED = '#ff3b4a';

const square: DesignObject = {
  id: 'a',
  layer: RED,
  transform: [1, 0, 0, 1, 0, 0],
  locked: false,
  hidden: false,
  group: null,
  kind: { type: 'vector', paths: [polylineBez([[0, 0], [100, 0], [100, 100], [0, 100]], true)] },
};

const preview: JobPreview = {
  layers: [{ color: RED, mode: 'line', seconds: 3600, summary: 'Rojo', travel_saved_pct: null, explanations: [] }],
  moves: [0, 0, 0, 0, 1, 100, 0, 80, 1, 100, 100, 80, 1, 0, 100, 80, 1, 0, 0, 80],
  move_times: [0, 900, 1800, 2700, 3600],
  total_s: 3600,
  bounds: [[0, 0], [100, 100]],
  order_note: null,
  warnings: [],
};

const memory = new Map<string, string>();

beforeEach(() => {
  memory.clear();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => memory.get(k) ?? null,
    setItem: (k: string, v: string) => void memory.set(k, v),
    removeItem: (k: string) => void memory.delete(k),
  });
  Object.defineProperty(navigator, 'language', { value: 'es-MX', configurable: true });
  setLanguage('es');
  resetCostStore();
  act(() => {
    useStore.setState({
      doc: { version: 2, objects: [square], layers: [makeLayer(RED, 'Rojo')], device_id: null },
      preview,
      previewStatus: 'ready',
      previewStale: false,
      filePath: '/tmp/llavero.tlaku',
    });
    useStore.getState().setPref('quoteShop', { name: '', contact: '' });
  });
});

afterEach(async () => {
  await cleanup();
  act(() => useCostStore.getState().closeDialog());
  vi.unstubAllGlobals();
});

const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')!;
const button = (text: string) => [...dialog().querySelectorAll('button')].find((b) => b.textContent === text)!;
const field = <T extends HTMLElement>(text: string): T => {
  const label = [...dialog().querySelectorAll('label')].find((l) => l.textContent === text);
  if (!label) throw new Error(`No hay un campo «${text}»`);
  return dialog().querySelector<T>(`#${CSS.escape(label.htmlFor)}`)!;
};

/** La casilla va dentro de su etiqueta (sin `for`). */
const breakdownBox = (): HTMLInputElement => {
  const label = [...dialog().querySelectorAll('label')].find((l) => l.textContent === 'Incluir el desglose de costos y ganancia');
  if (!label) throw new Error('No hay la casilla del desglose');
  return label.querySelector('input')!;
};

async function openQuote() {
  // 1 h de máquina a 60 y 30 % de margen: 78 por pieza, 4 piezas = 312
  const device = selectActiveDevice(useStore.getState());
  act(() => {
    useCostStore.getState().setMachine(device.id, { hourlyRate: 60 });
    useCostStore.getState().setSales({ margin: 30, commission: 0, tax: 0 });
    useCostStore.getState().setQuantity(4);
  });
  await mount(<CostDialog />);
  await act(async () => commands.run('costs.open'));
  await click(button('Cotización…'));
}

async function typeInto(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  await act(async () => {
    Object.getOwnPropertyDescriptor(proto, 'value')!.set!.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

const sheet = () => dialog().querySelector<HTMLElement>('[data-testid="quote-sheet"]')!;

describe('cotización imprimible', () => {
  it('se abre desde «Costos y precio» y muestra pieza, cantidad, precio unitario y total', async () => {
    await openQuote();
    expect(dialog().textContent).toContain('Cotización para el cliente');
    const text = sheet().textContent!;
    expect(text).toContain('llavero'); // el nombre del archivo, sin extensión
    expect(text).toContain('$78.00');
    expect(text).toContain('$312.00');
    expect(dialog().querySelector('[data-testid="quote-total"]')!.textContent).toBe('$312.00');
    expect(sheet().querySelector('svg')).not.toBeNull(); // la miniatura del diseño
  });

  it('por omisión no muestra costos ni margen; con la casilla, sí', async () => {
    await openQuote();
    expect(dialog().querySelector('[data-testid="quote-breakdown"]')).toBeNull();
    expect(sheet().textContent).not.toContain('Ganancia');
    expect(sheet().textContent).not.toContain('Costo por pieza');
    expect(sheet().textContent).not.toContain('$60.00');

    await click(breakdownBox());
    const bd = dialog().querySelector('[data-testid="quote-breakdown"]')!;
    expect(bd.textContent).toContain('Costo por pieza');
    expect(bd.textContent).toContain('$60.00');
    expect(bd.textContent).toContain('Ganancia, por pieza');
    expect(bd.textContent).toContain('$18.00');
  });

  it('el nombre y el contacto del taller salen en la hoja y se recuerdan en las preferencias', async () => {
    await openQuote();
    await typeInto(field<HTMLInputElement>('Nombre del taller (opcional)'), 'Taller Luz');
    await typeInto(field<HTMLTextAreaElement>('Contacto (opcional)'), 'luz@example.com');
    expect(sheet().textContent).toContain('Taller Luz');
    expect(sheet().textContent).toContain('luz@example.com');
    // al salir del campo se guarda (no por tecla)
    expect(getPref('quoteShop')).toEqual({ name: '', contact: '' });
    await act(async () => {
      field<HTMLInputElement>('Nombre del taller (opcional)').dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
    });
    expect(getPref('quoteShop')).toEqual({ name: 'Taller Luz', contact: 'luz@example.com' });
  });

  it('los datos del taller guardados aparecen al abrir', async () => {
    act(() => useStore.getState().setPref('quoteShop', { name: 'Madera Viva', contact: '55 1234 5678' }));
    await openQuote();
    expect(field<HTMLInputElement>('Nombre del taller (opcional)').value).toBe('Madera Viva');
    expect(sheet().textContent).toContain('55 1234 5678');
  });

  it('sin datos del taller la hoja no los inventa', async () => {
    await openQuote();
    expect(sheet().querySelector('.quote-sheet__shop')).toBeNull();
    expect(sheet().querySelector('.quote-sheet__contact')).toBeNull();
  });

  it('las notas y los días de validez cambian la hoja', async () => {
    await openQuote();
    await typeInto(field<HTMLTextAreaElement>('Notas para el cliente (opcional)'), 'Pago al recibir.');
    expect(sheet().textContent).toContain('Pago al recibir.');
    expect(sheet().textContent).toContain('Válida hasta');
    await typeInto(field<HTMLInputElement>('Validez, en días (0 = sin fecha)'), '0');
    expect(sheet().textContent).not.toContain('Válida hasta');
  });

  it('imprimir usa el diálogo del sistema y deja la página como estaba al terminar', async () => {
    const print = vi.fn();
    vi.stubGlobal('print', print);
    vi.useFakeTimers();
    try {
      await openQuote();
      await click(button('Imprimir o guardar en PDF…'));
      expect(document.getElementById('quote-print-root')).not.toBeNull();
      expect(document.documentElement.classList.contains('quote-printing')).toBe(true);
      await act(async () => {
        vi.advanceTimersByTime(60);
      });
      expect(print).toHaveBeenCalledOnce();
      // la hoja que se imprime es la misma, con el mismo total
      expect(document.getElementById('quote-print-root')!.textContent).toContain('$312.00');
      await act(async () => {
        window.dispatchEvent(new Event('afterprint'));
      });
      expect(document.documentElement.classList.contains('quote-printing')).toBe(false);
      expect(document.getElementById('quote-print-root')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('sin precio posible avisa y no deja imprimir', async () => {
    const device = selectActiveDevice(useStore.getState());
    act(() => {
      useCostStore.getState().setMachine(device.id, { hourlyRate: 60 });
      useCostStore.getState().setSales({ commission: 70, tax: 30 });
    });
    await mount(<CostDialog />);
    await act(async () => commands.run('costs.open'));
    await click(button('Cotización…'));
    expect(dialog().textContent).toContain('Todavía no hay un precio que cotizar');
    expect(button('Imprimir o guardar en PDF…').disabled).toBe(true);
  });

  it('«Volver a los costos» regresa a la calculadora', async () => {
    await openQuote();
    await click(button('Volver a los costos'));
    expect(dialog().textContent).toContain('Costos y precio');
    expect(dialog().querySelector('[data-testid="cost-price"]')).not.toBeNull();
  });

  it('en inglés los textos de la hoja y del formulario cambian', async () => {
    Object.defineProperty(navigator, 'language', { value: 'en-US', configurable: true });
    setLanguage('en');
    resetCostStore();
    await openQuote2();
    expect(dialog().textContent).toContain('Quote for the customer');
    expect(sheet().textContent).toContain('Unit price');
    expect(sheet().textContent).toContain('Valid until');
  });

  it('pasa la auditoría de accesibilidad (axe), con y sin desglose', async () => {
    await openQuote();
    let res = await audit(dialog());
    expect(res.violations, describeViolations(res).join('\n')).toEqual([]);
    await click(breakdownBox());
    res = await audit(dialog());
    expect(res.violations, describeViolations(res).join('\n')).toEqual([]);
  });
});

/** Igual que `openQuote`, con el botón en inglés. */
async function openQuote2() {
  const device = selectActiveDevice(useStore.getState());
  act(() => {
    useCostStore.getState().setMachine(device.id, { hourlyRate: 60 });
    useCostStore.getState().setSales({ margin: 30, commission: 0, tax: 0 });
  });
  await mount(<CostDialog />);
  await act(async () => commands.run('costs.open'));
  await click([...dialog().querySelectorAll('button')].find((b) => b.textContent === 'Quote…')!);
}
