import { describe, expect, it } from 'vitest';
import type { ScriptParam } from '@/api/types';
import { clampNumber, defaultValues, fitsParam, localized, reconcileValues } from './paramValues';

const params: ScriptParam[] = [
  { key: 'n', label: 'N', type: 'number', default: 5, min: 1, max: 10 },
  { key: 'i', label: 'I', type: 'integer', default: 3, min: 0, max: 9 },
  { key: 't', label: 'T', type: 'text', default: 'hola', max_length: 20 },
  { key: 'l', label: 'L', type: 'list', default: ['a', 'b'], max_items: 5, max_length: 20 },
  { key: 'b', label: 'B', type: 'bool', default: true },
  { key: 'c', label: 'C', type: 'choice', default: 'x', options: [{ value: 'x', label: 'X' }, { value: 'y', label: 'Y' }] },
  { key: 'y', label: 'Y', type: 'layer', default: 'Corte' },
];

describe('valores del formulario de un script', () => {
  it('los valores por omisión son los declarados (y la lista es una copia)', () => {
    const d = defaultValues(params);
    expect(d).toEqual({ n: 5, i: 3, t: 'hola', l: ['a', 'b'], b: true, c: 'x', y: 'Corte' });
    (d.l as string[]).push('z');
    expect(params[3]).toMatchObject({ default: ['a', 'b'] });
  });

  it('un valor sirve solo si es del tipo del parámetro (y una opción, si existe)', () => {
    const [n, , t, l, b, c] = params as [ScriptParam, ScriptParam, ScriptParam, ScriptParam, ScriptParam, ScriptParam];
    expect([fitsParam(n, 4), fitsParam(n, '4'), fitsParam(n, NaN)]).toEqual([true, false, false]);
    expect([fitsParam(t, 'a'), fitsParam(t, 3)]).toEqual([true, false]);
    expect([fitsParam(l, ['a']), fitsParam(l, [1]), fitsParam(l, 'a')]).toEqual([true, false, false]);
    expect([fitsParam(b, false), fitsParam(b, 'no')]).toEqual([true, false]);
    expect([fitsParam(c, 'y'), fitsParam(c, 'z')]).toEqual([true, false]);
  });

  it('al releer la declaración se conserva lo que sirve y lo demás vuelve a su valor por omisión', () => {
    const current = { n: 7, i: 'no es número', t: 'mío' };
    const remembered = { i: 8, l: ['uno'], c: 'borrada' };
    const v = reconcileValues(params, current, remembered);
    expect(v).toMatchObject({ n: 7, i: 8, t: 'mío', l: ['uno'], b: true, c: 'x', y: 'Corte' });
    expect(Object.keys(v)).toEqual(params.map((p) => p.key));
  });

  it('acota un número como lo hace Rust (el entero se redondea)', () => {
    const n = params[0] as Extract<ScriptParam, { type: 'number' }>;
    const i = params[1] as Extract<ScriptParam, { type: 'integer' }>;
    expect([clampNumber(n, 0), clampNumber(n, 99), clampNumber(n, 2.5)]).toEqual([1, 10, 2.5]);
    expect([clampNumber(i, 4.6), clampNumber(i, -3), clampNumber(i, 50)]).toEqual([5, 0, 9]);
  });

  it('elige el texto del idioma de la interfaz y vuelve al original si no hay traducción', () => {
    expect(localized('en', 'Rejilla', 'Grid')).toBe('Grid');
    expect(localized('en', 'Rejilla')).toBe('Rejilla');
    expect(localized('es', 'Rejilla', 'Grid')).toBe('Rejilla');
  });
});
