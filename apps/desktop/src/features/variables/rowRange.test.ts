import { beforeEach, describe, expect, it } from 'vitest';
import { mockTextOutline } from '@/api/mock/text';
import { makeLayer } from '@/lib/layers';
import type { CsvTable, DesignObject, Document, LayerSettings, TextObject, VariableText } from '@/api/types';
import { setLanguage } from '@/i18n';
import { advanceSettings, atCsvEnd, jobSpans } from './advance';
import { checkData } from './check';
import { copiesPerRow } from './copies';
import { DEFAULT_VARIABLE_TEXT } from './defaults';
import { resolveDocForOutput, VariableError } from './jobResolve';
import { hasLayerVars, sameColor, withLayerVar } from './layerVars';
import { jobPlan } from './plan';
import { makeContext, resolveTemplate } from './resolve';
import { nextRow, parseRowSpec, prevRow, rowAt, rowsRemaining, selectRows } from './rows';

const NOW = new Date(2025, 8, 3, 14, 5, 9);

/** 6 filas: la 4 sin Nombre, la 5 con potencia vacía, la 6 con potencia fuera de rango. */
const TABLE: CsvTable = {
  headers: ['Nombre', 'Potencia', 'Velocidad'],
  rows: [
    ['Ana', '20', '1000'],
    ['Luis', '35,5', '1200'],
    ['Eva', '50', '1500'],
    ['', '60', '900'],
    ['Iván', '', '800'],
    ['Zoe', '140', '700'],
  ],
  delimiter: ',',
};

const RED = '#ff0000';
const vtOf = (patch: Partial<VariableText> = {}): VariableText => ({
  ...DEFAULT_VARIABLE_TEXT,
  csv_path: '/d/t.csv',
  sources: [{ name: 't', path: '/d/t.csv', on_short: 'repeat' }],
  ...patch,
});
const textKind = (text: string): TextObject => ({
  text, font_family: 'Arial', bold: false, italic: false, size_mm: 10, letter_spacing_mm: 0,
  line_spacing: 1.2, align: 'left', on_path: null, outline: [],
});
const textObj = (id: string, text: string): DesignObject => ({
  id, layer: RED, transform: [1, 0, 0, 1, 0, 0], locked: false, hidden: false, group: null, kind: { type: 'text', ...textKind(text) },
});
const layer = (patch: Partial<LayerSettings> = {}): LayerSettings => makeLayer(RED, 'Corte', { speed: 500, power: 10, ...patch });
const doc = (objects: DesignObject[], vt: Partial<VariableText> = {}, layers: LayerSettings[] = [layer()]): Document => ({
  version: 2, objects, layers, device_id: null, variable_text: vtOf(vt),
});

const deps = (table: CsvTable = TABLE) => {
  const warnings: string[][] = [];
  return {
    warnings,
    deps: {
      api: () => ({
        textOutline: async ({ text, path }: { text: TextObject; path: unknown }) => mockTextOutline(text, path as never),
        readCsv: async () => table,
        probeImages: async () => [],
        generateCode: async () => {
          throw new Error('sin códigos');
        },
      }),
      fonts: async () => [],
      now: () => NOW,
      warn: (m: string[]) => warnings.push(m),
    },
  };
};

beforeEach(() => setLanguage('es'));

describe('filas elegidas: texto del rango', () => {
  it('lee un rango, una lista, rangos abiertos y deja las filas en orden y sin repetir', () => {
    expect(parseRowSpec('5-20', 30)).toEqual({ ok: true, rows: Array.from({ length: 16 }, (_, i) => i + 4) });
    expect(parseRowSpec('3, 7, 9-12', 30)).toEqual({ ok: true, rows: [2, 6, 8, 9, 10, 11] });
    expect(parseRowSpec('12-9, 3', 30)).toMatchObject({ ok: false, error: { code: 'reversed' } });
    expect(parseRowSpec('28-', 30)).toEqual({ ok: true, rows: [27, 28, 29] });
    expect(parseRowSpec('-3', 30)).toEqual({ ok: true, rows: [0, 1, 2] });
    expect(parseRowSpec('2;2, 1-3', 30)).toEqual({ ok: true, rows: [0, 1, 2] });
    expect(parseRowSpec('   ', 30)).toEqual({ ok: true, rows: null });
  });

  it('rechaza lo que no se entiende, el cero y las filas que no existen (nada se recorta en silencio)', () => {
    expect(parseRowSpec('hola', 30)).toMatchObject({ ok: false, error: { code: 'syntax', detail: 'hola' } });
    expect(parseRowSpec('-', 30)).toMatchObject({ ok: false, error: { code: 'syntax' } });
    expect(parseRowSpec('0', 30)).toMatchObject({ ok: false, error: { code: 'zero' } });
    expect(parseRowSpec('0-3', 30)).toMatchObject({ ok: false, error: { code: 'zero' } });
    expect(parseRowSpec('31', 30)).toMatchObject({ ok: false, error: { code: 'beyond', detail: '31' } });
    expect(parseRowSpec('25-99', 30)).toMatchObject({ ok: false, error: { code: 'beyond' } });
    expect(parseRowSpec('40-', 30)).toMatchObject({ ok: false, error: { code: 'beyond' } });
    // Sin tabla solo se revisa la sintaxis.
    expect(parseRowSpec('5-20', null)).toEqual({ ok: true, rows: null });
    expect(parseRowSpec('x', null)).toMatchObject({ ok: false });
  });

  it('salta las filas con la columna vacía y avisa de una columna que no existe o de que no queda ninguna', () => {
    expect(selectRows({ row_filter: '', skip_empty: 'Nombre' }, TABLE)).toEqual({ ok: true, rows: [0, 1, 2, 4, 5] });
    expect(selectRows({ row_filter: '3-6', skip_empty: 'nombre' }, TABLE)).toEqual({ ok: true, rows: [2, 4, 5] });
    expect(selectRows({ row_filter: '', skip_empty: 'Color' }, TABLE)).toMatchObject({ ok: false, error: { code: 'noColumn' } });
    expect(selectRows({ row_filter: '4', skip_empty: 'Nombre' }, TABLE)).toMatchObject({ ok: false, error: { code: 'empty' } });
    expect(selectRows({ row_filter: '', skip_empty: '' }, TABLE)).toEqual({ ok: true, rows: null });
  });

  it('avanza por la lista: la fila actual fuera de ella salta a la siguiente elegida', () => {
    const rows = [2, 6, 8, 9];
    expect(rowAt(rows, 0, 0)).toBe(2);
    expect(rowAt(rows, 6, 2)).toBe(9);
    expect(rowAt(rows, 7, 0)).toBe(8);
    expect(rowAt(rows, 9, 1)).toBeNull();
    expect(rowAt(null, 4, 3)).toBe(7);
    expect(nextRow(rows, 6)).toBe(8);
    expect(nextRow(rows, 9)).toBeNull();
    expect(prevRow(rows, 6)).toBe(2);
    expect(prevRow(rows, 2)).toBeNull();
    expect(rowsRemaining(rows, 6, 30)).toBe(3);
    expect(rowsRemaining(null, 6, 30)).toBe(24);
  });
});

describe('filas elegidas: resolución', () => {
  const ctx = (patch: Partial<VariableText>) => makeContext(vtOf(patch), TABLE, NOW, 'es');

  it('cada paso @N toma la siguiente fila elegida y {fila} da el número real', () => {
    const c = ctx({ row_filter: '2, 4-6', csv_row: 0 });
    expect(resolveTemplate('{csv:Nombre}|{fila}', c).text).toBe('Luis|2');
    expect(resolveTemplate('{csv:Nombre@1}|{fila@1}', c).text).toBe('|4');
    expect(resolveTemplate('{csv:Nombre@2}|{fila@2}', c).text).toBe('Iván|5');
  });

  it('pasada la última fila elegida se acaba el rango y el texto no sale', () => {
    const c = ctx({ row_filter: '2-3' });
    const r = resolveTemplate('{csv:Nombre@2}', c);
    expect(r.issues).toMatchObject([{ code: 'rangeEnd', detail: '2-3' }]);
  });

  it('un rango mal escrito o que no existe bloquea cualquier variable del CSV', () => {
    expect(resolveTemplate('{csv:Nombre}', ctx({ row_filter: 'abc' })).issues[0]).toMatchObject({ code: 'rowFilter' });
    expect(resolveTemplate('{csv:Nombre}', ctx({ row_filter: '9-12' })).issues[0]).toMatchObject({ code: 'rowFilter' });
  });

  it('al enviar graba solo las filas elegidas; el documento guardado no cambia', async () => {
    const f = deps();
    const d = doc([textObj('a', '{csv:Nombre}'), textObj('b', '{csv:Nombre@1}')], { row_filter: '2-3', csv_row: 0 });
    const out = await resolveDocForOutput(d, f.deps);
    const outlineOf = (id: string) => {
      const k = out.objects.find((o) => o.id === id)!.kind;
      return k.type === 'text' ? k.outline.length : 0;
    };
    // El contorno se regenera con la fila 2 (Luis) y la fila 3 (Eva): los dos textos tienen contorno.
    expect(outlineOf('a')).toBeGreaterThan(0);
    expect(outlineOf('b')).toBeGreaterThan(0);
    expect(d.variable_text?.row_filter).toBe('2-3');
  });

  it('el envío se bloquea si el trabajo pide más filas de las que quedan en el rango', async () => {
    const f = deps();
    const d = doc([textObj('a', '{csv:Nombre}'), textObj('b', '{csv:Nombre@1}'), textObj('c', '{csv:Nombre@2}')], { row_filter: '2-3' });
    await expect(resolveDocForOutput(d, f.deps)).rejects.toThrow(/filas elegidas \(2-3\)/);
  });

  it('un rango que ya no cabe en el CSV (el archivo cambió) bloquea con el motivo', async () => {
    const short: CsvTable = { ...TABLE, rows: TABLE.rows.slice(0, 3) };
    const f = deps(short);
    await expect(resolveDocForOutput(doc([textObj('a', '{csv:Nombre}')], { row_filter: '5-6' }), f.deps)).rejects.toThrow(/La fila 6 no existe/);
  });
});

describe('filas elegidas: avance y plan del trabajo', () => {
  it('después de un trabajo la fila pasa a la siguiente elegida y, al acabar, pasa del final', () => {
    const vt = vtOf({ csv_row: 1, row_filter: '2, 4-5' });
    const picked = selectRows(vt, TABLE);
    const rows = picked.ok ? picked.rows : null;
    expect(rows).toEqual([1, 3, 4]);
    expect(advanceSettings(vt, { serial: 1, row: 1 }, 6, rows).csv_row).toBe(3);
    expect(advanceSettings({ ...vt, csv_row: 3 }, { serial: 1, row: 2 }, 6, rows).csv_row).toBe(6);
    expect(advanceSettings({ ...vt, csv_row: 4 }, { serial: 1, row: 1 }, 6, rows).csv_row).toBe(6);
    expect(atCsvEnd({ ...vt, csv_row: 6 }, 6, rows)).toBe(true);
    // Fuera de la lista por detrás de la última elegida: también cuenta como fin del rango.
    expect(atCsvEnd({ ...vt, csv_row: 5 }, 6, rows)).toBe(true);
    expect(atCsvEnd({ ...vt, csv_row: 3 }, 6, rows)).toBe(false);
  });

  it('sin rango el avance es el de siempre', () => {
    expect(advanceSettings(vtOf({ csv_row: 1 }), { serial: 1, row: 3 }, 6).csv_row).toBe(4);
    expect(advanceSettings(vtOf({ csv_row: 5 }), { serial: 1, row: 3 }, 6).csv_row).toBe(6);
  });

  it('«una copia por fila» y el plan cuentan las piezas y las filas que salen', () => {
    const d = doc([textObj('a', '{csv:Nombre}')], { row_filter: '2, 4-6', csv_row: 1 });
    const copies = copiesPerRow(d, ['a'], { count: 3, cols: 3, gap: 5 }).doc;
    expect(jobSpans(copies)).toEqual({ serial: 1, row: 3 });
    const plan = jobPlan(copies, TABLE)!;
    expect(plan).toMatchObject({ pieces: 3, firstRow: 2, lastRow: 5, selected: 4, remaining: 4, short: false, error: null, filter: '2, 4-6' });
  });

  it('el plan avisa cuando pide más piezas que filas quedan o el rango está mal', () => {
    const d = doc([textObj('a', '{csv:Nombre}')], { row_filter: '2, 4-6', csv_row: 4 });
    const four = copiesPerRow(d, ['a'], { count: 4, cols: 2, gap: 5 }).doc;
    expect(jobPlan(four, TABLE)).toMatchObject({ pieces: 4, remaining: 2, short: true, lastRow: null });
    expect(jobPlan(doc([textObj('a', '{csv:Nombre}')], { row_filter: 'zz' }), TABLE)).toMatchObject({ error: { code: 'syntax' } });
    expect(jobPlan(doc([textObj('a', 'fijo')]), TABLE)).toBeNull();
    // Solo serie: piezas pero ninguna fila.
    expect(jobPlan(doc([textObj('a', '{serie}')]), TABLE)).toMatchObject({ pieces: 1, usesRows: false, firstRow: null });
  });

  it('«Revisar datos» mira solo las filas elegidas', async () => {
    const all = await checkData(doc([textObj('a', '{csv:Nombre}')]), { main: TABLE, extra: {} }, { probeImages: async () => [] });
    expect(all.rows).toBe(6);
    expect(all.problems.map((p) => p.row)).toEqual([4]);
    const only = await checkData(doc([textObj('a', '{csv:Nombre}')], { row_filter: '1-3' }), { main: TABLE, extra: {} }, { probeImages: async () => [] });
    expect(only.rows).toBe(3);
    expect(only.problemRows).toBe(0);
    const skipped = await checkData(doc([textObj('a', '{csv:Nombre}')], { skip_empty: 'Nombre' }), { main: TABLE, extra: {} }, { probeImages: async () => [] });
    expect(skipped.rows).toBe(5);
    expect(skipped.problemRows).toBe(0);
  });
});

describe('ajustes de capa desde el CSV', () => {
  const withVars = (power: string, speed: string, vt: Partial<VariableText> = {}, layers: LayerSettings[] = [layer()]) =>
    doc([textObj('a', '{csv:Nombre}')], { layer_vars: [{ color: RED, power, speed }], ...vt }, layers);
  const layerOf = (d: Document) => d.layers[0]!;

  it('toma potencia y velocidad de la fila actual (coma decimal incluida) y deja lo demás igual', async () => {
    const f = deps();
    const out = await resolveDocForOutput(withVars('{csv:Potencia}', '{csv:Velocidad}', { csv_row: 1 }), f.deps);
    expect(layerOf(out).power).toBe(35.5);
    expect(layerOf(out).speed).toBe(1200);
    expect(layerOf(out).passes).toBe(1);
  });

  it('un valor fijo o solo una de las dos variables también vale; la otra queda como estaba', async () => {
    const out = await resolveDocForOutput(withVars('45', ''), deps().deps);
    expect(layerOf(out).power).toBe(45);
    expect(layerOf(out).speed).toBe(500);
  });

  it('sin textos variables, las capas variables igual se resuelven (y se piden las columnas)', async () => {
    const reads: unknown[] = [];
    const f = deps();
    const d: Document = { ...doc([], { layer_vars: [{ color: RED.toUpperCase(), power: '{csv:Potencia}', speed: '' }] }) };
    expect(hasLayerVars(d)).toBe(true);
    const api = f.deps.api();
    const out = await resolveDocForOutput(d, { ...f.deps, api: () => ({ ...api, readCsv: async (a) => (reads.push(a), TABLE) }) });
    expect(layerOf(out).power).toBe(20);
    expect(reads).toEqual([{ path: '/d/t.csv', required: ['Potencia'] }]);
  });

  it('una celda vacía bloquea el envío y dice la fila y la capa', async () => {
    const d = withVars('{csv:Potencia}', '', { csv_row: 4 });
    const err = await resolveDocForOutput(d, deps().deps).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(VariableError);
    expect((err as VariableError).message).toMatch(/fila 5.*potencia.*capa Corte.*necesita un número/);
  });

  it('un valor que no es número bloquea el envío', async () => {
    const table: CsvTable = { ...TABLE, rows: [['Ana', 'alta', '1000']] };
    const err = await resolveDocForOutput(withVars('{csv:Potencia}', ''), deps(table).deps).catch((e: unknown) => e);
    expect((err as VariableError).message).toMatch(/«alta» no es un número/);
  });

  it('un valor fuera de los límites NO se recorta: bloquea el envío', async () => {
    const power = await resolveDocForOutput(withVars('{csv:Potencia}', '', { csv_row: 5 }), deps().deps).catch((e: unknown) => e);
    expect((power as VariableError).message).toMatch(/fila 6.*potencia.*vale 140.*entre 0 y 100 %.*No se recorta/);
    const table: CsvTable = { ...TABLE, rows: [['Ana', '20', '0'], ['Ana', '20', '70000']] };
    const zero = await resolveDocForOutput(withVars('', '{csv:Velocidad}'), deps(table).deps).catch((e: unknown) => e);
    expect((zero as VariableError).message).toMatch(/velocidad.*vale 0.*entre 1 y 60000 mm\/min/);
    const big = await resolveDocForOutput(withVars('', '{csv:Velocidad}', { csv_row: 1 }), deps(table).deps).catch((e: unknown) => e);
    expect((big as VariableError).message).toMatch(/vale 70000/);
  });

  it('la potencia por debajo de la mínima de la capa bloquea el envío', async () => {
    const d = withVars('{csv:Potencia}', '', {}, [layer({ min_power: 30 })]);
    const err = await resolveDocForOutput(d, deps().deps).catch((e: unknown) => e);
    expect((err as VariableError).message).toMatch(/por debajo de su potencia mínima \(30 %\)/);
  });

  it('la columna que no existe bloquea el envío', async () => {
    const table: CsvTable = { ...TABLE, headers: ['Nombre'] };
    const f = deps(table);
    const err = await resolveDocForOutput(withVars('{csv:Potencia}', ''), f.deps).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(VariableError);
  });

  it('con varias filas en un trabajo, valores distintos van en capas derivadas y valores iguales comparten la capa (ver layerCopies.test.ts)', async () => {
    const d = (vt: Partial<VariableText>) => {
      const base = doc([textObj('a', '{csv:Nombre}')], { layer_vars: [{ color: RED, power: '{csv:Potencia}', speed: '' }], ...vt });
      return copiesPerRow(base, ['a'], { count: 2, cols: 2, gap: 5 }).doc;
    };
    const diff = await resolveDocForOutput(d({ csv_row: 0 }), deps().deps);
    expect(diff.layers.map((l) => l.power)).toEqual([20, 35.5]);
    const same: CsvTable = { ...TABLE, rows: [['Ana', '25', '1'], ['Eva', '25', '1']] };
    const out = await resolveDocForOutput(d({ csv_row: 0 }), deps(same).deps);
    expect(out.layers).toHaveLength(1);
    expect(layerOf(out).power).toBe(25);
  });

  it('respeta las filas elegidas al tomar el valor de la capa', async () => {
    const out = await resolveDocForOutput(withVars('{csv:Potencia}', '', { row_filter: '2-3', csv_row: 0 }), deps().deps);
    expect(layerOf(out).power).toBe(35.5);
  });

  it('«Revisar datos» lista las filas con potencia o velocidad que no sirve', async () => {
    const r = await checkData(withVars('{csv:Potencia}', '{csv:Velocidad}'), { main: TABLE, extra: {} }, { probeImages: async () => [] });
    expect(r.problems.map((p) => p.row)).toEqual([4, 5, 6]);
    expect(r.problems.find((p) => p.row === 5)!.messages.join(' ')).toMatch(/necesita un número/);
    expect(r.problems.find((p) => p.row === 6)!.messages.join(' ')).toMatch(/entre 0 y 100/);
  });

  it('withLayerVar crea, cambia y quita la entrada de una capa sin importar mayúsculas del color', () => {
    const one = withLayerVar([], RED, { power: '{csv:Potencia}' });
    expect(one).toEqual([{ color: RED, power: '{csv:Potencia}', speed: '' }]);
    const both = withLayerVar(one, RED.toUpperCase(), { speed: '{csv:Velocidad}' });
    expect(both).toHaveLength(1);
    expect(both[0]).toMatchObject({ power: '{csv:Potencia}', speed: '{csv:Velocidad}' });
    expect(withLayerVar(withLayerVar(both, RED, { power: '' }), RED, { speed: '  ' })).toEqual([]);
    expect(sameColor('#FF0000', '#ff0000')).toBe(true);
  });

  it('una capa que ya no existe no cuenta', () => {
    expect(hasLayerVars(doc([], { layer_vars: [{ color: '#00ff00', power: '5', speed: '' }] }))).toBe(false);
    expect(hasLayerVars(doc([], { layer_vars: [{ color: RED, power: '', speed: '' }] }))).toBe(false);
  });
});
