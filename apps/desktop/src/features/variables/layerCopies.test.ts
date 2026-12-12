import { beforeEach, describe, expect, it } from 'vitest';
import { mockTextOutline } from '@/api/mock/text';
import { makeLayer } from '@/lib/layers';
import type { CsvTable, DesignObject, Document, LayerSettings, TextObject, VariableText } from '@/api/types';
import { setLanguage } from '@/i18n';
import { jobSpans } from './advance';
import { copiesPerRow } from './copies';
import { DEFAULT_VARIABLE_TEXT } from './defaults';
import { resolveDocForOutput, VariableError } from './jobResolve';

/** Potencia y velocidad distintas en las filas 1 a 3; la 4 repite la 1; la 5 vacía; la 6 fuera de rango. */
const TABLE: CsvTable = {
  headers: ['Nombre', 'Potencia', 'Velocidad'],
  rows: [
    ['Ana', '20', '1000'],
    ['Luis', '35,5', '1200'],
    ['Eva', '50', '1500'],
    ['Zoe', '20', '1000'],
    ['Iván', '', '800'],
    ['Mia', '140', '700'],
  ],
  delimiter: ',',
};

const RED = '#ff0000';
const BLUE = '#0000ff';
const textKind = (text: string): TextObject => ({
  text, font_family: 'Arial', bold: false, italic: false, size_mm: 10, letter_spacing_mm: 0,
  line_spacing: 1.2, align: 'left', on_path: null, outline: [],
});
const base = (id: string, layer: string, kind: DesignObject['kind']): DesignObject => ({
  id, layer, transform: [1, 0, 0, 1, 0, 0], locked: false, hidden: false, group: null, kind,
});
const textObj = (id: string, text: string, layer = RED): DesignObject => base(id, layer, { type: 'text', ...textKind(text) });
const rectObj = (id: string, layer = RED): DesignObject =>
  base(id, layer, { type: 'vector', paths: [[{ type: 'move_to', to: [0, 0] }, { type: 'line_to', to: [10, 0] }, { type: 'line_to', to: [10, 5] }, { type: 'close' }]] });
const layer = (patch: Partial<LayerSettings> = {}): LayerSettings => makeLayer(RED, 'Grabado', { speed: 500, power: 10, passes: 2, air: true, ...patch });
const docOf = (objects: DesignObject[], vt: Partial<VariableText>, layers: LayerSettings[] = [layer()]): Document => ({
  version: 2,
  objects,
  layers,
  device_id: null,
  variable_text: {
    ...DEFAULT_VARIABLE_TEXT,
    csv_path: '/d/t.csv',
    sources: [{ name: 't', path: '/d/t.csv', on_short: 'repeat' }],
    layer_vars: [{ color: RED, power: '{csv:Potencia}', speed: '' }],
    ...vt,
  },
});
const deps = (table: CsvTable = TABLE) => ({
  api: () => ({
    textOutline: async ({ text, path }: { text: TextObject; path: unknown }) => mockTextOutline(text, path as never),
    readCsv: async () => table,
    probeImages: async () => [],
    generateCode: async () => {
      throw new Error('sin códigos');
    },
  }),
  fonts: async () => [],
  now: () => new Date(2025, 8, 3, 14, 5, 9),
  warn: () => undefined,
});
/** Un diseño con `count` copias por fila de las piezas dadas. */
const copies = (objects: DesignObject[], count: number, vt: Partial<VariableText> = {}, layers?: LayerSettings[]): Document => {
  const d = docOf(objects, vt, layers);
  return copiesPerRow(d, objects.map((o) => o.id), { count, cols: count, gap: 5 }).doc;
};
const layerOf = (d: Document, id: string): LayerSettings => d.layers.find((l) => l.color === d.objects.find((o) => o.id === id)!.layer)!;

beforeEach(() => setLanguage('es'));

describe('potencia distinta por copia', () => {
  it('tres filas con tres potencias: una capa por valor, cada copia en la suya y la primera en la original', async () => {
    const src = copies([textObj('a', '{csv:Nombre}')], 3);
    const out = await resolveDocForOutput(src, deps());
    expect(out.layers).toHaveLength(3);
    expect(out.layers.map((l) => l.power)).toEqual([20, 35.5, 50]);
    expect(out.layers[0]!.color).toBe(RED);
    expect(new Set(out.layers.map((l) => l.color)).size).toBe(3);
    expect(out.objects.map((o) => layerOf(out, o.id).power)).toEqual([20, 35.5, 50]);
    expect(out.objects[0]!.layer).toBe(RED);
    // El resto de los ajustes de la capa se heredan tal cual.
    for (const l of out.layers) expect(l).toMatchObject({ speed: 500, passes: 2, air: true });
    expect(out.layers[1]!.name).toBe('Grabado (35.5 %)');
    // El documento del usuario no cambia.
    expect(src.layers).toHaveLength(1);
    expect(src.objects.every((o) => o.layer === RED)).toBe(true);
  });

  it('las filas con el mismo valor comparten capa', async () => {
    // Filas 1 a 4: 20, 35.5, 50 y 20.
    const src = copies([textObj('a', '{csv:Nombre}')], 4);
    const out = await resolveDocForOutput(src, deps());
    expect(out.layers.map((l) => l.power)).toEqual([20, 35.5, 50]);
    expect(out.objects.map((o) => layerOf(out, o.id).power)).toEqual([20, 35.5, 50, 20]);
    expect(out.objects[3]!.layer).toBe(RED);
    const same: CsvTable = { ...TABLE, rows: [['A', '25', '1'], ['B', '25', '1'], ['C', '25', '1']] };
    const one = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 3), deps(same));
    expect(one.layers).toHaveLength(1);
    expect(one.layers[0]!.power).toBe(25);
    expect(one.objects.every((o) => o.layer === RED)).toBe(true);
  });

  it('también la velocidad, sola o con la potencia', async () => {
    const src = copies([textObj('a', '{csv:Nombre}')], 3, { layer_vars: [{ color: RED, power: '', speed: '{csv:Velocidad}' }] });
    const out = await resolveDocForOutput(src, deps());
    expect(out.layers.map((l) => [l.power, l.speed])).toEqual([[10, 1000], [10, 1200], [10, 1500]]);
    const both = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 2, { layer_vars: [{ color: RED, power: '{csv:Potencia}', speed: '{csv:Velocidad}' }] }), deps());
    expect(both.layers.map((l) => [l.power, l.speed])).toEqual([[20, 1000], [35.5, 1200]]);
    expect(both.layers[1]!.name).toBe('Grabado (35.5 %, 1200 mm/min)');
  });

  it('un objeto fijo de la copia (sin variables) va con su copia', async () => {
    const src = copies([textObj('a', '{csv:Nombre}'), rectObj('r')], 3);
    const out = await resolveDocForOutput(src, deps());
    expect(out.objects.map((o) => [o.id, layerOf(out, o.id).power])).toEqual([
      ['a', 20], ['r', 20], ['a-1', 35.5], ['r-1', 35.5], ['a-2', 50], ['r-2', 50],
    ]);
  });

  it('una pieza fija copiada tres veces recibe tres potencias', async () => {
    const out = await resolveDocForOutput(copies([rectObj('r')], 3), deps());
    expect(out.objects.map((o) => layerOf(out, o.id).power)).toEqual([20, 35.5, 50]);
  });

  it('solo se parten las capas con valores; las demás y sus objetos quedan como están', async () => {
    const other = makeLayer(BLUE, 'Corte', { speed: 300, power: 80 });
    const src = copies([textObj('a', '{csv:Nombre}'), rectObj('c', BLUE)], 3, {}, [layer(), other]);
    const out = await resolveDocForOutput(src, deps());
    expect(out.layers.filter((l) => l.color === BLUE)).toHaveLength(1);
    expect(out.objects.filter((o) => o.id.startsWith('c')).every((o) => o.layer === BLUE)).toBe(true);
    expect(out.layers.map((l) => l.name)).toEqual(['Grabado', 'Grabado (35.5 %)', 'Grabado (50 %)', 'Corte']);
  });

  it('las capas derivadas siguen a la original en el orden forzado y las demás se corren', async () => {
    const other = makeLayer(BLUE, 'Corte', { speed: 300, power: 80, order: 2 });
    const src = copies([textObj('a', '{csv:Nombre}'), rectObj('c', BLUE)], 3, {}, [layer({ order: 1 }), other]);
    const out = await resolveDocForOutput(src, deps());
    expect(out.layers.map((l) => [l.name, l.order])).toEqual([['Grabado', 1], ['Grabado (35.5 %)', 2], ['Grabado (50 %)', 3], ['Corte', 4]]);
    // Sin orden forzado quedan sin orden y juntas en el orden de las copias.
    const free = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 3), deps());
    expect(free.layers.every((l) => l.order === null)).toBe(true);
  });

  it('un color derivado nunca choca con otro usado en capas u objetos', async () => {
    const src = copies([textObj('a', '{csv:Nombre}')], 3, {}, [layer(), makeLayer('#ff0001', 'Otra', {})]);
    src.objects.push(rectObj('x', '#ff0002'));
    const out = await resolveDocForOutput(src, deps());
    const colors = out.layers.map((l) => l.color.toLowerCase());
    expect(new Set(colors).size).toBe(colors.length);
    expect(colors).not.toContain('#ff0002');
    expect(colors.filter((c) => c !== '#ff0001' && c !== RED)).toHaveLength(2);
  });

  it('los límites siguen bloqueando, con la fila y la capa', async () => {
    const empty = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 2, { csv_row: 4 }), deps()).catch((e: unknown) => e);
    expect(empty).toBeInstanceOf(VariableError);
    expect((empty as VariableError).message).toMatch(/fila 5.*potencia.*capa Grabado.*necesita un número/);
    const second = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 3, { csv_row: 3 }), deps()).catch((e: unknown) => e);
    expect((second as VariableError).message).toMatch(/fila 5/);
    const big = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 2, { csv_row: 5 }), deps()).catch((e: unknown) => e);
    expect((big as VariableError).message).toMatch(/fila 6.*potencia.*vale 140.*entre 0 y 100 %/);
    const below = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}')], 3, {}, [layer({ min_power: 30 })]), deps()).catch((e: unknown) => e);
    expect((below as VariableError).message).toMatch(/fila 1.*por debajo de su potencia mínima \(30 %\)/);
  });

  it('un dato malo en una copia que no tiene objetos en esa capa no bloquea', async () => {
    // La copia 2 solo tiene un objeto en la capa de corte: la de grabado no lee su fila.
    const other = makeLayer(BLUE, 'Corte', { speed: 300, power: 80 });
    const d = docOf([textObj('a', '{csv:Nombre}'), rectObj('c', BLUE), rectObj('c-1', BLUE)], { csv_row: 4, copy_marks: [{ id: 'c-1', row: 1 }] }, [layer(), other]);
    const bad: CsvTable = { ...TABLE, rows: [...TABLE.rows.slice(0, 4), ['A', '30', '1'], ['B', 'x', '1']] };
    const out = await resolveDocForOutput(d, deps(bad));
    expect(out.layers.find((l) => l.color === RED)!.power).toBe(30);
    expect(out.layers).toHaveLength(2);
  });

  describe('objetos sin copia conocida', () => {
    /** Un objeto pegado a mano: sin variables de fila y sin marca. */
    const orphan = (): DesignObject => rectObj('suelto');

    it('con valores distintos entre copias bloquea y dice la capa y cuántos objetos', async () => {
      const src = copies([textObj('a', '{csv:Nombre}')], 3);
      const withOrphan: Document = { ...src, objects: [...src.objects, orphan(), { ...orphan(), id: 'suelto-2' }] };
      const err = await resolveDocForOutput(withOrphan, deps()).catch((e: unknown) => e);
      expect(err).toBeInstanceOf(VariableError);
      expect((err as VariableError).message).toMatch(/capa Grabado.*2 de sus objetos no tienen una copia conocida.*Una copia por fila.*otra capa/);
      setLanguage('en');
      const en = await resolveDocForOutput(withOrphan, deps()).catch((e: unknown) => e);
      expect((en as VariableError).message).toMatch(/Layer Grabado.*2 of its objects have no known copy.*One copy per row.*another layer/);
    });

    it('con un solo valor en todo el trabajo no bloquea: no hay ambigüedad', async () => {
      const same: CsvTable = { ...TABLE, rows: [['A', '25', '1'], ['B', '25', '1'], ['C', '25', '1']] };
      const src = copies([textObj('a', '{csv:Nombre}')], 3);
      const out = await resolveDocForOutput({ ...src, objects: [...src.objects, orphan()] }, deps(same));
      expect(out.layers).toHaveLength(1);
      expect(out.layers[0]!.power).toBe(25);
    });

    it('con una sola copia en el trabajo no bloquea: todo es la copia 1', async () => {
      const d = docOf([textObj('a', '{csv:Nombre}'), orphan()], {});
      const out = await resolveDocForOutput(d, deps());
      expect(out.layers).toHaveLength(1);
      expect(out.layers[0]!.power).toBe(20);
    });

    it('los objetos que la copia marca (también los fijos de la copia 1) no cuentan como desconocidos', async () => {
      const out = await resolveDocForOutput(copies([textObj('a', '{csv:Nombre}'), rectObj('r')], 3), deps());
      expect(out.layers).toHaveLength(3);
    });
  });

  it('las copias sin variables también gastan su fila en el trabajo', () => {
    expect(jobSpans(copies([rectObj('r')], 3)).row).toBe(3);
    // Sin ajustes de capa desde el CSV nada cambia.
    expect(jobSpans(copies([rectObj('r')], 3, { layer_vars: [] })).row).toBe(1);
  });

  it('copiar de nuevo conserva las marcas y quita las de objetos que ya no existen', () => {
    const once = copies([textObj('a', '{csv:Nombre}')], 2);
    expect(once.variable_text!.copy_marks).toEqual([{ id: 'a', row: 0 }, { id: 'a-1', row: 1 }]);
    const stale: Document = { ...once, variable_text: { ...once.variable_text!, copy_marks: [...once.variable_text!.copy_marks, { id: 'borrado', row: 7 }] } };
    const twice = copiesPerRow(stale, ['a'], { count: 2, cols: 2, gap: 5 }).doc;
    expect(twice.variable_text!.copy_marks.map((m) => m.id).sort()).toEqual(['a', 'a-1', 'a-2']);
  });
});
