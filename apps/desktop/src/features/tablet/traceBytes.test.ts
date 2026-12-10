import { beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { setLanguage } from '@/i18n';
import { bytesToBase64, MAX_TRACE_BYTES, TraceInputError, traceBlob } from './traceBytes';

let api: MockApi;
const settings = { threshold: 0.5, invert: false, blur_px: 0, speckle_px: 1, corner_threshold_deg: 60, smoothing: 0.2, mode: 'spline' } as const;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
});

describe('calco desde la tablet', () => {
  it('manda los bytes en base64 y devuelve los vectores; nunca una ruta', async () => {
    const spy = { args: null as unknown };
    const real = api.traceImageBytes;
    api.traceImageBytes = (a) => ((spy.args = a), real(a));
    const out = await traceBlob(new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3])], { type: 'image/png' }), settings, [40, 40]);
    expect(out.paths.length).toBeGreaterThan(0);
    expect(spy.args).toEqual({ data: 'iVBORwECAw==', settings, size_mm: [40, 40] });
    expect(Object.keys(spy.args as object)).not.toContain('path');
  });

  it('rechaza lo que el servidor rechazaría, sin subirlo', async () => {
    await expect(traceBlob(new Blob(['x'], { type: 'image/gif' }), settings, [10, 10])).rejects.toBeInstanceOf(TraceInputError);
    await expect(traceBlob(new Blob(['x'], { type: 'application/pdf' }), settings, [10, 10])).rejects.toThrow('PNG o JPEG');
    const big = new Blob([new Uint8Array(MAX_TRACE_BYTES + 1)], { type: 'image/jpeg' });
    await expect(traceBlob(big, settings, [10, 10])).rejects.toThrow('12 MiB');
  });

  it('el base64 de una foto grande no desborda la pila y coincide con el de siempre', () => {
    const bytes = new Uint8Array(3_000_000).map((_, i) => i % 251);
    expect(bytesToBase64(bytes)).toBe(Buffer.from(bytes).toString('base64'));
  });
});
