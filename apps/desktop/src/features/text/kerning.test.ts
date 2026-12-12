import { describe, expect, it } from 'vitest';
import type { TextKerning } from '@/api/types';
import { mockTextOutline } from '@/api/mock/text';
import { kernSlots, kernValue, kerningCount, kerningText, MAX_KERN_GAPS, withKerning } from './kerning';
import { paramsKey } from './signature';
import type { TextObject } from '@/api/types';

const slotsOf = (text: string, uppercase = false) => kernSlots({ text, uppercase }).slots;

describe('huecos de kerning', () => {
  it('numera los caracteres sobre el texto entero y se salta los espacios', () => {
    // a0 v1 e2 salto3 b4 c5: el hueco entre «e» y «b» no existe (hay un salto en medio).
    const slots = slotsOf('AVE\nbc');
    expect(slots.map((s) => [s.index, s.before + s.after])).toEqual([[1, 'AV'], [2, 'VE'], [5, 'bc']]);
    expect(slotsOf('a b')).toEqual([]);
  });

  it('cuenta igual que el motor: \\r\\n como un salto, tabulador como cuatro espacios, mayúsculas', () => {
    expect(kerningText({ text: 'a\r\nb\tc', uppercase: false })).toBe('a\nb    c');
    expect(slotsOf('ab', true).map((s) => s.before + s.after)).toEqual(['AB']);
    // Un carácter fuera del plano básico cuenta como uno solo.
    expect(slotsOf('😀a')[0]).toMatchObject({ index: 1, before: '😀', after: 'a' });
  });

  it('ofrece un número acotado de huecos y avisa', () => {
    const r = kernSlots({ text: 'x'.repeat(MAX_KERN_GAPS + 20), uppercase: false });
    expect(r.slots).toHaveLength(MAX_KERN_GAPS);
    expect(r.truncated).toBe(true);
  });
});

describe('edición del kerning', () => {
  const slot = slotsOf('AVAV')[0]!; // hueco 1, par «AV»
  const second = slotsOf('AVAV')[2]!; // hueco 3, par «AV»

  it('un hueco guarda su valor y el cero explícito lo mantiene si hay regla por par', () => {
    const one = withKerning(undefined, slot, -80, false);
    expect(one).toEqual({ pairs: [], gaps: [{ index: 1, value: -80 }] });
    expect(kernValue(one, slot)).toBe(-80);
    expect(kernValue(one, second)).toBe(0);
    // Sin regla por par, volver a 0 quita el ajuste y no deja el campo en el documento.
    expect(withKerning(one, slot, 0, false)).toBeUndefined();
  });

  it('una regla por par vale para todas las apariciones y quita el ajuste del hueco', () => {
    const start: TextKerning = { pairs: [], gaps: [{ index: 1, value: 50 }] };
    const byPair = withKerning(start, slot, -40, true)!;
    expect(byPair).toEqual({ pairs: [{ pair: 'AV', value: -40 }], gaps: [] });
    expect(kernValue(byPair, slot)).toBe(-40);
    expect(kernValue(byPair, second)).toBe(-40);
    // Un hueco puede salirse de la regla (incluso a 0) y un valor igual al del par no se guarda.
    const exception = withKerning(byPair, second, 0, false)!;
    expect(exception.gaps).toEqual([{ index: 3, value: 0 }]);
    expect(kernValue(exception, second)).toBe(0);
    expect(kernValue(exception, slot)).toBe(-40);
    expect(withKerning(byPair, second, -40, false)).toEqual(byPair);
    expect(kerningCount(exception)).toBe(2);
    // Quitar la regla (valor 0 por par) la borra.
    expect(withKerning(byPair, slot, 0, true)).toBeUndefined();
  });
});

describe('contorno y firma', () => {
  const base = (patch: Partial<TextObject> = {}): TextObject => ({
    text: 'AVAV', font_family: 'Helvetica Neue', bold: false, italic: false, size_mm: 10, letter_spacing_mm: 0,
    line_spacing: 1.2, align: 'left', on_path: null, outline: [], ...patch,
  });
  const xs = (t: TextObject) => mockTextOutline(t, null).paths.map((p) => (p[0]!.type === 'move_to' ? p[0]!.to[0] : NaN));

  it('un texto sin ajustes ni dirección no cambia de firma (un documento viejo no se regenera)', () => {
    expect(paramsKey(base())).toBe(paramsKey(base({ direction: undefined, kerning: undefined })));
    expect(paramsKey(base())).not.toBe(paramsKey(base({ direction: 'rtl' })));
    expect(paramsKey(base())).not.toBe(paramsKey(base({ kerning: { pairs: [], gaps: [{ index: 1, value: 10 }] } })));
  });

  it('el modo simulado mueve las letras con el kerning y escribe al revés en derecha a izquierda', () => {
    const plain = xs(base());
    const kerned = xs(base({ kerning: { pairs: [{ pair: 'AV', value: 100 }], gaps: [] } }));
    // +100‰ de 10 mm = 1 mm por cada «AV» (índices 1 y 3).
    expect(kerned[0]).toBeCloseTo(plain[0]!);
    expect(kerned[1]! - plain[1]!).toBeCloseTo(1);
    expect(kerned[2]! - plain[2]!).toBeCloseTo(1);
    expect(kerned[3]! - plain[3]!).toBeCloseTo(2);
    // Hebreo: el hueco entre las dos letras se ensancha igual aunque se escriba al revés.
    const he = (gaps: TextKerning['gaps']) => xs(base({ text: 'אב', kerning: { pairs: [], gaps } }));
    const [h0, h1] = he([]);
    const [k0, k1] = he([{ index: 1, value: 100 }]);
    expect(k1! - k0! - (h1! - h0!)).toBeCloseTo(1);
  });
});
