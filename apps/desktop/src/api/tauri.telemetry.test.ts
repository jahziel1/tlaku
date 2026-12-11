import { beforeEach, describe, expect, it, vi } from 'vitest';
import { resetTelemetryThrottle } from '@/lib/telemetryEvents';

const invoke = vi.fn<(cmd: string, args?: unknown) => Promise<unknown>>();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (cmd: string, args?: unknown) => invoke(cmd, args) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));

import { createTauriApi } from './tauri';

const sentEvents = () => invoke.mock.calls.filter(([c]) => c === 'telemetry_record').map(([, a]) => (a as { event: unknown }).event);

beforeEach(() => {
  invoke.mockReset();
  resetTelemetryThrottle();
});

describe('telemetría de los errores de comandos (api/tauri.ts)', () => {
  it('un comando que rechaza anota error con su código y su nombre, sin el mensaje, y el rechazo sigue igual', async () => {
    const message = '[gcode_zero_power] /Users/ana/caja.nc: todos los cortes llevan S0';
    invoke.mockImplementation((cmd) => (cmd === 'export_gcode' ? Promise.reject(message) : Promise.resolve()));
    const api = createTauriApi();
    await expect(api.exportGcode({} as never)).rejects.toBe(message);
    await Promise.resolve();
    expect(sentEvents()).toEqual([{ t: 'error', code: 'gcode_zero_power', where: 'export_gcode' }]);
    expect(JSON.stringify(sentEvents())).not.toMatch(/Users|caja|S0/);
  });

  it('un error sin código se anota como uncoded', async () => {
    invoke.mockImplementation((cmd) => (cmd === 'list_ports' ? Promise.reject('no se pudo listar los puertos de ana') : Promise.resolve()));
    await expect(createTauriApi().listPorts()).rejects.toBeTruthy();
    expect(sentEvents()).toEqual([{ t: 'error', code: 'uncoded', where: 'list_ports' }]);
  });

  it('connect no se anota aquí (lo anota el evento machine) ni los comandos de telemetría (bucle)', async () => {
    invoke.mockImplementation(() => Promise.reject('[ruida_no_ack] x'));
    const api = createTauriApi();
    await expect(api.connect({} as never)).rejects.toBeTruthy();
    await expect(api.telemetryRecord({ event: { t: 'feature', id: 'a.b', n: 1 } })).rejects.toBeTruthy();
    // Solo la llamada que hizo la propia prueba: ningún error de `connect` ni de `telemetry_*` generó otra.
    expect(invoke.mock.calls.map(([c]) => c)).toEqual(['connect', 'telemetry_record']);
  });

  it('un comando que sale bien no anota nada', async () => {
    invoke.mockResolvedValue([]);
    await createTauriApi().listPorts();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('el mismo error en bucle se anota pocas veces', async () => {
    invoke.mockImplementation((cmd) => (cmd === 'list_ports' ? Promise.reject('fallo') : Promise.resolve()));
    const api = createTauriApi();
    for (let i = 0; i < 20; i++) await api.listPorts().catch(() => undefined);
    expect(sentEvents()).toHaveLength(3);
  });
});
