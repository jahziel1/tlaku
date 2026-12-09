import { describe, expect, it } from 'vitest';
import { createOneEuro } from './oneEuro';

/** Ruido determinista de ±amp. */
function noise(seed: number) {
  let s = seed;
  return (amp: number) => {
    s = (s * 1664525 + 1013904223) % 4294967296;
    return (s / 4294967296 * 2 - 1) * amp;
  };
}

describe('filtro 1€', () => {
  it('la primera muestra pasa sin cambios', () => {
    const f = createOneEuro();
    expect(f.filter(12.5, -3, 0)).toEqual([12.5, -3]);
  });

  it('un punto quieto se queda quieto', () => {
    const f = createOneEuro();
    let p: [number, number] = [0, 0];
    for (let i = 0; i < 50; i++) p = f.filter(10, 20, i * 16);
    expect(p[0]).toBeCloseTo(10, 9);
    expect(p[1]).toBeCloseTo(20, 9);
  });

  it('reduce el temblor de un trazo muy lento', () => {
    const f = createOneEuro();
    const n = noise(7);
    let rawErr = 0;
    let filtErr = 0;
    for (let i = 0; i < 200; i++) {
      const t = i * 8;
      const ideal = 0.005 * i; // 0,6 px/s: casi quieto, con temblor de ±0,6 px
      const x = ideal + n(0.6);
      const [fx] = f.filter(x, 0, t);
      if (i >= 20) {
        rawErr += Math.abs(x - ideal);
        filtErr += Math.abs(fx - ideal);
      }
    }
    expect(filtErr).toBeLessThan(rawErr * 0.6);
  });

  it('con un trazo rápido sigue de cerca (retraso corto)', () => {
    const f = createOneEuro();
    let last = 0;
    for (let i = 0; i < 100; i++) [last] = f.filter(i * 10, 0, i * 8); // 1250 px/s
    expect(99 * 10 - last).toBeLessThan(40);
  });

  it('el mismo instante no da NaN ni infinitos', () => {
    const f = createOneEuro();
    f.filter(0, 0, 100);
    const p = f.filter(5, 5, 100);
    expect(Number.isFinite(p[0]) && Number.isFinite(p[1])).toBe(true);
  });

  it('reset olvida la historia', () => {
    const f = createOneEuro();
    f.filter(0, 0, 0);
    f.filter(100, 100, 16);
    f.reset();
    expect(f.filter(7, 8, 1000)).toEqual([7, 8]);
  });
});
