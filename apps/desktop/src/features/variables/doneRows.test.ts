import { beforeEach, describe, expect, it } from 'vitest';
import type { CsvTable, DesignObject, Document, TextObject, VariableText } from '@/api/types';
import { isTextObject } from '@/features/text/signature';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { advanceAfterJob } from './advance';
import { bakeObjects } from './bake';
import { EMPTY_CSV, useVariablesUi } from './context';
import { DEFAULT_VARIABLE_TEXT } from './defaults';
import { cleanRows, isDone, jobRows, markRows, unmarkRows } from './done';
import { planReplace, replaceInDocument, replaceText } from './replace';
import { makeContext } from './resolve';
import { selectRows } from './rows';

const NOW = new Date(2025, 8, 3, 14, 5, 9);

const TABLE: CsvTable = {
  headers: ['Nombre', 'Potencia'],
  rows: [['Ana', '20'], ['Luis', '30'], ['Eva', '40'], ['Iván', '50'], ['Zoe', '60']],
  delimiter: ',',
};

const bigTable = (n: number): CsvTable => ({
  headers: ['Nombre', 'Potencia'],
  rows: Array.from({ length: n }, (_, i) => [`N${i}`, String(i % 100)]),
  delimiter: ',',
});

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
  id, layer: '#ff0000', transform: [1, 0, 0, 1, 0, 0], locked: false, hidden: false, group: null,
  kind: { type: 'text', ...textKind(text) },
});
const docOf = (objects: DesignObject[], vt: Partial<VariableText> = {}): Document => ({
  version: 2, objects, layers: [], device_id: null, variable_text: vtOf(vt),
});
const textOf = (d: Document, id: string): string => {
  const o = d.objects.find((x) => x.id === id)!;
  return isTextObject(o) ? o.kind.text : '';
};
const loadCsv = (table: CsvTable) => useVariablesUi.setState({ csv: { path: '/d/t.csv', table, error: null, loading: false }, extra: {} });
const s = () => useStore.getState();

beforeEach(() => {
  setLanguage('es');
  useVariablesUi.setState({ csv: EMPTY_CSV, extra: {} });
});

describe('filas hechas: listas', () => {
  it('marcar y quitar mantienen la lista ordenada y sin repetir, y devuelven la misma si no cambia', () => {
    const a = markRows([], [5, 2, 2, 9]);
    expect(a).toEqual([2, 5, 9]);
    expect(markRows(a, [5])).toBe(a);
    expect(markRows(a, [3, 10])).toEqual([2, 3, 5, 9, 10]);
    expect(unmarkRows(a, [5, 77])).toEqual([2, 9]);
    expect(unmarkRows(a, [77])).toBe(a);
    expect(cleanRows([3, -1, 1.5, 3, 0])).toEqual([0, 3]);
    expect(isDone({ done_rows: a as number[] }, 5)).toBe(true);
    expect(isDone({ done_rows: a as number[] }, 4)).toBe(false);
  });

  it('las filas de un trabajo van por la lista elegida y se descartan las que no existen', () => {
    expect(jobRows(1, 3, null, 10)).toEqual([1, 2, 3]);
    expect(jobRows(8, 3, null, 10)).toEqual([8, 9]);
    expect(jobRows(1, 2, [0, 4, 7], 10)).toEqual([4, 7]);
    expect(jobRows(0, 0, null, 10)).toEqual([0]);
  });
});

describe('filas hechas: selección', () => {
  it('con «saltar hechas» salen solo las no marcadas, también dentro de un rango', () => {
    const r = selectRows({ row_filter: '', skip_empty: '', skip_done: true, done_rows: [0, 2] }, TABLE);
    expect(r).toEqual({ ok: true, rows: [1, 3, 4] });
    const ranged = selectRows({ row_filter: '2-4', skip_empty: '', skip_done: true, done_rows: [1] }, TABLE);
    expect(ranged).toEqual({ ok: true, rows: [2, 3] });
  });

  it('sin la opción las marcas no cambian nada; sin tabla tampoco', () => {
    expect(selectRows({ row_filter: '', skip_empty: '', skip_done: false, done_rows: [0, 1] }, TABLE)).toEqual({ ok: true, rows: null });
    expect(selectRows({ row_filter: '', skip_empty: '', skip_done: true, done_rows: [0, 1] }, null)).toEqual({ ok: true, rows: null });
  });

  it('si todas están hechas se avisa con un error propio (y el envío se bloquea)', () => {
    const r = selectRows({ row_filter: '', skip_empty: '', skip_done: true, done_rows: [0, 1, 2, 3, 4] }, TABLE);
    expect(r).toMatchObject({ ok: false, error: { code: 'allDone' } });
    const ctx = makeContext(vtOf({ skip_done: true, done_rows: [0, 1, 2, 3, 4] }), TABLE, NOW, 'es');
    expect(ctx.rowsError).toBeTruthy();
  });

  it('con miles de filas la selección y el avance cuestan poco', () => {
    const table = bigTable(100_000);
    const done = Array.from({ length: 60_000 }, (_, i) => i * 1);
    const t0 = performance.now();
    const r = selectRows({ row_filter: '', skip_empty: '', skip_done: true, done_rows: done }, table);
    const t1 = performance.now();
    expect(r.ok && r.rows?.length).toBe(40_000);
    expect(r.ok && r.rows?.[0]).toBe(60_000);
    const merged = markRows(done, Array.from({ length: 20_000 }, (_, i) => 60_000 + i));
    const t2 = performance.now();
    expect(merged.length).toBe(80_000);
    expect(t1 - t0).toBeLessThan(1500);
    expect(t2 - t1).toBeLessThan(1500);
  });
});

describe('filas hechas: al terminar un trabajo', () => {
  it('marca las filas que grabó, avanza y todo se deshace en un solo paso', () => {
    s().replaceDocument(docOf([textObj('a', '{csv:Nombre}'), textObj('b', '{csv:Nombre@1}')], { csv_row: 1 }), null);
    loadCsv(TABLE);
    expect(advanceAfterJob(useStore)).toBe(true);
    expect(s().doc.variable_text).toMatchObject({ csv_row: 3, done_rows: [1, 2] });
    s().undo();
    expect(s().doc.variable_text).toMatchObject({ csv_row: 1, done_rows: [] });
  });

  it('con una selección de filas marca las de la lista y no las intermedias', () => {
    s().replaceDocument(docOf([textObj('a', '{csv:Nombre}'), textObj('b', '{csv:Nombre@1}')], { row_filter: '1, 3, 5' }), null);
    loadCsv(TABLE);
    advanceAfterJob(useStore);
    expect(s().doc.variable_text?.done_rows).toEqual([0, 2]);
    expect(s().doc.variable_text?.csv_row).toBe(4);
  });

  it('también marca con el avance automático apagado, y entonces la fila actual no se mueve', () => {
    s().replaceDocument(docOf([textObj('a', '{csv:Nombre}')], { advance_after_job: false, serial: 9 }), null);
    loadCsv(TABLE);
    expect(advanceAfterJob(useStore)).toBe(true);
    expect(s().doc.variable_text).toMatchObject({ csv_row: 0, serial: 9, done_rows: [0] });
    // Repetir el mismo trabajo no cambia nada: ya estaba marcada.
    expect(advanceAfterJob(useStore)).toBe(false);
  });

  it('un trabajo que no lee filas del CSV (solo serie) no marca nada', () => {
    s().replaceDocument(docOf([textObj('a', 'N° {serie}')]), null);
    loadCsv(TABLE);
    advanceAfterJob(useStore);
    expect(s().doc.variable_text?.done_rows).toEqual([]);
  });

  it('con «saltar hechas» la fila siguiente es la próxima sin marcar', () => {
    s().replaceDocument(docOf([textObj('a', '{csv:Nombre}')], { skip_done: true, done_rows: [1, 2], csv_row: 0 }), null);
    loadCsv(TABLE);
    advanceAfterJob(useStore);
    // Grabó la 0; las 1 y 2 estaban hechas: sigue en la 3.
    expect(s().doc.variable_text).toMatchObject({ csv_row: 3, done_rows: [0, 1, 2] });
  });

  it('las filas pasan por todas las filas de un CSV de 50 000 sin tardar', () => {
    const table = bigTable(50_000);
    s().replaceDocument(docOf([textObj('a', '{csv:Nombre}')], { skip_done: true }), null);
    loadCsv(table);
    const t0 = performance.now();
    for (let i = 0; i < 40; i++) advanceAfterJob(useStore);
    expect(performance.now() - t0).toBeLessThan(5000);
    expect(s().doc.variable_text).toMatchObject({ csv_row: 40 });
    expect(s().doc.variable_text?.done_rows).toEqual(Array.from({ length: 40 }, (_, i) => i));
  });
});

describe('buscar y reemplazar en bloque', () => {
  const doc = () =>
    docOf(
      [textObj('a', '{csv:Nombre}'), textObj('b', 'Hola {csv:Nombre} y {csv:nombre}'), textObj('fijo', 'Nombre fijo')],
      { layer_vars: [{ color: '#ff0000', power: '{csv:Nombre}', speed: '' }] },
    );

  it('cuenta lo que cambia sin tocar nada: solo textos con variables y campos de capa', () => {
    const plan = planReplace(doc(), { find: '{csv:Nombre}', replace: '{csv:Cliente}', matchCase: false });
    expect(plan.objects).toBe(2);
    expect(plan.layers).toBe(1);
    expect(plan.occurrences).toBe(4); // a:1, b:2 (sin distinguir mayúsculas), potencia:1
    expect(planReplace(doc(), { find: '{csv:Nombre}', replace: 'x', matchCase: true }).occurrences).toBe(3);
    expect(planReplace(doc(), { find: '', replace: 'x', matchCase: false }).changes).toEqual([]);
    expect(planReplace(doc(), { find: 'zzz', replace: 'x', matchCase: false }).changes).toEqual([]);
  });

  it('el reemplazo es literal: los signos de expresiones regulares y el $ no significan nada', () => {
    expect(replaceText('a.b.c', { find: '.', replace: '$&', matchCase: true })).toEqual({ text: 'a$&b$&c', count: 2 });
    expect(replaceText('(x)', { find: '(x)', replace: '[y]', matchCase: true }).text).toBe('[y]');
  });

  it('aplicarlo cambia textos y capas y es un solo paso de deshacer; lo fijo no se toca', () => {
    s().replaceDocument(doc(), null);
    s().applyDocChange('variables.history.replace', (d) => replaceInDocument(d, { find: '{csv:Nombre}', replace: '{csv:Cliente}', matchCase: false }));
    const d = s().doc;
    expect(textOf(d, 'a')).toBe('{csv:Cliente}');
    expect(textOf(d, 'b')).toBe('Hola {csv:Cliente} y {csv:Cliente}');
    expect(textOf(d, 'fijo')).toBe('Nombre fijo');
    expect(d.variable_text?.layer_vars[0]!.power).toBe('{csv:Cliente}');
    s().undo();
    expect(textOf(s().doc, 'a')).toBe('{csv:Nombre}');
    expect(s().doc.variable_text?.layer_vars[0]!.power).toBe('{csv:Nombre}');
  });

  it('avisa cuántas plantillas nuevas no se podrían resolver con la fila actual', () => {
    const ctx = makeContext(vtOf(), TABLE, NOW, 'es');
    const plan = planReplace(doc(), { find: 'Nombre', replace: 'Cliente', matchCase: true }, ctx);
    expect(plan.changes.filter((c) => c.issues > 0).length).toBe(plan.changes.length);
    const ok = planReplace(doc(), { find: 'Nombre', replace: 'Potencia', matchCase: true }, ctx);
    expect(ok.changes.every((c) => c.issues === 0)).toBe(true);
  });

  it('miles de objetos se reemplazan de una vez', () => {
    const many = docOf(Array.from({ length: 5000 }, (_, i) => textObj(`t${i}`, `{csv:Nombre} ${i}`)));
    const t0 = performance.now();
    const out = replaceInDocument(many, { find: 'Nombre', replace: 'Cliente', matchCase: true });
    expect(performance.now() - t0).toBeLessThan(2000);
    expect(textOf(out, 't4999')).toBe('{csv:Cliente} 4999');
    expect(replaceInDocument(many, { find: 'zzz', replace: '', matchCase: true })).toBe(many);
  });
});

describe('hornear a texto fijo', () => {
  const ctxAt = (row: number) => makeContext(vtOf({ csv_row: row, serial: 7, serial_digits: 4 }), TABLE, NOW, 'es');

  it('deja el texto con los valores de la fila actual, sin variables', () => {
    const d = docOf([textObj('a', 'Para {csv:Nombre} N° {serie}'), textObj('b', '{csv:Nombre@1}'), textObj('fijo', 'Hola')]);
    const r = bakeObjects(d, null, ctxAt(2));
    expect(r.baked).toEqual(['a', 'b']);
    expect(textOf(r.doc, 'a')).toBe('Para Eva N° 0007');
    expect(textOf(r.doc, 'b')).toBe('Iván');
    expect(textOf(r.doc, 'fijo')).toBe('Hola');
  });

  it('solo hornea los elegidos y deja como estaban los que no se pueden resolver', () => {
    const d = docOf([textObj('a', '{csv:Nombre}'), textObj('b', '{csv:NoExiste}'), textObj('c', '{csv:Nombre}')]);
    const some = bakeObjects(d, ['a', 'b'], ctxAt(0));
    expect(some.baked).toEqual(['a']);
    expect(some.skipped.map((x) => x.id)).toEqual(['b']);
    expect(textOf(some.doc, 'a')).toBe('Ana');
    expect(textOf(some.doc, 'b')).toBe('{csv:NoExiste}');
    expect(textOf(some.doc, 'c')).toBe('{csv:Nombre}');
    // Se acabó el CSV: nada se hornea.
    const end = bakeObjects(d, ['a'], ctxAt(9));
    expect(end.baked).toEqual([]);
    expect(end.doc).toBe(d);
  });

  it('las llaves que vienen del dato quedan escapadas para no confundirse con una plantilla', () => {
    const table: CsvTable = { headers: ['x'], rows: [['a{b}c']], delimiter: ',' };
    const r = bakeObjects(docOf([textObj('a', '{csv:x}')]), null, makeContext(vtOf(), table, NOW, 'es'));
    expect(textOf(r.doc, 'a')).toBe('a{{b}}c');
    // Resolver el texto horneado devuelve el mismo dato.
    const again = makeContext(vtOf(), table, NOW, 'es');
    expect(bakeObjects(r.doc, null, again).baked).toEqual([]); // ya no tiene variables
  });

  it('es un solo paso de deshacer', () => {
    s().replaceDocument(docOf([textObj('a', '{csv:Nombre}'), textObj('b', '{serie}')], { csv_row: 1 }), null);
    s().applyDocChange('variables.history.bake', (d) => bakeObjects(d, null, makeContext(d.variable_text, TABLE, NOW, 'es')).doc);
    expect(textOf(s().doc, 'a')).toBe('Luis');
    expect(textOf(s().doc, 'b')).toBe('1');
    s().undo();
    expect(textOf(s().doc, 'a')).toBe('{csv:Nombre}');
    expect(textOf(s().doc, 'b')).toBe('{serie}');
  });

  it('miles de objetos se hornean de una vez', () => {
    const many = docOf(Array.from({ length: 5000 }, (_, i) => textObj(`t${i}`, `{csv:Nombre@${i % 3}}`)));
    const t0 = performance.now();
    const r = bakeObjects(many, null, ctxAt(0));
    expect(performance.now() - t0).toBeLessThan(3000);
    expect(r.baked.length).toBe(5000);
    expect(textOf(r.doc, 't1')).toBe('Luis');
  });
});
