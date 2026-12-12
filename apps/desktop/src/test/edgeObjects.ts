import type { DesignObject } from '@/api/types';
import { polylineBez } from '@/lib/bezpath';

/** Rectángulo en (x, y) con su `transform`, igual que `rect_obj` de `src-tauri/src/edit/edge_joints.rs`. */
export function rectObject(id: string, x: number, y: number, w: number, h: number, extra: Partial<DesignObject> = {}): DesignObject {
  return {
    id,
    layer: '#ff0000',
    transform: [1, 0, 0, 1, x, y],
    kind: { type: 'vector', paths: [polylineBez([[0, 0], [w, 0], [w, h], [0, h]], true)] },
    locked: false,
    hidden: false,
    group: null,
    ...extra,
  } as DesignObject;
}
