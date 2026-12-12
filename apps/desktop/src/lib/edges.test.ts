import { describe, expect, it } from 'vitest';
import type { DesignObject } from '@/api/types';
import { polylineBez, type BezPath } from './bezpath';
import { rectObject } from '@/test/edgeObjects';
import { contourEdges, edgeChoices, editableForEdges, isHole, objectSubpaths, splitSubpaths } from './edges';

describe('aristas de un objeto', () => {
  it('numeran igual que el motor: 0 abajo, 1 derecha, 2 arriba y 3 izquierda (el cierre), en coordenadas de documento', () => {
    const subs = objectSubpaths(rectObject('a', 10, 5, 60, 40));
    expect(subs).toHaveLength(1);
    const edges = contourEdges(subs[0]!)!;
    // Los mismos números que `edge_numbering_matches_the_interface` en Rust.
    expect(edges.map((e) => [...e.from, ...e.to])).toEqual([
      [10, 5, 70, 5],
      [70, 5, 70, 45],
      [70, 45, 10, 45],
      [10, 45, 10, 5],
    ]);
    expect(edges.map((e) => e.length)).toEqual([60, 40, 60, 40]);
    expect(edges.every((e) => e.straight)).toBe(true);
  });

  it('el cierre explícito no cuenta como otra arista y las curvas no son rectas', () => {
    const explicit: BezPath = [
      { type: 'move_to', to: [0, 0] },
      { type: 'line_to', to: [60, 0] },
      { type: 'line_to', to: [60, 40] },
      { type: 'line_to', to: [0, 40] },
      { type: 'line_to', to: [0, 0] },
      { type: 'close' },
    ];
    expect(contourEdges(explicit)).toHaveLength(4);
    const curved: BezPath = [
      { type: 'move_to', to: [0, 0] },
      { type: 'line_to', to: [60, 0] },
      { type: 'cubic_to', ctrl1: [60, 20], ctrl2: [40, 40], to: [0, 40] },
      { type: 'close' },
    ];
    expect(contourEdges(curved)!.map((e) => e.straight)).toEqual([true, false, true]);
  });

  it('un contorno abierto no tiene aristas', () => {
    expect(contourEdges([{ type: 'move_to', to: [0, 0] }, { type: 'line_to', to: [5, 0] }])).toBeNull();
  });

  it('parte los subtrayectos como el motor', () => {
    const two: BezPath = [...polylineBez([[0, 0], [10, 0], [10, 10]], true), ...polylineBez([[20, 0], [30, 0], [30, 10]], true)];
    expect(splitSubpaths(two)).toHaveLength(2);
    expect(splitSubpaths([{ type: 'move_to', to: [0, 0] }])).toHaveLength(0);
  });

  it('solo ofrece aristas rectas de contornos exteriores, de 6 mm o más', () => {
    const o = rectObject('a', 0, 0, 60, 40);
    expect(edgeChoices(o).map((e) => e.key)).toEqual(['0:0', '0:1', '0:2', '0:3']);
    expect(edgeChoices(o).map((e) => e.side)).toEqual(['bottom', 'right', 'top', 'left']);
    // Un hueco dentro no ofrece sus aristas.
    const withHole = rectObject('b', 0, 0, 60, 40);
    if (withHole.kind.type === 'vector') withHole.kind.paths.push(polylineBez([[20, 10], [40, 10], [40, 30], [20, 30]], true));
    expect(isHole(objectSubpaths(withHole), 1)).toBe(true);
    expect(edgeChoices(withHole).every((e) => e.subpath === 0)).toBe(true);
    // Aristas cortas fuera.
    expect(edgeChoices(rectObject('c', 0, 0, 60, 4)).map((e) => e.edge)).toEqual([0, 2]);
  });

  it('no admite objetos bloqueados ni que no sean vectoriales', () => {
    expect(editableForEdges(rectObject('a', 0, 0, 10, 10, { locked: true }))).toBe(false);
    expect(edgeChoices(rectObject('a', 0, 0, 60, 40, { locked: true }))).toEqual([]);
    const image = { ...rectObject('i', 0, 0, 10, 10), kind: { type: 'image', size_mm: [10, 10] } } as unknown as DesignObject;
    expect(edgeChoices(image)).toEqual([]);
  });
});
