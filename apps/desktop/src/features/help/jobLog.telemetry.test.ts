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

describe('telemetría de un trabajo que la app dejó a medias (jobLog.load)', () => {
  /** Empieza un trabajo, «cierra la app» sin final y deja el último latido `beatS` segundos después del inicio. */
  async function leaveRunning(over: Partial<JobLogContext>, beatS: number | null): Promise<void> {
    noteJobEvent(false, { state: 'started', message: '' }, ctx({ snapshot: snapshot(['line', 'line']), ...over }));
    await flushJobLog();
    const id = useJobLog.getState().entries[0].id;
    resetJobLogRecorder(); // la app se cerró: ya no hay trabajo en curso en memoria
    if (beatS !== null) memory.set('tlaku.jobLog.live', JSON.stringify({ id, beat: 1_000 + beatS * 1000 }));
    useJobLog.setState({ entries: [], loaded: false, saveError: null });
  }

  it('al reabrir: guarda el tipo de máquina y anota `interrupted` con la duración hasta el último latido', async () => {
    await leaveRunning({}, 20 * 60);
    await useJobLog.getState().load();
    const entry = useJobLog.getState().entries[0];
    expect(entry).toMatchObject({ result: 'interrupted', kind: 'grbl' });
    expect(sent).toEqual([{ t: 'job', kind: 'grbl', mode: 'cut', result: 'interrupted', min: '15-60', layers: '2-3' }]);
    // Ya quedó marcado: volver a leer no lo cuenta dos veces.
    await flushJobLog();
    await useJobLog.getState().load();
    expect(sent).toHaveLength(1);
  });

  it('sin latido guardado la duración cuenta como menos de un minuto', async () => {
    await leaveRunning({}, null);
    await useJobLog.getState().load();
    expect(sent).toEqual([{ t: 'job', kind: 'grbl', mode: 'cut', result: 'interrupted', min: '<1', layers: '2-3' }]);
  });

  it('sin tipo de máquina (virtual o entrada vieja) no anota nada', async () => {
    await leaveRunning({ kind: undefined }, 60);
    await useJobLog.getState().load();
    expect(useJobLog.getState().entries[0].result).toBe('interrupted');
    expect(useJobLog.getState().entries[0].kind).toBeUndefined();
    expect(sent).toEqual([]);
  });
});
