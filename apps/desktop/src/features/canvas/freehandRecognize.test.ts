import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import type { Point, RecognizedShape } from '@/api/types';
import { setLanguage } from '@/i18n';
import { makeLayer } from '@/lib/layers';
import { createAppStore } from '@/store';
import { createFreehandTool, FREEHAND_DEFAULTS, HOLD_MS, useFreehandTool } from './freehandTool';
import { clearGesture, useInteraction } from './interaction';
import type { ToolDeps } from './toolDeps';

let store: ReturnType<typeof createAppStore>;
const s = () => store.getState();
let clock = 0;

function ptr(type: string, id: number, x: number, y: number): PointerEvent {
  return { pointerId: id, pointerType: type, clientX: x, clientY: y, pressure: 0.5, timeStamp: (clock += 8) } as unknown as PointerEvent;
}

function deps(): ToolDeps {
  return {
    el: { getBoundingClientRect: () => ({ left: 0, top: 0 }) } as unknown as HTMLElement,
    st: () => store.getState(),
    viewOf: () => ({ zoom: 1, panX: 0, panY: 0 }),
    world: (sx, sy) => [sx, sy] as Point,
    capture: () => {},
    release: () => {},
    snapOpts: () => null,
    targetsFor: () => ({ xs: [], ys: [] }),
    setTip: () => {},
    snapTo: (p) => p,
  };
}

const NONE = { center: [0, 0] as Point, rx: 0, ry: 0, rotation_deg: 0, vertices: [] as Point[], closed: true, error_mm: 0.1, rel_error: 0.01 };
const CIRCLE: RecognizedShape = { ...NONE, kind: 'circle', center: [60, 60], rx: 30, ry: 30 };
const RECT: RecognizedShape = { ...NONE, kind: 'rect', center: [60, 60], rx: 40, ry: 20, rotation_deg: 30, vertices: [[0, 0], [1, 0], [1, 1], [0, 1]] };
const POLY: RecognizedShape = { ...NONE, kind: 'polygon', center: [50, 40], vertices: [[20, 20], [80, 20], [50, 70]] };
const LINE: RecognizedShape = { ...NONE, kind: 'line', closed: false, center: [50, 50], vertices: [[20, 50], [80, 50]] };

/** Puntos de un círculo de 30 mm alrededor de (60, 60). */
const loop = (n = 40): Point[] => Array.from({ length: n }, (_, i) => [60 + 30 * Math.cos((2 * Math.PI * i) / n), 60 + 30 * Math.sin((2 * Math.PI * i) / n)]);

let recognize: ReturnType<typeof vi.fn>;
const useShape = (rec: RecognizedShape | null) => {
  recognize = vi.fn(async () => rec);
  setApi({ ...createMockApi({ latencyMs: 0 }), recognizeShape: recognize } as never);
};

/** Baja el lápiz y recorre los puntos (sin soltar). */
function draw(tool: ReturnType<typeof createFreehandTool>, pts: Point[], id = 1) {
  const [first, ...rest] = pts;
  tool.down(ptr('pen', id, first![0], first![1]));
  for (const p of rest) tool.move(ptr('pen', id, p[0], p[1]));
}
const release = (tool: ReturnType<typeof createFreehandTool>, at: Point, id = 1) => tool.up(ptr('pen', id, at[0], at[1]));
const hold = async () => {
  await vi.advanceTimersByTimeAsync(HOLD_MS);
};
const objects = () => s().doc.objects;

beforeEach(() => {
  vi.useFakeTimers();
  setLanguage('es');
  store = createAppStore();
  store.setState({ zoom: 1, panX: 0, panY: 0 });
  s().applyImport({ objects: [], new_layers: [makeLayer('#ff0000', 'Rojo')], warnings: [] });
  s().clearHistory();
  useFreehandTool.setState({ ...FREEHAND_DEFAULTS });
  clearGesture();
  useShape(CIRCLE);
});
afterEach(() => vi.useRealTimers());

describe('Sostener para reconocer', () => {
  it('con el puntero quieto 500 ms llama a recognizeShape con los puntos del trazo', async () => {
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    await vi.advanceTimersByTimeAsync(HOLD_MS - 10);
    expect(recognize).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(20);
    expect(recognize).toHaveBeenCalledTimes(1);
    const arg = recognize.mock.calls[0]![0] as { points: Point[] };
    expect(arg.points.length).toBeGreaterThan(8);
    expect(arg.points[0]![0]).toBeCloseTo(pts[0]![0], 0);
    tool.cancel();
  });

  it('moverse antes de los 500 ms reinicia la espera; un temblor de menos de 4 px no', async () => {
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    const last = pts[pts.length - 1]!;
    await vi.advanceTimersByTimeAsync(400);
    tool.move(ptr('pen', 1, last[0] + 12, last[1])); // se movió de verdad
    await vi.advanceTimersByTimeAsync(400);
    expect(recognize).not.toHaveBeenCalled();
    tool.move(ptr('pen', 1, last[0] + 13, last[1] + 1)); // temblor
    await vi.advanceTimersByTimeAsync(120);
    expect(recognize).toHaveBeenCalledTimes(1);
    tool.cancel();
  });

  it('soltar antes de la pausa no la llama', async () => {
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    release(tool, pts[pts.length - 1]!);
    await hold();
    expect(recognize).not.toHaveBeenCalled();
  });

  it('con la preferencia apagada no se llama', async () => {
    useFreehandTool.setState({ recognizeShapes: false });
    const tool = createFreehandTool(deps());
    draw(tool, loop());
    await hold();
    await hold();
    expect(recognize).not.toHaveBeenCalled();
    tool.cancel();
  });

  it('con la forma a la vista, la tinta se reemplaza por su vista previa', async () => {
    const tool = createFreehandTool(deps());
    draw(tool, loop());
    expect(useInteraction.getState().draft?.ink?.length).toBeGreaterThan(0);
    await hold();
    const draft = useInteraction.getState().draft!;
    expect(draft.ink).toBeUndefined();
    expect(draft.paths.length).toBe(1);
    tool.cancel();
  });
});

describe('Al soltar se crea la forma', () => {
  it('círculo: elipse nativa con sus campos y un solo paso de deshacer', async () => {
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    await hold();
    const before = s().past.length;
    release(tool, pts[pts.length - 1]!);
    expect(objects()).toHaveLength(1);
    const o = objects()[0]!;
    expect(o.shape).toMatchObject({ type: 'ellipse', rx: 30, ry: 30 });
    expect(o.transform[4]).toBeCloseTo(60);
    expect(o.transform[5]).toBeCloseTo(60);
    expect(o.layer.toLowerCase()).toBe('#ff0000');
    expect(s().selectedIds).toEqual([o.id]);
    expect(s().past.length).toBe(before + 1);
    expect(s().past[s().past.length - 1]!.label).toBe('canvas.freehand.recognized.circle');
    s().undo();
    expect(objects()).toHaveLength(0);
    expect(recognize).toHaveBeenCalledTimes(1);
  });

  it('rectángulo: nativo, con su giro', async () => {
    useShape(RECT);
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    await hold();
    release(tool, pts[pts.length - 1]!);
    const o = objects()[0]!;
    expect(o.shape).toMatchObject({ type: 'rect', width: 80, height: 40 });
    const rad = (30 * Math.PI) / 180;
    expect(o.transform[0]).toBeCloseTo(Math.cos(rad));
    expect(o.transform[1]).toBeCloseTo(Math.sin(rad));
    expect(s().past[s().past.length - 1]!.label).toBe('canvas.freehand.recognized.rect');
    s().undo();
    expect(objects()).toHaveLength(0);
  });

  it('polígono: camino cerrado con esos vértices, un solo deshacer', async () => {
    useShape(POLY);
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    await hold();
    const before = s().past.length;
    release(tool, pts[pts.length - 1]!);
    const o = objects()[0]!;
    expect(o.shape ?? null).toBeNull();
    expect(o.kind.type).toBe('vector');
    const path = o.kind.type === 'vector' ? o.kind.paths[0]! : null;
    expect(JSON.stringify(path)).toContain('20');
    expect(s().past.length).toBe(before + 1);
    s().undo();
    expect(objects()).toHaveLength(0);
  });

  it('línea: un camino recto entre los extremos, y el extremo más cercano sigue al puntero', async () => {
    useShape(LINE);
    const tool = createFreehandTool(deps());
    const pts: Point[] = Array.from({ length: 30 }, (_, i) => [20 + i * 2, 50]);
    draw(tool, pts);
    await hold();
    // el puntero quedó cerca del extremo derecho (80, 50): al arrastrarlo 10 mm hacia arriba, ese extremo sube
    release(tool, [pts[pts.length - 1]![0], 60]);
    const o = objects()[0]!;
    expect(o.kind.type).toBe('vector');
    const json = JSON.stringify(o.kind);
    expect(json).toContain('60');
    expect(s().past[s().past.length - 1]!.label).toBe('canvas.freehand.recognized.line');
  });

  it('moverse tras reconocer el círculo cambia su tamaño desde el centro', async () => {
    const tool = createFreehandTool(deps());
    const pts = loop();
    draw(tool, pts);
    await hold();
    // el puntero estaba a 30 mm del centro; ahora a 60 mm: el doble
    tool.move(ptr('pen', 1, 120, 60));
    release(tool, [120, 60]);
    const o = objects()[0]!;
    expect(o.shape).toMatchObject({ type: 'ellipse' });
    expect((o.shape as { rx: number }).rx).toBeCloseTo(60);
    expect(o.transform[4]).toBeCloseTo(60);
  });
});

describe('Esc y sin forma', () => {
  it('Esc con la forma a la vista vuelve a la tinta, y al soltar sigue el flujo normal', async () => {
    const tool = createFreehandTool(deps());
    const pts = loop(60);
    draw(tool, pts);
    await hold();
    expect(tool.revertShape()).toBe(true);
    expect(useInteraction.getState().draft?.ink?.length).toBeGreaterThan(0);
    expect(tool.revertShape()).toBe(false);
    // ya no reconoce más en este trazo
    await hold();
    await hold();
    expect(recognize).toHaveBeenCalledTimes(1);
    release(tool, pts[pts.length - 1]!);
    await vi.waitFor(() => expect(objects()).toHaveLength(1));
    const o = objects()[0]!;
    expect(o.shape ?? null).toBeNull(); // un camino de `freehand_fit`, no una elipse con parámetros
    expect(s().past[s().past.length - 1]!.label).toBe('canvas.draw.freehand');
  });

  it('sin forma (null) la tinta sigue y al soltar corre freehand_fit', async () => {
    useShape(null);
    const tool = createFreehandTool(deps());
    const pts = loop(60);
    draw(tool, pts);
    await hold();
    expect(recognize).toHaveBeenCalledTimes(1);
    expect(useInteraction.getState().draft?.ink?.length).toBeGreaterThan(0);
    release(tool, pts[pts.length - 1]!);
    await vi.waitFor(() => expect(objects()).toHaveLength(1));
    expect(objects()[0]!.shape ?? null).toBeNull();
    expect(s().past[s().past.length - 1]!.label).toBe('canvas.draw.freehand');
  });

  it('si el motor falla, el trazo sigue su camino normal', async () => {
    recognize = vi.fn(async () => {
      throw new Error('no disponible');
    });
    setApi({ ...createMockApi({ latencyMs: 0 }), recognizeShape: recognize } as never);
    const tool = createFreehandTool(deps());
    const pts = loop(60);
    draw(tool, pts);
    await hold();
    release(tool, pts[pts.length - 1]!);
    await vi.waitFor(() => expect(objects()).toHaveLength(1));
  });
});
