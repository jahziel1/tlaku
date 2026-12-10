import { describe, expect, it } from 'vitest';
import type { Point } from '../types';
import { mockRecognizeShape } from './recognize';

const ring = (n: number, f: (a: number) => Point): Point[] => Array.from({ length: n }, (_, i) => f((2 * Math.PI * i) / (n - 1)));

describe('recognizeShape simulado', () => {
  it('reconoce un círculo con algo de ruido', () => {
    const pts = ring(60, (a) => [50 + 20 * Math.cos(a) + (Math.sin(a * 7) > 0 ? 0.2 : -0.2), 50 + 20 * Math.sin(a)]);
    const r = mockRecognizeShape({ points: pts })!;
    expect(r.kind).toBe('circle');
    expect(r.rx).toBeCloseTo(20, 0);
    expect(r.center[0]).toBeCloseTo(50, 0);
    expect(r.closed).toBe(true);
  });

  it('reconoce una recta abierta', () => {
    const pts: Point[] = Array.from({ length: 30 }, (_, i) => [i * 2, 10 + i * 1 + (i % 2 ? 0.1 : -0.1)]);
    const r = mockRecognizeShape({ points: pts })!;
    expect(r.kind).toBe('line');
    expect(r.vertices).toHaveLength(2);
    expect(r.closed).toBe(false);
  });

  it('endereza un rectángulo casi recto', () => {
    const edge = (a: Point, b: Point): Point[] => Array.from({ length: 12 }, (_, i) => [a[0] + ((b[0] - a[0]) * i) / 12, a[1] + ((b[1] - a[1]) * i) / 12]);
    const tilt = (p: Point): Point => [p[0] * Math.cos(0.03) - p[1] * Math.sin(0.03), p[0] * Math.sin(0.03) + p[1] * Math.cos(0.03)];
    const pts = [...edge([0, 0], [60, 0]), ...edge([60, 0], [60, 30]), ...edge([60, 30], [0, 30]), ...edge([0, 30], [0, 0]), [0, 0] as Point].map(tilt);
    const r = mockRecognizeShape({ points: pts })!;
    expect(r.kind).toBe('rect');
    expect(r.rotation_deg).toBe(0);
    expect(Math.max(r.rx, r.ry)).toBeCloseTo(30, 0);
    expect(r.vertices).toHaveLength(4);
  });

  it('devuelve null para un trazo corto, diminuto o que no se parece a nada', () => {
    expect(mockRecognizeShape({ points: [[0, 0], [1, 1], [2, 2]] })).toBeNull();
    expect(mockRecognizeShape({ points: Array.from({ length: 20 }, (_, i): Point => [i * 0.01, 0]) })).toBeNull();
    const zig: Point[] = Array.from({ length: 40 }, (_, i) => [i * 2, i % 2 ? 20 : 0]);
    expect(mockRecognizeShape({ points: zig })).toBeNull();
  });
});
