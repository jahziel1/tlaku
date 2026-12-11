import { beforeEach, describe, expect, it } from 'vitest';
import { COMMAND_NAMES } from '@/api/api';
import { ALL_COMMANDS } from '@/commands';
import {
  MAX_SAME_ERROR,
  bedLabel,
  crashAt,
  crashEvent,
  errorCodeOf,
  errorEvent,
  featureId,
  firmwareLabel,
  jobMode,
  layersBucket,
  minutesBucket,
  resetTelemetryThrottle,
} from './telemetryEvents';

beforeEach(() => resetTelemetryThrottle());

// Los mismos patrones que `telemetry/schema/v1.json` (y los de `src-tauri/src/telemetry/schema.rs`).
const DOTTED_ID = /^[a-z0-9_]{1,40}(\.[a-z0-9_]{1,40}){0,3}$/;
const CRASH_AT = /^[A-Za-z0-9_.-]{1,64}(::[A-Za-z0-9_.-]{1,64}){0,6}:[0-9]{1,6}$/;

describe('id de función', () => {
  it('todos los comandos del registro dan un id que cumple el esquema (ninguno cae en other)', () => {
    for (const c of ALL_COMMANDS) {
      const id = featureId(c.id);
      expect(id, c.id).not.toBe('other');
      expect(id, c.id).toMatch(DOTTED_ID);
    }
  });

  it('pasa de camelCase a snake_case y manda other lo que no encaja', () => {
    expect(featureId('arrange.alignDialog')).toBe('arrange.align_dialog');
    expect(featureId('shapes.rect')).toBe('shapes.rect');
    expect(featureId('Raro con espacios')).toBe('other');
    expect(featureId('a'.repeat(41))).toBe('other');
    expect(featureId('')).toBe('other');
  });
});

describe('errores sin datos personales', () => {
  it('manda solo el código de Rust y el lugar, nunca el mensaje', () => {
    const ev = errorEvent('[gcode_zero_power] /Users/ana/caja secreta.nc: todos los cortes llevan S0', 'machine.start');
    expect(ev).toEqual({ t: 'error', code: 'gcode_zero_power', where: 'machine.start' });
    expect(JSON.stringify(ev)).not.toMatch(/Users|secreta|S0/);
  });

  it('un error sin código se manda como uncoded', () => {
    expect(errorEvent(new Error('No se pudo abrir C:\\Users\\ana\\a.svg'), 'file.open')).toEqual({ t: 'error', code: 'uncoded', where: 'file.open' });
    expect(errorEvent('texto suelto', 'x')).toEqual({ t: 'error', code: 'uncoded', where: 'x' });
    expect(errorCodeOf('[ruida_no_ack] nada')).toBe('ruida_no_ack');
    expect(errorCodeOf(`[${'a'.repeat(60)}] largo`)).toBe('uncoded');
  });

  it('«no hay nada que enviar» es un estado normal (lienzo vacío al abrir), no un error: no se anota', () => {
    expect(errorEvent('[nothing_to_send] No hay nada que enviar.', 'compute_job')).toBeNull();
    expect(errorEvent(new Error('[nothing_to_send] vacío'), 'machine.start')).toBeNull();
    expect(errorEvent('[bed_overflow] se sale', 'compute_job')).toEqual({ t: 'error', code: 'bed_overflow', where: 'compute_job' });
  });

  it('el lugar tiene forma de id; uno que no la tiene no se anota', () => {
    expect(errorEvent('x', '/ruta/privada')).toBeNull();
    expect(errorEvent('x', 'Con Espacios')).toBeNull();
    expect(errorEvent('x', 'arrange.alignDialog')).toMatchObject({ where: 'arrange.align_dialog' });
  });

  it('el mismo error en bucle se manda pocas veces por arranque', () => {
    const sent = Array.from({ length: 50 }, () => errorEvent('[a] b', 'machine.job')).filter(Boolean);
    expect(sent).toHaveLength(MAX_SAME_ERROR);
    expect(errorEvent('[a] b', 'machine.other')).not.toBeNull();
  });

  it('todos los comandos de Tauri sirven como lugar', () => {
    for (const name of Object.values(COMMAND_NAMES)) {
      resetTelemetryThrottle();
      expect(errorEvent('x', name), name).not.toBeNull();
    }
  });
});

describe('máquina y trabajos', () => {
  it('normaliza el firmware (minúsculas, solo [a-z0-9 ._-], 32 como mucho)', () => {
    expect(firmwareLabel('grbl', 'Grbl 1.1h')).toBe('grbl 1.1h');
    expect(firmwareLabel('grbl_hal', '  grblHAL 1.1f [x:y/z]\n')).toBe('grblhal 1.1f xyz');
    expect(firmwareLabel('fluid_nc', 'FluidNC v3.9.7 ' + 'x'.repeat(50))).toHaveLength(32);
    expect(firmwareLabel('grbl', 'ÁÉ 😀')).toBe(' ');
  });

  it('Ruida, K40 y galvo no mandan firmware (lleva número de tarjeta o de USB)', () => {
    expect(firmwareLabel('ruida', 'Ruida 6445G (tarjeta 1A2B3C4D)')).toBe('');
    expect(firmwareLabel('lhy_micro', 'M2 Nano CH341')).toBe('');
    expect(firmwareLabel('galvo', 'BJJCZ 0x9588:0x9899')).toBe('');
  });

  it('redondea la cama a 50 mm', () => {
    expect(bedLabel(410, 395)).toBe('400x400');
    expect(bedLabel(0, 100)).toBe('');
    expect(bedLabel(Number.NaN, 100)).toBe('');
    expect(bedLabel(1600, 900)).toBe('1600x900');
  });

  it('duración y capas van en intervalos', () => {
    expect([0, 59, 60, 299, 300, 899, 900, 3600, 3601].map(minutesBucket)).toEqual(['<1', '<1', '1-5', '1-5', '5-15', '5-15', '15-60', '15-60', '>60']);
    expect([0, 1, 2, 3, 4, 8, 9].map(layersBucket)).toEqual(['1', '1', '2-3', '2-3', '4-8', '4-8', '>8']);
    expect(minutesBucket(Number.NaN)).toBe('<1');
  });

  it('el modo sale de las capas, o galvo', () => {
    expect(jobMode('grbl', ['line'])).toBe('cut');
    expect(jobMode('grbl', ['fill', 'image'])).toBe('raster');
    expect(jobMode('ruida', ['line', 'image'])).toBe('mixed');
    expect(jobMode('galvo', ['line', 'fill'])).toBe('galvo');
    expect(jobMode('grbl', [])).toBe('cut');
  });
});

describe('cierres de la interfaz', () => {
  it('saca solo el nombre del archivo y la línea de una pila de V8 (desarrollo)', () => {
    const stack = 'Error: boom /Users/ana/secreto\n    at go (http://localhost:1420/src/features/shell/Panel.tsx?t=1700:12:5)\n    at x (http://localhost:1420/node_modules/.vite/deps/react.js?v=1:99:1)';
    expect(crashAt(stack)).toBe('Panel.tsx:12');
  });

  it('salta lo de node_modules y lo de dependencias', () => {
    const stack = 'Error\n    at a (http://localhost:1420/node_modules/.vite/deps/chunk-AB.js?v=3:10:2)\n    at b (http://localhost:1420/src/store/slice.ts:40:7)';
    expect(crashAt(stack)).toBe('slice.ts:40');
  });

  it('en el paquete minificado (línea 1) usa la columna', () => {
    expect(crashAt('boom@tauri://localhost/assets/index-AbC123.js:1:23456\nglobal code@')).toBe('index-AbC123.js:23456');
  });

  it('sin pila usa el archivo del evento; sin nada, unknown:0', () => {
    expect(crashAt(undefined, { file: 'http://localhost:1420/src/App.tsx?t=1', line: 7, col: 3 })).toBe('App.tsx:7');
    expect(crashAt(undefined)).toBe('unknown:0');
    expect(crashAt('Error: sin marcos')).toBe('unknown:0');
    expect(crashAt(undefined, { file: '', line: 0 })).toBe('unknown:0');
  });

  it('nunca lleva rutas, URLs ni nada fuera del esquema', () => {
    const stacks = [
      'at f (file:///C:/Users/ana/proj/src/Panel.tsx:1:1)',
      'f@tauri://localhost/assets/index-ab.js:1:9',
      'at f (/home/ana/app/src/x.tsx:300000000:1)',
      'at f (http://localhost:1420/src/a b/ñandú.tsx:3:4)',
      '',
    ];
    for (const s of stacks) {
      const at = crashAt(s);
      expect(at).toMatch(/^[A-Za-z0-9_.-]{1,64}:[0-9]{1,6}$/);
      expect(at).toMatch(CRASH_AT);
      expect(at).not.toMatch(/[\\/]/);
    }
    expect(crashAt('at f (/home/ana/app/src/x.tsx:300000000:1)')).toBe('x.tsx:999999');
  });

  it('un mismo at se manda una sola vez por arranque, con un tope', () => {
    expect(crashEvent('Panel.tsx:12')).toEqual({ t: 'crash', src: 'ui', at: 'Panel.tsx:12' });
    expect(crashEvent('Panel.tsx:12')).toBeNull();
    const sent = Array.from({ length: 60 }, (_, i) => crashEvent(`A.tsx:${i + 1}`)).filter(Boolean);
    expect(sent.length).toBeLessThan(60);
  });
});
