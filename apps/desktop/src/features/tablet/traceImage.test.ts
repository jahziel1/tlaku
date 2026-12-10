import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { MAX_TRACE_BYTES, TraceInputError } from './traceBytes';
import {
  DEFAULT_TABLET_TRACE,
  fitSide,
  MAX_SIDE_PX,
  prepareImage,
  traceObject,
  traceSettingsFor,
  traceSizeMm,
  type ImageBackend,
} from './traceImage';
import { traceIntoDocument } from './TraceSheet';

let api: MockApi;
beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api, 'remote');
  setLanguage('es');
  useStore.getState().replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
});

const png = (bytes = 100) => new Blob([new Uint8Array(bytes)], { type: 'image/png' });
const jpeg = (bytes = 100) => new Blob([new Uint8Array(bytes)], { type: 'image/jpeg' });

/** Un «navegador» de mentira: dimensiones fijas y un JPEG cuyo peso depende del tamaño y la calidad. */
function backend(width: number, height: number, weigh: (w: number, h: number, q: number) => number = () => 1000): ImageBackend & { encoded: [number, number, number][] } {
  const encoded: [number, number, number][] = [];
  return {
    encoded,
    decode: async () => ({ width, height }),
    encode: async (_b, w, h, q) => {
      encoded.push([w, h, q]);
      return new Blob([new Uint8Array(weigh(w, h, q))], { type: 'image/jpeg' });
    },
  };
}

describe('preparar la foto para el calco', () => {
  it('fitSide nunca agranda y respeta la proporción', () => {
    expect(fitSide(8000, 6000)).toEqual({ w: MAX_SIDE_PX, h: 3000 });
    expect(fitSide(3000, 2000)).toEqual({ w: 3000, h: 2000 });
    expect(fitSide(100, 5000)).toEqual({ w: 80, h: MAX_SIDE_PX });
  });

  it('un PNG pequeño se manda tal cual, sin pasar por el lienzo', async () => {
    const b = backend(800, 600);
    const input = png(5000);
    const out = await prepareImage(input, b);
    expect(out).toEqual({ blob: input, width: 800, height: 600, reduced: false });
    expect(b.encoded).toHaveLength(0);
  });

  it('un JPEG de la cámara siempre se recodifica (orientación EXIF), sin avisar de reducción si ya cabía', async () => {
    const b = backend(3000, 2000);
    const out = await prepareImage(jpeg(2_000_000), b);
    expect(b.encoded).toEqual([[3000, 2000, 0.9]]);
    expect(out.reduced).toBe(false);
    expect(out.blob.type).toBe('image/jpeg');
  });

  it('una foto de más de 4000 px de lado se reduce a 4000 y se avisa', async () => {
    const b = backend(8000, 6000);
    const out = await prepareImage(jpeg(9_000_000), b);
    expect(b.encoded[0]).toEqual([4000, 3000, 0.9]);
    expect(out).toMatchObject({ width: 4000, height: 3000, reduced: true });
  });

  it('si pesa más de 12 MiB baja la calidad y luego el tamaño hasta que cabe', async () => {
    // Pesa MAX+1 mientras la calidad sea mayor de 0,5 o el lado pase de 3000 px.
    const b = backend(4000, 3000, (w, _h, q) => (q > 0.5 || w > 3000 ? MAX_TRACE_BYTES + 1 : 1000));
    const out = await prepareImage(png(MAX_TRACE_BYTES + 5), b);
    expect(out.blob.size).toBeLessThanOrEqual(MAX_TRACE_BYTES);
    expect(out.width).toBeLessThanOrEqual(3000);
    expect(out.reduced).toBe(true);
    const qualities = b.encoded.map((e) => e[2]);
    expect(qualities.slice(0, 4)).toEqual([0.9, 0.8, 0.7, 0.55]);
  });

  it('si ni así cabe, falla con un texto traducido (nunca sube de más)', async () => {
    const b = backend(4000, 3000, () => MAX_TRACE_BYTES + 1);
    await expect(prepareImage(png(MAX_TRACE_BYTES + 5), b)).rejects.toThrow('12 MiB');
    expect(b.encoded.length).toBeLessThanOrEqual(8);
  });

  it('formatos que no son PNG ni JPEG, e imágenes ilegibles, dan error traducido', async () => {
    await expect(prepareImage(new Blob(['x'], { type: 'image/gif' }), backend(1, 1))).rejects.toBeInstanceOf(TraceInputError);
    const broken: ImageBackend = { decode: async () => null, encode: async () => null };
    await expect(prepareImage(png(), broken)).rejects.toThrow('No se pudo leer la imagen');
    setLanguage('en');
    await expect(prepareImage(png(), broken)).rejects.toThrow('could not be read');
  });
});

describe('ajustes del calco', () => {
  it('por omisión son los del motor; el nivel 3 de detalle es la mancha mínima de siempre', () => {
    expect(traceSettingsFor(DEFAULT_TABLET_TRACE)).toEqual({ threshold: 0.5, invert: false, blur_px: 0, speckle_px: 4, corner_threshold_deg: 60, smoothing: 0.2, mode: 'spline' });
  });

  it('más detalle conserva manchas más pequeñas; el umbral se acota a 0..1', () => {
    const lo = traceSettingsFor({ threshold: 5, detail: 1 });
    const hi = traceSettingsFor({ threshold: -1, detail: 9 });
    expect(lo.speckle_px).toBeGreaterThan(hi.speckle_px);
    expect([lo.threshold, hi.threshold]).toEqual([1, 0]);
  });

  it('el calco cabe en el 80 % de la cama, centrado y con la proporción de la foto', () => {
    expect(traceSizeMm(4000, 3000, [400, 400])).toEqual([320, 240]);
    const obj = traceObject({ paths: [] }, [320, 240], [400, 400], '#ff0000', 'trace-1');
    expect(obj.transform).toEqual([1, 0, 0, 1, 40, 80]);
    expect(obj.kind.type).toBe('vector');
  });
});

describe('el calco entra al documento', () => {
  it('como un solo paso de historial, seleccionado, usando solo trace_image_bytes', async () => {
    const spy = vi.spyOn(api, 'traceImageBytes');
    const forbidden = vi.spyOn(api, 'traceImage');
    const before = useStore.getState().past.length;
    const phases: string[] = [];
    const out = await traceIntoDocument(png(), DEFAULT_TABLET_TRACE, (p) => phases.push(p), backend(800, 600));
    expect(out.kind).toBe('done');
    expect(phases).toEqual(['preparing', 'tracing']);
    expect(spy).toHaveBeenCalledOnce();
    expect(forbidden).not.toHaveBeenCalled();
    const call = spy.mock.calls[0]![0];
    expect(Object.keys(call).sort()).toEqual(['data', 'settings', 'size_mm']);
    const s = useStore.getState();
    expect(s.past.length).toBe(before + 1);
    expect(s.doc.objects).toHaveLength(1);
    expect(s.selectedIds).toEqual([s.doc.objects[0]!.id]);
    // Una sola vez deshacer lo quita.
    s.undo();
    expect(useStore.getState().doc.objects).toHaveLength(0);
  });

  it('un error del servidor sale traducido y no toca el documento', async () => {
    vi.spyOn(api, 'traceImageBytes').mockRejectedValue(new Error('boom'));
    const out = await traceIntoDocument(png(), DEFAULT_TABLET_TRACE, undefined, backend(10, 10));
    expect(out).toEqual({ kind: 'error', message: 'No se pudo calcar: boom' });
    expect(useStore.getState().doc.objects).toHaveLength(0);
  });

  it('sin trazos no agrega nada y lo dice', async () => {
    vi.spyOn(api, 'traceImageBytes').mockResolvedValue({ paths: [], warnings: [] });
    const out = await traceIntoDocument(png(), DEFAULT_TABLET_TRACE, undefined, backend(10, 10));
    expect(out.kind).toBe('nothing');
    expect(useStore.getState().doc.objects).toHaveLength(0);
  });

  it('una foto que no sirve se rechaza sin llamar al servidor', async () => {
    const spy = vi.spyOn(api, 'traceImageBytes');
    const out = await traceIntoDocument(new Blob(['x'], { type: 'application/pdf' }), DEFAULT_TABLET_TRACE, undefined, backend(10, 10));
    expect(out).toEqual({ kind: 'error', message: 'Solo se calcan imágenes PNG o JPEG.' });
    expect(spy).not.toHaveBeenCalled();
  });
});
