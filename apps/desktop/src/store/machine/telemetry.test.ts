import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi, type LaserApi, type TelemetryEvent } from '@/api';
import { createMockApi } from '@/api/mock';
import { resetTelemetryThrottle } from '@/lib/telemetryEvents';
import { resetJobLogRecorder } from '@/features/help/jobLog';
import { createAppStore } from '../index';

let sent: TelemetryEvent[];
const memory = new Map<string, string>();

async function setup(over: Partial<LaserApi> = {}, port = '/dev/cu.usbserial-1420') {
  memory.clear();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => memory.get(k) ?? null,
    setItem: (k: string, v: string) => void memory.set(k, v),
    removeItem: (k: string) => void memory.delete(k),
  });
  sent = [];
  setApi({ ...createMockApi({ latencyMs: 0 }), telemetryRecord: ({ event }) => (sent.push(event), Promise.resolve()), ...over }, 'tauri');
  const store = createAppStore();
  await store.getState().loadDevices();
  store.getState().setSelectedPort(port);
  return store;
}

beforeEach(() => {
  resetTelemetryThrottle();
  resetJobLogRecorder();
});
afterEach(() => setApi(createMockApi(), 'mock'));

describe('telemetría de la máquina', () => {
  it('conectar bien anota machine con tipo, firmware normalizado y cama redonda a 50 mm', async () => {
    const store = await setup({ connect: () => Promise.resolve({ firmware: 'Grbl 1.1h' }) });
    await store.getState().connect();
    const machine = sent.filter((e) => e.t === 'machine');
    expect(machine).toHaveLength(1);
    expect(machine[0]).toMatchObject({ t: 'machine', ok: true, fw: 'grbl 1.1h' });
    expect((machine[0] as { bed: string }).bed).toMatch(/^[0-9]+x[0-9]+$/);
    expect((machine[0] as { bed: string }).bed.split('x').every((n) => Number(n) % 50 === 0)).toBe(true);
  });

  it('conectar mal anota machine con ok false y solo el código del error', async () => {
    const store = await setup({ connect: () => Promise.reject('[serial_busy] No se pudo abrir /dev/cu.usbserial-1420 (ana)') });
    await store.getState().connect();
    const machine = sent.filter((e) => e.t === 'machine');
    expect(machine).toEqual([{ t: 'machine', kind: expect.any(String), fw: '', bed: '', ok: false, err: 'serial_busy' }]);
    expect(JSON.stringify(sent)).not.toMatch(/usbserial|ana/);
    // El mismo fallo no se cuenta además como `error` (ya lo lleva `machine.err`).
    expect(sent.filter((e) => e.t === 'error')).toEqual([]);
  });

  it('un error sin código se anota como uncoded', async () => {
    const store = await setup({ connect: () => Promise.reject('no hay respuesta') });
    await store.getState().connect();
    expect(sent.find((e) => e.t === 'machine')).toMatchObject({ ok: false, err: 'uncoded' });
  });

  it('una máquina virtual no se anota', async () => {
    const store = await setup({ connect: () => Promise.resolve({ firmware: 'Grbl 1.1h' }) }, 'virtual:falcon2');
    await store.getState().connect();
    expect(sent.filter((e) => e.t === 'machine')).toEqual([]);
  });

  it('un trabajo que termina en error anota error con el código del motor (machine.job) y un job', async () => {
    const store = await setup({ connect: () => Promise.resolve({ firmware: 'Grbl 1.1h' }) });
    await store.getState().connect();
    sent.length = 0;
    store.getState().onJob({ state: 'started', message: '', position_lost: false });
    store.getState().onJob({ state: 'error', message: '[machine_alarm] ALARM:1 en /Users/ana/caja.nc', position_lost: false });
    expect(sent.filter((e) => e.t === 'error')).toEqual([{ t: 'error', code: 'machine_alarm', where: 'machine.job' }]);
    expect(sent.filter((e) => e.t === 'job')).toEqual([{ t: 'job', kind: expect.any(String), mode: 'cut', result: 'error', min: '<1', layers: '1' }]);
    expect(JSON.stringify(sent)).not.toMatch(/Users|caja/);
  });

  it('una conexión que se cae con error anota error con lugar machine.connection', async () => {
    const store = await setup();
    store.getState().onConnection({ connected: false, port: null, error: '[link_lost] Se perdió COM3' });
    expect(sent).toEqual([{ t: 'error', code: 'link_lost', where: 'machine.connection' }]);
  });
});
