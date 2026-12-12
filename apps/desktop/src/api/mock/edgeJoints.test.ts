import { describe, expect, it } from 'vitest';
import type { EdgeJointParams } from '@/bindings/EdgeJointParams';
import { flattenBez } from '@/lib/bezpath';
import { objectBounds } from '@/lib/geometry';
import { rectObject } from '@/test/edgeObjects';
import { mockEdgeJoint } from './edgeJoints';

const params = (over: Partial<EdgeJointParams> = {}): EdgeJointParams => ({
  kind: 'fingers',
  depth_mm: 3,
  width_mm: 10,
  count: 3,
  angle_deg: 12,
  offset_mm: 10,
  fit_mm: 0,
  ...over,
});

const a = () => rectObject('a', 10, 5, 60, 40);
const b = () => rectObject('b', 70, 5, 60, 40);

describe('uniones en arista simuladas', () => {
  it('une dos objetos: A saca los dedos, B conserva su caja, y vuelven con transform identidad', () => {
    const r = mockEdgeJoint({ objects: [a(), b()], a: { object: 'a', subpath: 0, edge: 1 }, b: { object: 'b', subpath: 0, edge: 3 }, role: 'male', params: params() });
    expect(r.error).toBeNull();
    expect(r.objects.map((o) => o.id)).toEqual(['a', 'b']);
    expect(r.objects.every((o) => o.transform.join() === '1,0,0,1,0,0')).toBe(true);
    const [[ax0], [ax1]] = objectBounds(r.objects[0]!)!;
    expect(ax0).toBeCloseTo(10);
    expect(objectBounds(r.objects[0]!)![1][0]).toBeCloseTo(73);
    expect(ax1).toBeDefined();
    const bb = objectBounds(r.objects[1]!)!;
    expect([bb[0][0], bb[1][0]]).toEqual([70, 130]);
    // Los dedos de A caben justo en las ranuras de B: mismas esquinas a ras en x = 70.
    const flat = flattenBez(r.objects[0]!.kind.type === 'vector' ? r.objects[0]!.kind.paths[0]! : [])[0]!;
    expect(flat.points.filter((p) => Math.abs(p[0] - 73) < 1e-9)).toHaveLength(4);
  });

  it('dos aristas del mismo objeto y ranuras pasantes de la pestaña-ranura', () => {
    const same = mockEdgeJoint({ objects: [a()], a: { object: 'a', subpath: 0, edge: 0 }, b: { object: 'a', subpath: 0, edge: 2 }, role: 'male', params: params() });
    expect(same.error).toBeNull();
    expect(same.objects).toHaveLength(1);
    const tabs = mockEdgeJoint({ objects: [a(), b()], a: { object: 'a', subpath: 0, edge: 1 }, b: { object: 'b', subpath: 0, edge: 3 }, role: 'male', params: params({ kind: 'tab_slot', fit_mm: 0.2 }) });
    expect(tabs.error).toBeNull();
    const slots = tabs.objects[1]!.kind.type === 'vector' ? tabs.objects[1]!.kind.paths : [];
    expect(slots).toHaveLength(1 + 3);
  });

  it('los errores vuelven como datos con su campo', () => {
    const bad = mockEdgeJoint({ objects: [a()], a: { object: 'a', subpath: 0, edge: 1 }, role: 'male', params: params({ depth_mm: 0 }) });
    expect(bad.error?.field).toBe('depth_mm');
    expect(bad.objects).toEqual([]);
    const mismatch = mockEdgeJoint({ objects: [a(), rectObject('c', 70, 5, 60, 50)], a: { object: 'a', subpath: 0, edge: 1 }, b: { object: 'c', subpath: 0, edge: 3 }, role: 'male', params: params() });
    expect(mismatch.error?.message).toContain('40.00');
    expect(mismatch.error?.message).toContain('50.00');
    const missing = mockEdgeJoint({ objects: [a()], a: { object: 'z', subpath: 0, edge: 1 }, role: 'male', params: params() });
    expect(missing.error).not.toBeNull();
    const locked = mockEdgeJoint({ objects: [rectObject('l', 0, 0, 60, 40, { locked: true })], a: { object: 'l', subpath: 0, edge: 1 }, role: 'male', params: params() });
    expect(locked.error?.message).toContain('bloqueado');
    const twice = mockEdgeJoint({ objects: [a()], a: { object: 'a', subpath: 0, edge: 1 }, b: { object: 'a', subpath: 0, edge: 1 }, role: 'male', params: params() });
    expect(twice.error).not.toBeNull();
  });
});
