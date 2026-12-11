import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi, type LaserApi, type TelemetryEvent } from '@/api';
import { createMockApi } from '@/api/mock';
import { installCrashHooks, record, resetCrashHooks, trackError, trackFeature, trackJob, trackMachine } from './telemetry';
import { resetTelemetryThrottle } from './telemetryEvents';

let sent: TelemetryEvent[];

function useApi(kind: 'mock' | 'tauri' | 'remote', over: Partial<LaserApi> = {}) {
  sent = [];
  setApi({ ...createMockApi(), telemetryRecord: ({ event }) => (sent.push(event), Promise.resolve()), ...over }, kind);
}

beforeEach(() => {
  resetTelemetryThrottle();
  resetCrashHooks();
  useApi('tauri');
});
afterEach(() => setApi(createMockApi(), 'mock'));

describe('anotar desde la interfaz', () => {
  it('feature: un evento con n 1 y el id normalizado', () => {
    trackFeature('arrange.alignDialog');
    trackFeature('shapes.rect');
    expect(sent).toEqual([
      { t: 'feature', id: 'arrange.align_dialog', n: 1 },
      { t: 'feature', id: 'shapes.rect', n: 1 },
    ]);
  });

  it('error: código y lugar, nunca el mensaje', () => {
    trackError('[bed_overflow] /Users/ana/a.nc se sale de la cama', 'machine.start');
    expect(sent).toEqual([{ t: 'error', code: 'bed_overflow', where: 'machine.start' }]);
  });

  it('machine: conexión buena con firmware de GRBL y cama redonda; fallida con código', () => {
    trackMachine({ kind: 'grbl', firmware: 'Grbl 1.1h', bed: [410, 395], ok: true });
    trackMachine({ kind: 'ruida', error: '[ruida_no_ack] sin respuesta de 192.168.1.50', ok: false });
    trackMachine({ kind: 'ruida', firmware: 'Ruida (tarjeta 1A2B3C4D)', bed: [600, 400], ok: true });
    expect(sent).toEqual([
      { t: 'machine', kind: 'grbl', fw: 'grbl 1.1h', bed: '400x400', ok: true },
      { t: 'machine', kind: 'ruida', fw: '', bed: '', ok: false, err: 'ruida_no_ack' },
      { t: 'machine', kind: 'ruida', fw: '', bed: '600x400', ok: true },
    ]);
  });

  it('job: intervalos, no valores exactos', () => {
    trackJob({ kind: 'grbl', layerModes: ['line', 'fill', 'fill'], result: 'finished', seconds: 600 });
    expect(sent).toEqual([{ t: 'job', kind: 'grbl', mode: 'mixed', result: 'finished', min: '5-15', layers: '2-3' }]);
  });

  it('una falla del comando (síncrona o asíncrona) nunca llega a quien anota', async () => {
    const unhandled = vi.fn();
    process.on('unhandledRejection', unhandled);
    useApi('tauri', { telemetryRecord: () => Promise.reject(new Error('no')) });
    expect(() => trackFeature('shapes.rect')).not.toThrow();
    useApi('tauri', {
      telemetryRecord: () => {
        throw new Error('síncrono');
      },
    });
    expect(() => trackFeature('shapes.rect')).not.toThrow();
    await new Promise((r) => setTimeout(r, 10));
    process.off('unhandledRejection', unhandled);
    expect(unhandled).not.toHaveBeenCalled();
  });

  it('record(null) no hace nada', () => {
    record(null);
    expect(sent).toEqual([]);
  });
});

describe('la tablet no anota nada', () => {
  it('con el transporte remoto ningún evento sale', () => {
    useApi('remote');
    trackFeature('shapes.rect');
    trackError('[a] b', 'machine.start');
    trackMachine({ kind: 'grbl', firmware: 'Grbl 1.1h', bed: [400, 400], ok: true });
    trackJob({ kind: 'grbl', layerModes: ['line'], result: 'finished', seconds: 5 });
    expect(sent).toEqual([]);
  });

  it('en la tablet los ganchos de cierre ni se instalan', () => {
    useApi('remote');
    const add = vi.fn();
    installCrashHooks({ addEventListener: add });
    expect(add).not.toHaveBeenCalled();
  });
});

describe('ganchos de cierre', () => {
  function install() {
    const handlers: Record<string, (e: never) => void> = {};
    installCrashHooks({ addEventListener: ((type: string, fn: (e: never) => void) => void (handlers[type] = fn)) as Window['addEventListener'] });
    return handlers;
  }

  it('error anota crash ui con archivo y línea, sin ruta ni mensaje, una vez por at', () => {
    const h = install();
    const e = new Error('/Users/ana/secreto.svg falló');
    e.stack = `Error: /Users/ana/secreto.svg falló\n    at go (http://localhost:1420/src/features/canvas/Stage.tsx?t=9:77:3)`;
    const ev = { message: e.message, error: e, filename: 'http://localhost:1420/src/features/canvas/Stage.tsx', lineno: 77, colno: 3 } as unknown as never;
    h.error!(ev);
    h.error!(ev);
    expect(sent).toEqual([{ t: 'crash', src: 'ui', at: 'Stage.tsx:77' }]);
    expect(JSON.stringify(sent)).not.toMatch(/Users|secreto|localhost/);
  });

  it('un error sin pila usa el archivo del evento; sin nada, unknown:0', () => {
    const h = install();
    h.error!({ message: 'Script error.', error: null, filename: '', lineno: 0, colno: 0 } as unknown as never);
    h.error!({ message: 'x', error: null, filename: 'http://localhost:1420/src/App.tsx', lineno: 5, colno: 1 } as unknown as never);
    expect(sent).toEqual([
      { t: 'crash', src: 'ui', at: 'unknown:0' },
      { t: 'crash', src: 'ui', at: 'App.tsx:5' },
    ]);
  });

  it('unhandledrejection de un Error anota crash; un texto (error de un comando) no', () => {
    const h = install();
    const reason = new Error('boom');
    reason.stack = 'Error: boom\n    at f (http://localhost:1420/src/store/slice.ts:40:7)';
    h.unhandledrejection!({ reason } as unknown as never);
    h.unhandledrejection!({ reason: '[ruida_no_ack] sin respuesta' } as unknown as never);
    expect(sent).toEqual([{ t: 'crash', src: 'ui', at: 'slice.ts:40' }]);
  });

  it('ResizeObserver loop no es un cierre', () => {
    const h = install();
    h.error!({ message: 'ResizeObserver loop completed with undelivered notifications.', error: null, filename: '', lineno: 0, colno: 0 } as unknown as never);
    expect(sent).toEqual([]);
  });

  it('se instala una sola vez', () => {
    const add = vi.fn();
    installCrashHooks({ addEventListener: add });
    installCrashHooks({ addEventListener: add });
    expect(add).toHaveBeenCalledTimes(2); // error + unhandledrejection, una vez
  });
});
