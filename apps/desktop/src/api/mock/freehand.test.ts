import { describe, expect, it } from 'vitest';
import { lineObj } from '@/features/canvas/testUtil';
import type { FreehandOptions, Point } from '../types';
import { mockFreehandFit } from './freehand';

const OPTS: FreehandOptions = { tolerance: 0.2, close_tolerance: 0, join_tolerance: 0, snap_angles: false };
const line = (n: number, f: (i: number) => Point): Point[] => Array.from({ length: n }, (_, i) => f(i));

describe('freehandFit simulado', () => {
  it('reduce los puntos de una recta con ruido y conserva los extremos', () => {
    const pts = line(100, (i) => [i, 10 + (i % 2 ? 0.03 : -0.03)]);
    const r = mockFreehandFit({ points: pts, neighbors: [], options: OPTS })!;
    expect(r.closed).toBe(false);
    expect(r.nodes).toBe(2);
  });

  it('un punto no es un trazo', () => {
    expect(mockFreehandFit({ points: [[1, 1], [1, 1.01]], neighbors: [], options: OPTS })).toBeNull();
  });

  it('cierra, endereza y une como el motor', () => {
    const loop = line(60, (i) => [30 + 20 * Math.cos((i * 2 * Math.PI * 0.99) / 59), 30 + 20 * Math.sin((i * 2 * Math.PI * 0.99) / 59)]);
    expect(mockFreehandFit({ points: loop, neighbors: [], options: { ...OPTS, close_tolerance: 3 } })!.closed).toBe(true);
    expect(mockFreehandFit({ points: loop, neighbors: [], options: OPTS })!.closed).toBe(false);

    const tilted = line(50, (i) => [i * 2, i * 0.1]);
    const snapped = mockFreehandFit({ points: tilted, neighbors: [], options: { ...OPTS, snap_angles: true } })!;
    const [a, b] = snapped.path;
    expect(a!.type === 'move_to' && b!.type === 'line_to' && a.to[1] === b.to[1]).toBe(true);

    const flat = line(50, (i) => [i * 2, 5]);
    const joined = mockFreehandFit({ points: flat, neighbors: [lineObj('n', [99.5, 5.5], [130, 5.5])], options: { ...OPTS, join_tolerance: 2 } })!;
    expect(joined.joined_end).toBe(true);
    expect(joined.joined_start).toBe(false);
    const last = joined.path[joined.path.length - 1]!;
    expect(last.type === 'line_to' && last.to).toEqual([99.5, 5.5]);
  });
});
