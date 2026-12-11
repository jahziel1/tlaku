import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { declaredParams, resolveValues } from './scriptDecl';

const example = (name: string) => readFileSync(new URL(`../../features/scripts/examples/${name}.tlakuscript`, import.meta.url), 'utf8');

describe('lectura simulada de los parámetros', () => {
  it('lee los tres ejemplos con los mismos parámetros que el motor real (9, 6 y 7)', () => {
    const grid = declaredParams(example('rejilla-numerada'));
    expect(grid.map((p) => p.key)).toEqual(['cols', 'rows', 'size', 'gap', 'start', 'x', 'y', 'cut', 'engrave']);
    expect(grid[0]).toMatchObject({ type: 'integer', default: 4, min: 1, max: 20, label_en: 'Columns' });
    expect(grid[2]).toMatchObject({ type: 'number', unit: 'mm', max: 200 });
    expect(declaredParams(example('texto-en-circulo'))).toHaveLength(6);
    const plates = declaredParams(example('placas-con-nombres'));
    expect(plates).toHaveLength(7);
    expect(plates[0]).toMatchObject({ type: 'list', default: ['Ana', 'Luis', 'Marta'], max_items: 40 });
  });

  it('tolera comentarios, comas finales, comillas en las claves y cadenas con llaves', () => {
    const src = `tlaku.script({ params: {
      // un comentario con { llave
      'a': { type: "bool", default: true, },
      b: { type: 'choice', label: 'B {x}', options: [{ value: 'u' }, { value: 'v', label: 'V' }], },
    }, run() {} })`;
    const p = declaredParams(src);
    expect(p.map((x) => x.key)).toEqual(['a', 'b']);
    expect(p[1]).toMatchObject({ type: 'choice', label: 'B {x}', default: 'u' });
  });

  it('sin parámetros, con expresiones o con un bloque roto no declara ninguno', () => {
    expect(declaredParams("tlaku.script({ name: 'a', run() {} })")).toEqual([]);
    expect(declaredParams('tlaku.script({ params: { a: { type: "number", default: 2 * 3 } } })')).toEqual([]);
    expect(declaredParams('tlaku.script({ params: { a: ')).toEqual([]);
  });

  it('valida y acota los valores como Rust', () => {
    const params = declaredParams(example('placas-con-nombres'));
    const ok = resolveValues(params, { names: '  Ana \n\n Luis ', height: 9999, text: 1 });
    expect(ok).toMatchObject({ values: { names: ['Ana', 'Luis'], height: 80, text: 2, margin: 4, cut: 'Corte' } });
    expect(resolveValues(params, { height: 'alto' })).toMatchObject({ error: expect.stringContaining('`height`') });
    const choice = declaredParams("tlaku.script({ params: { c: { type: 'choice', options: [{ value: 'a' }] } } })");
    expect(resolveValues(choice, { c: 'z' })).toMatchObject({ error: expect.stringContaining('options') });
    const text = declaredParams("tlaku.script({ params: { t: { type: 'text', max_length: 3 }, y: { type: 'layer', default: 'Corte' } } })");
    expect(resolveValues(text, { t: 'abcdef', y: '  ' })).toEqual({ values: { t: 'abc', y: 'Corte' } });
  });
});
