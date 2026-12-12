// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import type { CsvTable, DesignObject, Document, TextObject } from '@/api/types';
import { isTextObject } from '@/features/text/signature';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount, type Mounted } from '@/test/dom';
import { EMPTY_CSV, useVariablesUi } from './context';
import { DEFAULT_VARIABLE_TEXT } from './defaults';
import { VariablesContent } from './VariablesDialog';

const s = () => useStore.getState();

const TABLE: CsvTable = {
  headers: ['Nombre', 'Cliente'],
  rows: [['Ana', 'Casa A'], ['Luis', 'Casa B'], ['Eva', 'Casa C'], ['Iván', 'Casa D']],
  delimiter: ',',
};

const textKind = (text: string): TextObject => ({
  text, font_family: 'Arial', bold: false, italic: false, size_mm: 6, letter_spacing_mm: 0,
  line_spacing: 1.2, align: 'left', on_path: null, outline: [],
});
const label = (id: string, text: string): DesignObject => ({
  id, layer: '#ff0000', transform: [1, 0, 0, 1, 20, 20], locked: false, hidden: false, group: null,
  kind: { type: 'text', ...textKind(text) },
});
const textOf = (id: string) => {
  const o = s().doc.objects.find((x) => x.id === id)!;
  return isTextObject(o) ? o.kind.text : '';
};

let api: MockApi;
let mounted: Mounted | null = null;

function load(patch: Partial<Document['variable_text']> = {}, objects: DesignObject[] = [label('a', '{csv:Nombre}'), label('b', 'Para {csv:Nombre}')]): void {
  const doc: Document = {
    ...emptyDocument(),
    objects,
    variable_text: { ...DEFAULT_VARIABLE_TEXT, csv_path: '/d/t.csv', sources: [{ name: 't', path: '/d/t.csv', on_short: 'repeat' }], ...patch } as Document['variable_text'],
  };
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

beforeEach(() => {
  setLanguage('es');
  api = createMockApi({ latencyMs: 0, statusIntervalMs: 20, minJobMs: 50, jobSpeedup: 1e6 });
  vi.spyOn(api, 'readCsv').mockResolvedValue(TABLE);
  setApi(api);
});
afterEach(async () => {
  await cleanup();
  mounted = null;
  useVariablesUi.setState({ csv: EMPTY_CSV, extra: {} });
  vi.restoreAllMocks();
});

describe('diálogo «Texto variable»: filas hechas', () => {
  it('marcar la fila actual la señala en la tabla, se puede quitar y «saltar hechas» cambia qué filas salen', async () => {
    load({ csv_row: 1 });
    mounted = await mount(<VariablesContent titleId="t" />);
    await click(button('Marcar la fila actual como hecha')!);
    expect(s().doc.variable_text?.done_rows).toEqual([1]);
    expect(document.body.textContent).toContain('1 fila marcada como hecha.');
    expect(document.querySelectorAll('.vt-table [aria-label="Hecha"]').length).toBe(1);

    // Con «saltar hechas» sale todo menos esa fila.
    const skip = [...document.querySelectorAll('label')].find((l) => l.textContent?.includes('Saltar las filas hechas'))!.querySelector('input')!;
    await click(skip);
    expect(s().doc.variable_text?.skip_done).toBe(true);
    expect(document.body.textContent).toContain('Salen 3 de 4 filas');

    // Quitar la marca de la fila actual y luego todas.
    await click(button('Quitar la marca de la fila actual')!);
    expect(s().doc.variable_text?.done_rows).toEqual([]);
    await click(button('Marcar la fila actual como hecha')!);
    await click(button('Quitar todas las marcas')!);
    expect(s().doc.variable_text?.done_rows).toEqual([]);
    // Todo se deshace paso a paso: el último cambio fue quitar las marcas.
    s().undo();
    expect(s().doc.variable_text?.done_rows).toEqual([1]);
  });

  it('con todas las filas hechas el diálogo lo dice y no sale ninguna', async () => {
    load({ skip_done: true, done_rows: [0, 1, 2, 3] });
    mounted = await mount(<VariablesContent titleId="t" />);
    expect(document.body.textContent).toContain('Todas las filas elegidas ya están marcadas como hechas');
  });
});

describe('diálogo «Texto variable»: buscar y reemplazar, y hornear', () => {
  it('la vista previa dice cuántos cambian y aplicarlo es un solo paso de deshacer', async () => {
    load();
    mounted = await mount(<VariablesContent titleId="t" />);
    await vi.waitFor(() => expect(input('Buscar')).not.toBeNull());
    await typeInto(input('Buscar')!, '{csv:Nombre}');
    await typeInto(input('Reemplazar por')!, '{csv:Cliente}');
    expect(document.body.textContent).toContain('Cambian 2 plantillas (2 coincidencias).');
    // Todavía no se tocó el diseño.
    expect(textOf('a')).toBe('{csv:Nombre}');

    await click(button('Reemplazar todo')!);
    expect(textOf('a')).toBe('{csv:Cliente}');
    expect(textOf('b')).toBe('Para {csv:Cliente}');
    s().undo();
    expect(textOf('a')).toBe('{csv:Nombre}');
    expect(textOf('b')).toBe('Para {csv:Nombre}');
  });

  it('una columna que no existe se avisa en la vista previa', async () => {
    load();
    mounted = await mount(<VariablesContent titleId="t" />);
    await typeInto(input('Buscar')!, 'Nombre');
    await typeInto(input('Reemplazar por')!, 'Cargo');
    expect(document.body.textContent).toMatch(/no (se puede|se pueden) resolver/);
  });

  it('hornear la fila actual deja texto fijo (solo los elegidos si hay selección) y se deshace', async () => {
    load({ csv_row: 2 });
    s().select(['b']);
    mounted = await mount(<VariablesContent titleId="t" />);
    expect(document.body.textContent).toContain('Se hornean los 1 elegidos.');
    await click(button('Hornear la fila actual')!);
    expect(textOf('b')).toBe('Para Eva');
    expect(textOf('a')).toBe('{csv:Nombre}');
    s().undo();
    expect(textOf('b')).toBe('Para {csv:Nombre}');
  });

  it('el diálogo con los paneles nuevos no tiene fallas de accesibilidad', async () => {
    load({ done_rows: [0] });
    mounted = await mount(<VariablesContent titleId="t" />);
    expect(describeViolations(await audit(mounted.host))).toEqual([]);
  });
});
