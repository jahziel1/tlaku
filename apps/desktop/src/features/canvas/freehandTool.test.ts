import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import type { DesignObject, FreehandArgs, Point } from '@/api/types';
import { setLanguage } from '@/i18n';
import { makeLayer } from '@/lib/layers';
import { createAppStore } from '@/store';
import { createFreehandTool, FREEHAND_DEFAULTS, fitOptions, neighborsNear, samplesOf, toleranceMm, useFreehandTool } from './freehandTool';
import { clearGesture, useInteraction } from './interaction';
import { lineObj } from './testUtil';
import type { ToolDeps } from './toolDeps';

let store: ReturnType<typeof createAppStore>;
const s = () => store.getState();
let clock = 0;

/** Evento de puntero sintético (jsdom no trae `PointerEvent` completo y aquí no hace falta). */
function ptr(type: string, id: number, x: number, y: number, extra: Record<string, unknown> = {}): PointerEvent {
  return { pointerId: id, pointerType: type, clientX: x, clientY: y, pressure: type === 'pen' ? 0.7 : 0.5, timeStamp: (clock += 8), ...extra } as unknown as PointerEvent;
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

/** Círculo de radio 30 mm alrededor de (60, 60), `sweep` grados. */
function circle(n: number, sweep: number): [number, number][] {
  return Array.from({ length: n }, (_, i) => {
    const a = (sweep * i * Math.PI) / 180 / (n - 1);
    return [60 + 30 * Math.cos(a), 60 + 30 * Math.sin(a)];
  });
}

function stroke(tool: ReturnType<typeof createFreehandTool>, type: string, pts: [number, number][], id = 1) {
  const [first, ...rest] = pts;
  tool.down(ptr(type, id, first![0], first![1]));
  for (const p of rest) tool.move(ptr(type, id, p[0], p[1]));
  const last = pts[pts.length - 1]!;
  tool.up(ptr(type, id, last[0], last[1]));
}

const vectors = () => s().doc.objects.filter((o) => o.kind.type === 'vector');

beforeEach(() => {
  setLanguage('es');
  store = createAppStore();
  store.setState({ zoom: 1, panX: 0, panY: 0 });
  s().applyImport({ objects: [], new_layers: [makeLayer('#ff0000', 'Rojo')], warnings: [] });
  s().clearHistory();
  setApi(createMockApi({ latencyMs: 0 }));
  useFreehandTool.setState({ ...FREEHAND_DEFAULTS });
  clearGesture();
});

describe('Dibujo a mano: el trazo', () => {
  it('el lápiz dibuja y agrega un objeto vectorial en la capa activa con un solo paso de historial', async () => {
    const tool = createFreehandTool(deps());
    const before = s().past.length;
    stroke(tool, 'pen', circle(60, 200));
    await vi.waitFor(() => expect(vectors()).toHaveLength(1));
    const obj = vectors()[0]!;
    expect(obj.layer.toLowerCase()).toBe('#ff0000');
    expect(obj.kind.type === 'vector' && obj.kind.paths).toHaveLength(1);
    expect(s().selectedIds).toEqual([obj.id]);
    expect(s().past.length).toBe(before + 1);
    s().undo();
    expect(vectors()).toHaveLength(0);
  });

  it('mientras se traza hay tinta con la presión, y al soltar se limpia', async () => {
    const tool = createFreehandTool(deps());
    tool.down(ptr('pen', 1, 10, 10, { pressure: 0.2 }));
    tool.move(ptr('pen', 1, 30, 12, { pressure: 0.9 }));
    tool.move(ptr('pen', 1, 60, 20, { pressure: 0.9 }));
    const ink = useInteraction.getState().draft?.ink ?? [];
    expect(ink.length).toBeGreaterThanOrEqual(2);
    expect(ink[0]![2]).toBeCloseTo(0.2);
    expect(Math.max(...ink.map((p) => p[2]))).toBeGreaterThan(0.5);
    expect(useInteraction.getState().gesture).toBe('freehand');
    tool.up(ptr('pen', 1, 60, 20));
    expect(useInteraction.getState().draft).toBeNull();
    expect(useInteraction.getState().gesture).toBeNull();
    await vi.waitFor(() => expect(vectors()).toHaveLength(1)); // que no se cuele en la prueba siguiente
  });

  it('la presión no entra en la geometría: al motor solo viajan puntos [x, y]', async () => {
    const calls: FreehandArgs[] = [];
    const api = createMockApi({ latencyMs: 0 });
    setApi({ ...api, freehandFit: (a) => (calls.push(a), api.freehandFit(a)) });
    const tool = createFreehandTool(deps());
    stroke(tool, 'pen', circle(40, 180));
    await vi.waitFor(() => expect(vectors()).toHaveLength(1));
    expect(calls).toHaveLength(1);
    expect(calls[0]!.points.every((p) => p.length === 2)).toBe(true);
    expect(calls[0]!.points.length).toBeGreaterThan(10);
    expect(calls[0]!.options.tolerance).toBeCloseTo(toleranceMm(1));
  });

  it('un dedo no dibuja; con «dibujar con el dedo» sí', async () => {
    const tool = createFreehandTool(deps());
    expect(tool.down(ptr('touch', 5, 10, 10))).toBe(false);
    expect(tool.active()).toBe(false);
    expect(useInteraction.getState().draft).toBeNull();
    stroke(tool, 'touch', circle(30, 180), 5);
    await new Promise((r) => setTimeout(r, 5));
    expect(vectors()).toHaveLength(0);

    useFreehandTool.getState().patch({ fingerDraws: true });
    stroke(tool, 'touch', circle(30, 180), 5);
    await vi.waitFor(() => expect(vectors()).toHaveLength(1));
  });

  it('cancelar (pointercancel, Esc o cambiar de herramienta) no deja nada', async () => {
    const tool = createFreehandTool(deps());
    tool.down(ptr('pen', 1, 10, 10));
    tool.move(ptr('pen', 1, 40, 40));
    tool.move(ptr('pen', 1, 70, 45));
    expect(tool.active()).toBe(true);
    tool.cancel();
    expect(tool.active()).toBe(false);
    expect(useInteraction.getState().draft).toBeNull();
    expect(useInteraction.getState().gesture).toBeNull();
    // Soltar después no agrega nada.
    expect(tool.up(ptr('pen', 1, 70, 45))).toBe(false);
    await new Promise((r) => setTimeout(r, 5));
    expect(vectors()).toHaveLength(0);
  });

  it('con un trazo en curso ningún otro puntero lo interrumpe', () => {
    const tool = createFreehandTool(deps());
    tool.down(ptr('pen', 1, 10, 10));
    expect(tool.down(ptr('touch', 2, 200, 200))).toBe(true); // tragado, no empieza otro trazo
    expect(tool.move(ptr('touch', 2, 220, 200))).toBe(true);
    expect(tool.up(ptr('touch', 2, 220, 200))).toBe(true);
    expect(tool.active()).toBe(true);
    tool.cancel();
  });

  it('un toque sin arrastre o un trazo diminuto no agrega nada', async () => {
    const tool = createFreehandTool(deps());
    stroke(tool, 'pen', [[20, 20]]);
    stroke(tool, 'pen', [[20, 20], [20.05, 20.02]]);
    await new Promise((r) => setTimeout(r, 5));
    expect(vectors()).toHaveLength(0);
  });

  it('usa los eventos fusionados cuando el navegador los da', () => {
    const tool = createFreehandTool(deps());
    tool.down(ptr('pen', 1, 10, 10));
    const co = [20, 30, 40, 50].map((x) => ptr('pen', 1, x, 10 + x / 2));
    tool.move(ptr('pen', 1, 50, 35, { getCoalescedEvents: () => co }));
    expect(useInteraction.getState().draft?.ink?.length).toBe(5);
    tool.cancel();
    const plain = ptr('pen', 1, 1, 1);
    expect(samplesOf(plain)).toEqual([plain]);
    expect(samplesOf(ptr('pen', 1, 1, 1, { getCoalescedEvents: () => [] }))).toHaveLength(1);
  });

  it('sin getCoalescedEvents el trazo sigue con un punto por evento', () => {
    const tool = createFreehandTool(deps());
    tool.down(ptr('pen', 1, 10, 10));
    for (const x of [20, 30, 40]) tool.move(ptr('pen', 1, x, 10 + x / 2, { getCoalescedEvents: undefined }));
    expect(useInteraction.getState().draft?.ink?.length).toBe(4);
    tool.cancel();
  });

  it('pointerrawupdate suma muestras y pointermove no las repite', () => {
    const tool = createFreehandTool(deps());
    tool.down(ptr('pen', 1, 10, 10));
    const a = ptr('pen', 1, 20, 20);
    const b = ptr('pen', 1, 30, 25);
    expect(tool.raw(a)).toBe(true);
    expect(tool.raw(b)).toBe(true);
    expect(useInteraction.getState().draft?.ink?.length).toBe(3);
    // El pointermove que llega después trae las mismas muestras fusionadas, más una nueva.
    const c = ptr('pen', 1, 40, 30);
    tool.move({ ...(c as object), getCoalescedEvents: () => [a, b, c] } as unknown as PointerEvent);
    expect(useInteraction.getState().draft?.ink?.length).toBe(4);
    tool.cancel();
  });

  it('pointerrawupdate sin trazo en curso, o de otro puntero, se ignora', () => {
    const tool = createFreehandTool(deps());
    expect(tool.raw(ptr('pen', 1, 5, 5))).toBe(false);
    tool.down(ptr('pen', 1, 10, 10));
    expect(tool.raw(ptr('pen', 2, 50, 50))).toBe(false);
    expect(useInteraction.getState().draft?.ink?.length).toBe(1);
    tool.cancel();
  });

  it('«Cerrar solo» cierra el trazo que termina cerca del inicio', async () => {
    const tool = createFreehandTool(deps());
    stroke(tool, 'pen', circle(80, 352)); // el final queda a ~4 mm del inicio (< 10 px)
    await vi.waitFor(() => expect(vectors()).toHaveLength(1));
    const path = (vectors()[0]!.kind as Extract<DesignObject['kind'], { type: 'vector' }>).paths[0]!;
    expect(path[path.length - 1]!.type).toBe('close');

    useFreehandTool.getState().patch({ autoClose: false });
    stroke(tool, 'pen', circle(80, 352));
    await vi.waitFor(() => expect(vectors()).toHaveLength(2));
    const open = (vectors()[1]!.kind as Extract<DesignObject['kind'], { type: 'vector' }>).paths[0]!;
    expect(open[open.length - 1]!.type).not.toBe('close');
  });

  it('«Unir a extremos cercanos» pega el final al extremo de otro camino', async () => {
    s().addObjects([lineObj('l', [100, 20], [150, 20])]);
    useFreehandTool.getState().patch({ autoClose: false, joinNear: true });
    const tool = createFreehandTool(deps());
    const pts: [number, number][] = Array.from({ length: 40 }, (_, i) => [20 + i * 2, 20 + (i === 39 ? 3 : 0)]);
    stroke(tool, 'pen', pts); // termina en (98, 23): a ~3,6 mm del extremo (100, 20)
    await vi.waitFor(() => expect(vectors()).toHaveLength(2));
    const path = (vectors()[1]!.kind as Extract<DesignObject['kind'], { type: 'vector' }>).paths[0]!;
    const last = path[path.length - 1]!;
    expect(last.type === 'line_to' && last.to).toEqual([100, 20]);
  });

  it('«Ángulos» endereza un trazo casi horizontal', async () => {
    useFreehandTool.getState().patch({ autoClose: false, snapAngles: true });
    const tool = createFreehandTool(deps());
    stroke(tool, 'pen', Array.from({ length: 40 }, (_, i) => [20 + i * 2, 20 + i * 0.05]));
    await vi.waitFor(() => expect(vectors()).toHaveLength(1));
    const path = (vectors()[0]!.kind as Extract<DesignObject['kind'], { type: 'vector' }>).paths[0]!;
    const [a, b] = [path[0]!, path[1]!];
    expect(a.type === 'move_to' && b.type === 'line_to' && a.to[1] === b.to[1]).toBe(true);
  });
});

describe('Dibujo a mano: ayudas puras', () => {
  it('la tolerancia sale del zoom y se acota', () => {
    expect(toleranceMm(1)).toBeCloseTo(1);
    expect(toleranceMm(10)).toBeCloseTo(0.15);
    expect(toleranceMm(1000)).toBe(0.02);
    expect(toleranceMm(0.01)).toBe(1);
    expect(toleranceMm(0)).toBeGreaterThan(0);
  });

  it('las opciones del motor siguen a los ajustes', () => {
    const off = fitOptions(2, { autoClose: false, joinNear: false, snapAngles: false, fingerDraws: false });
    expect(off).toMatchObject({ close_tolerance: 0, join_tolerance: 0, snap_angles: false });
    const on = fitOptions(2, { autoClose: true, joinNear: true, snapAngles: true, fingerDraws: false });
    expect(on.close_tolerance).toBeCloseTo(5);
    expect(on.join_tolerance).toBeCloseTo(5);
    expect(on.snap_angles).toBe(true);
  });

  it('solo se mandan los vecinos de la misma capa cerca de los extremos', () => {
    const near = lineObj('near', [100, 0], [110, 0]);
    const far = lineObj('far', [300, 300], [310, 300]);
    const other = lineObj('other', [100, 0], [110, 0], { layer: '#00ff00' });
    const hidden = lineObj('hidden', [100, 0], [110, 0], { hidden: true });
    const got = neighborsNear([near, far, other, hidden], '#FF0000', [[95, 0], [20, 20]], 10);
    expect(got.map((o) => o.id)).toEqual(['near']);
    expect(neighborsNear([near], '#ff0000', [], 10)).toEqual([]);
  });
});
