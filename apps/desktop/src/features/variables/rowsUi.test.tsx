// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { CsvTable, DesignObject, Document, TextObject } from '@/api/types';
import { StartJobDialog } from '@/features/machine/StartJobDialog';
import { resetProductionSession } from '@/features/production/session';
import { setLanguage } from '@/i18n';
import { bindMachineEvents, useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount, type Mounted } from '@/test/dom';
import { EMPTY_CSV, useVariablesUi } from './context';
import { DEFAULT_VARIABLE_TEXT } from './defaults';
import { VariablesContent } from './VariablesDialog';

const s = () => useStore.getState();

/** 5 filas con nombre, potencia y velocidad. */
const TABLE: CsvTable = {
  headers: ['Nombre', 'Potencia', 'Velocidad'],
  rows: [['Ana', '20', '1000'], ['Luis', '35', '1200'], ['Eva', '50', '1500'], ['Iván', '60', '900'], ['Zoe', '70', '800']],
  delimiter: ',',
};

const textKind = (text: string): TextObject => ({
  text, font_family: 'Arial', bold: false, italic: false, size_mm: 6, letter_spacing_mm: 0,
  line_spacing: 1.2, align: 'left', on_path: null, outline: [],
});

let api: MockApi;
let unbind: () => void;
let mounted: Mounted | null = null;
let layerColor = '';

/** Un diseño con una etiqueta `{csv:Nombre}` en la primera capa del ejemplo, más las formas del ejemplo. */
function variableDoc(vt: Partial<Document['variable_text']> & Record<string, unknown> = {}): Document {
  const layers = sampleLayers();
  layerColor = layers[0]!.color;
  const label: DesignObject = {
    id: 'label', layer: layerColor, transform: [1, 0, 0, 1, 20, 20], locked: false, hidden: false, group: null,
    kind: { type: 'text', ...textKind('{csv:Nombre}') },
  };
  return {
    ...emptyDocument(),
    objects: [...sampleObjects(), label],
    layers,
    variable_text: { ...DEFAULT_VARIABLE_TEXT, csv_path: '/d/t.csv', sources: [{ name: 't', path: '/d/t.csv', on_short: 'repeat' }], ...vt } as Document['variable_text'],
  };
}

async function boot(): Promise<void> {
  api = createMockApi({ latencyMs: 0, statusIntervalMs: 20, minJobMs: 50, jobSpeedup: 1e6 });
  vi.spyOn(api, 'readCsv').mockResolvedValue(TABLE);
  setApi(api);
  unbind = await bindMachineEvents(api);
  await s().loadDevices();
  await s().refreshPorts();
  s().setSelectedPort('virtual:falcon2');
  await s().connect();
  await vi.waitFor(() => expect(s().status !== null).toBe(true));
  useStore.setState({ jobState: 'idle', jobOrigin: null, jobMessage: '', jobError: null });
  s().closeDialog();
  resetProductionSession();
}

function load(doc: Document): void {
  s().replaceDocument(doc, null);
  useVariablesUi.setState({ csv: { path: '/d/t.csv', table: TABLE, error: null, loading: false }, extra: {} });
}

const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(text));
const input = (label: string) => {
  const l = [...document.querySelectorAll('label')].find((x) => x.textContent?.trim().startsWith(label));
  return l ? (document.getElementById(l.htmlFor) as HTMLInputElement | null) : null;
};
async function typeInto(el: HTMLInputElement, value: string): Promise<void> {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
  await act(async () => {
    set.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

beforeEach(async () => {
  setLanguage('es');
  await boot();
});
afterEach(async () => {
  await cleanup();
  mounted = null;
  unbind();
  s().resetPrefs();
  resetProductionSession();
  useVariablesUi.setState({ csv: EMPTY_CSV, extra: {} });
  vi.restoreAllMocks();
});

describe('paneles de filas y de capas del diálogo «Texto variable»', () => {
  it('escribir el rango, empezar en la primera elegida y poner la potencia de una capa guarda los ajustes y NO envía nada', async () => {
    const startJob = vi.spyOn(api, 'startJob');
    load(variableDoc());
    mounted = await mount(<VariablesContent titleId="t" />);

    await vi.waitFor(() => expect(input('Filas')).not.toBeNull());
    await typeInto(input('Filas')!, '3-5');
    await vi.waitFor(() => expect(s().doc.variable_text?.row_filter).toBe('3-5'));
    expect(document.body.textContent).toContain('Salen 3 de 5 filas (de la 3 a la 5).');

    await click(button('Empezar en la primera elegida')!);
    expect(s().doc.variable_text?.csv_row).toBe(2);

    // La potencia de la capa sale de la columna; la fila actual (Eva, 50) se ve de antemano.
    const power = [...document.querySelectorAll('input')].find((i) => i.placeholder.startsWith('Fija:'))!;
    await typeInto(power, '{csv:Potencia}');
    await vi.waitFor(() => expect(s().doc.variable_text?.layer_vars).toEqual([{ color: layerColor, power: '{csv:Potencia}', speed: '' }]));
    expect(document.body.textContent).toContain('Fila actual: 50 %');

    // Nada de esto envía ni abre el diálogo de inicio: solo cambia ajustes del documento.
    expect(startJob).not.toHaveBeenCalled();
    expect(s().dialog).toBeNull();
    expect(s().jobState).toBe('idle');
  });

  it('un rango mal escrito y un valor de capa fuera de rango se avisan en el diálogo', async () => {
    load(variableDoc({ csv_row: 4 }));
    mounted = await mount(<VariablesContent titleId="t" />);
    await vi.waitFor(() => expect(input('Filas')).not.toBeNull());
    await typeInto(input('Filas')!, '9-12');
    await vi.waitFor(() => expect(document.body.textContent).toContain('La fila 12 no existe'));

    // Con el rango bien, la capa que toma la velocidad como potencia: 800 en 0 a 100 %.
    await typeInto(input('Filas')!, '');
    const power = [...document.querySelectorAll('input')].find((i) => i.placeholder.startsWith('Fija:'))!;
    await typeInto(power, '{csv:Velocidad}');
    // 800 en la potencia está fuera de 0 a 100: se avisa, no se recorta.
    await vi.waitFor(() => expect(document.body.textContent).toMatch(/vale 800 y debe estar entre 0 y 100 %/));
    expect(describeViolations(await audit(mounted.host))).toEqual([]);
  });
});

describe('ningún camino nuevo envía sin el diálogo de inicio', () => {
  it('el diálogo de inicio dice cuántas piezas salen y de qué filas; solo confirmarlo envía, con la capa resuelta', async () => {
    const startJob = vi.spyOn(api, 'startJob');
    const base = variableDoc({ row_filter: '2-4', csv_row: 0, layer_vars: [{ color: '', power: '{csv:Potencia}', speed: '' }] });
    const doc = { ...base, variable_text: { ...base.variable_text!, layer_vars: [{ color: layerColor, power: '{csv:Potencia}', speed: '' }] } };
    load(doc);
    await s().computePreview();

    // Pedir el inicio abre el diálogo; todavía no se envía nada.
    s().requestStart();
    await vi.waitFor(() => expect(s().previewStatus).toBe('ready'));
    expect(s().dialog).toEqual({ kind: 'start' });
    expect(startJob).not.toHaveBeenCalled();

    mounted = await mount(<StartJobDialog />);
    await vi.waitFor(() => expect(document.querySelector('[data-testid="variable-pieces"]')).not.toBeNull());
    const note = document.querySelector('[data-testid="variable-pieces"]')!.textContent!;
    expect(note).toContain('este trabajo graba 1 pieza.');
    expect(note).toContain('Fila 2 del CSV.');
    expect(note).toContain('quedan 3 por grabar');
    expect(startJob).not.toHaveBeenCalled();

    await click(button('Iniciar trabajo')!);
    await vi.waitFor(() => expect(startJob).toHaveBeenCalledTimes(1));
    const sent = startJob.mock.calls[0]![0] as { doc: Document };
    // La potencia de la capa es la de la fila 2 (35), no la de la capa guardada.
    expect(sent.doc.layers.find((l) => l.color === layerColor)!.power).toBe(35);
    expect(s().doc.layers.find((l) => l.color === layerColor)!.power).toBe(sampleLayers()[0]!.power);
    // Terminó bien: la fila avanza a la siguiente elegida (la 3).
    await vi.waitFor(() => expect(s().doc.variable_text?.csv_row).toBe(2));
  });

  it('un trabajo que pide más filas de las que quedan avisa y el botón de iniciar queda apagado', async () => {
    const startJob = vi.spyOn(api, 'startJob');
    // Dos copias por fila: el trabajo pide 2 filas y el rango 2-2 solo tiene una.
    const base = variableDoc({ row_filter: '2' });
    const two: Document = {
      ...base,
      objects: [...base.objects, { ...base.objects[base.objects.length - 1]!, id: 'label2', kind: { type: 'text', ...textKind('{csv:Nombre@1}') } }],
    };
    load(two);
    await s().computePreview();
    s().requestStart();
    mounted = await mount(<StartJobDialog />);
    await vi.waitFor(() => expect(document.querySelector('[data-testid="variable-pieces"]')?.textContent).toContain('solo quedan 1'));
    await vi.waitFor(() => expect(s().previewStatus).toBe('error'));
    expect((button('Iniciar trabajo') as HTMLButtonElement).disabled).toBe(true);
    await click(button('Iniciar trabajo')!);
    expect(startJob).not.toHaveBeenCalled();
  });

  it('un valor de capa que no sirve bloquea el envío aunque se confirme el diálogo', async () => {
    const startJob = vi.spyOn(api, 'startJob');
    const bad: CsvTable = { ...TABLE, rows: [['Ana', 'mucha', '1000']] };
    vi.spyOn(api, 'readCsv').mockResolvedValue(bad);
    const doc = variableDoc({ csv_row: 0 });
    load({ ...doc, variable_text: { ...doc.variable_text!, layer_vars: [{ color: layerColor, power: '{csv:Potencia}', speed: '' }] } });
    await s().confirmStart();
    await vi.waitFor(() => expect(String(s().jobError ?? '')).toMatch(/«mucha» no es un número/));
    expect(startJob).not.toHaveBeenCalled();
  });
});
