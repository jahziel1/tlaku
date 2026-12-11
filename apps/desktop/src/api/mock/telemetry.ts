import type { LaserApi } from '../api';
import type { TelemetryPreview } from '../types';

/**
 * Telemetría del modo mock: sin efecto. `telemetryPreview` devuelve un lote de ejemplo (inventado, con
 * `enabled: false`, como una compilación propia que no manda nada) para ver la pantalla «Qué datos
 * manda Tlaku». Registrar y fijar el contexto no hacen nada ni fallan.
 */
export function exampleTelemetryPreview(): TelemetryPreview {
  return {
    enabled: false,
    batch: {
      v: 1,
      sid: '8f1c0d5e2a7b4c9e8f1c0d5e2a7b4c9e',
      did: '2b77a91c5d3e4f60a2b77a91c5d3e4f6',
      app: { version: '0.1.5', os: 'macos', os_major: '15', arch: 'aarch64', locale: 'es', install: 'dmg', ui: 'full' },
      events: [
        { t: 'session_start' },
        { t: 'feature', id: 'shapes.rect', n: 4 },
        { t: 'machine', kind: 'grbl', fw: 'grbl 1.1h', bed: '400x400', ok: true },
        { t: 'job', kind: 'grbl', mode: 'mixed', result: 'finished', min: '5-15', layers: '2-3' },
        { t: 'error', code: 'gcode_zero_power', where: 'machine.start' },
      ],
    },
  };
}

export function mockTelemetry(): Pick<LaserApi, 'telemetryRecord' | 'telemetrySetContext' | 'telemetryPreview'> {
  return {
    telemetryRecord: () => Promise.resolve(),
    telemetrySetContext: () => Promise.resolve(),
    telemetryPreview: () => Promise.resolve(exampleTelemetryPreview()),
  };
}
