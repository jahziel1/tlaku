import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi, type TelemetryEvent } from '@/api';
import { createMockApi } from '@/api/mock';
import { flushJobLog, noteJobAlarm, noteJobEvent, resetJobLogRecorder, useJobLog, type JobLogContext, type JobSnapshot } from './jobLog';

let sent: TelemetryEvent[];
const memory = new Map<string, string>();

const ctx = (over: Partial<JobLogContext> = {}): JobLogContext => ({ now: 1_000, machine: 'Mi láser de Ana', kind: 'grbl', document: 'caja de ana.tlaku', estimatedS: 120, elapsedS: 0, ...over });
const layer = (mode: string) => ({ color: '#ff0000', name: 'Capa privada', mode, settings: {} });
const snapshot = (modes: string[]): JobSnapshot => ({ documentPath: '/Users/ana/caja.tlaku', tab: null, layers: modes.map(layer), material: null, areaMm2: null, lengthMm: null, thumb: null });

beforeEach(async () => {
  memory.clear();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => memory.get(k) ?? null,
    setItem: (k: string, v: string) => void memory.set(k, v),
    removeItem: (k: string) => void memory.delete(k),
  });
  await flushJobLog();
  sent = [];
  setApi({ ...createMockApi({ latencyMs: 0 }), telemetryRecord: ({ event }) => (sent.push(event), Promise.resolve()) }, 'tauri');
  resetJobLogRecorder();
  useJobLog.setState({ entries: [], loaded: false, saveError: null });
});
afterEach(async () => {
  await flushJobLog();
  setApi(createMockApi(), 'mock');
});

describe('telemetría del fin de un trabajo (jobLog.finish)', () => {
  it('terminado: tipo, modo mixto, resultado, duración y capas en intervalos', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ snapshot: snapshot(['line', 'fill', 'image']) }));
    expect(sent).toEqual([]); // empezar no anota nada
    noteJobEvent(true, { state: 'finished', message: 'Listo.' }, ctx({ elapsedS: 600 }));
    expect(sent).toEqual([{ t: 'job', kind: 'grbl', mode: 'mixed', result: 'finished', min: '5-15', layers: '2-3' }]);
  });

  it('cancelado y con error', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ snapshot: snapshot(['fill']) }));
    noteJobEvent(true, { state: 'cancelled', message: '' }, ctx({ elapsedS: 30 }));
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ snapshot: snapshot(['line']) }));
    noteJobEvent(true, { state: 'error', message: 'falló en /Users/ana' }, ctx({ elapsedS: 4000 }));
    expect(sent).toEqual([
      { t: 'job', kind: 'grbl', mode: 'raster', result: 'cancelled', min: '<1', layers: '1' },
      { t: 'job', kind: 'grbl', mode: 'cut', result: 'error', min: '>60', layers: '1' },
    ]);
  });

  it('una alarma durante el trabajo se anota como alarm', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ kind: 'fluid_nc', snapshot: snapshot(['line']) }));
    noteJobAlarm('Alarm', ctx({ elapsedS: 20 }));
    expect(sent).toEqual([{ t: 'job', kind: 'fluid_nc', mode: 'cut', result: 'alarm', min: '<1', layers: '1' }]);
  });

  it('galvo manda el modo galvo', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ kind: 'galvo', snapshot: snapshot(['line', 'fill']) }));
    noteJobEvent(true, { state: 'finished', message: '' }, ctx({ elapsedS: 90 }));
    expect(sent).toEqual([{ t: 'job', kind: 'galvo', mode: 'galvo', result: 'finished', min: '1-5', layers: '2-3' }]);
  });

  it('un solo evento por trabajo: pausas, reanudaciones y finales repetidos no anotan de más', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ snapshot: snapshot(['line']) }));
    noteJobEvent(true, { state: 'paused', message: '' }, ctx());
    noteJobEvent(true, { state: 'started', message: '' }, ctx());
    noteJobEvent(true, { state: 'finished', message: '' }, ctx({ elapsedS: 10 }));
    noteJobEvent(false, { state: 'finished', message: '' }, ctx());
    expect(sent).toHaveLength(1);
  });

  it('sin tipo de máquina (virtual o pruebas) no se anota', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ kind: undefined }));
    noteJobEvent(true, { state: 'finished', message: '' }, ctx({ elapsedS: 10 }));
    expect(sent).toEqual([]);
  });

  it('nada del nombre de la máquina, del archivo ni de las capas sale en el evento', () => {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ snapshot: snapshot(['line']) }));
    noteJobEvent(true, { state: 'finished', message: '' }, ctx({ elapsedS: 10 }));
    expect(JSON.stringify(sent)).not.toMatch(/Ana|ana|caja|privada|Users/);
  });

  it('la tablet no anota', () => {
    setApi({ ...createMockApi({ latencyMs: 0 }), telemetryRecord: ({ event }) => (sent.push(event), Promise.resolve()) }, 'remote');
    noteJobEvent(false, { state: 'started', message: '' }, ctx());
    noteJobEvent(true, { state: 'finished', message: '' }, ctx({ elapsedS: 10 }));
    expect(sent).toEqual([]);
  });
});
