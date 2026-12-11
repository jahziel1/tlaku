import { getApi, getApiKind, type TelemetryEvent } from '@/api';
import type { DeviceKind } from '@/bindings/DeviceKind';
import { bedLabel, crashAt, crashEvent, errorCodeOf, errorEvent, featureId, firmwareLabel, jobMode, layersBucket, minutesBucket, type JobResultT } from './telemetryEvents';

/**
 * Telemetría de uso y errores, lado de la interfaz (diseño: `docs/diseno-telemetria.md`; qué se anota y
 * dónde: `docs/app-api/telemetria.md`). La interfaz **solo anota**: el comando `telemetry_record` valida
 * contra la lista cerrada y Rust agrega, guarda y manda (y no manda nada si esta compilación no trae la
 * dirección del servidor). No hay interruptor aquí.
 *
 * - Cada llamada es «dispara y olvida»: nunca espera, nunca lanza y nunca muestra un error de telemetría.
 * - **La tablet y los transportes sin motor no anotan nada**: con el transporte `remote` todo es un no-op
 *   (esos comandos ni están en la lista blanca de la tablet).
 * - Nada de texto libre: ver `telemetryEvents.ts`.
 */

/** ¿Anota esta ventana? No en la tablet (transporte `remote`). */
export function telemetryOn(): boolean {
  try {
    return getApiKind() !== 'remote';
  } catch {
    return false;
  }
}

/** Manda un evento ya armado. No-op en la tablet; cualquier falla (incluso síncrona) se traga. */
export function record(event: TelemetryEvent | null): void {
  if (!event || !telemetryOn()) return;
  try {
    void getApi()
      .telemetryRecord({ event })
      .catch(() => undefined);
  } catch {
    /* la telemetría nunca molesta */
  }
}

/**
 * Un comando del registro se ejecutó. Se manda **un evento por ejecución con `n: 1`**: ejecutar un
 * comando es una acción humana (unas pocas por segundo como mucho) y Rust ya suma por id, así que no hace
 * falta un búfer en la interfaz; mandarlo en el acto además evita perder conteos al cerrar la ventana.
 */
export function trackFeature(commandId: string): void {
  record({ t: 'feature', id: featureId(commandId), n: 1 });
}

/** Un error con su lugar (id de comando o módulo, `machine.job`). Solo el código estable, nunca el mensaje. */
export function trackError(error: unknown, where: string): void {
  if (telemetryOn()) record(errorEvent(error, where));
}

/** Resultado de un intento de conectar. En una máquina virtual no se anota (no es una máquina real). */
export function trackMachine(a: { kind: DeviceKind; firmware: string; bed: readonly [number, number]; ok: true } | { kind: DeviceKind; error: unknown; ok: false }): void {
  if (a.ok) {
    record({ t: 'machine', kind: a.kind, fw: firmwareLabel(a.kind, a.firmware), bed: bedLabel(a.bed[0], a.bed[1]), ok: true });
  } else {
    record({ t: 'machine', kind: a.kind, fw: '', bed: '', ok: false, err: errorCodeOf(a.error) });
  }
}

/** Fin de un trabajo: solo intervalos (duración y capas), nunca valores exactos. */
export function trackJob(a: { kind: DeviceKind; layerModes: readonly string[]; result: JobResultT; seconds: number }): void {
  record({ t: 'job', kind: a.kind, mode: jobMode(a.kind, a.layerModes), result: a.result, min: minutesBucket(a.seconds), layers: layersBucket(a.layerModes.length) });
}

let hooked = false;

/**
 * Ganchos de cierre de la interfaz: `error` y `unhandledrejection` anotan `crash {src: "ui", at}` con
 * `Archivo.tsx:línea` (solo el nombre del archivo), una vez por arranque por cada `at`. De un rechazo solo
 * cuentan los `Error` de JavaScript: los de comandos de Tauri llegan como texto y ya se anotaron como
 * `error` en `api/tauri.ts`. Se instala una sola vez; no hace nada en la tablet.
 */
export function installCrashHooks(target: Pick<Window, 'addEventListener'> = window): void {
  if (hooked || !telemetryOn()) return;
  hooked = true;
  target.addEventListener('error', (e: ErrorEvent) => {
    // Aviso inofensivo del navegador, no un cierre.
    if (typeof e.message === 'string' && e.message.startsWith('ResizeObserver loop')) return;
    const stack = e.error instanceof Error ? e.error.stack : undefined;
    record(crashEvent(crashAt(stack, { file: e.filename, line: e.lineno, col: e.colno })));
  });
  target.addEventListener('unhandledrejection', (e: PromiseRejectionEvent) => {
    if (!(e.reason instanceof Error)) return;
    record(crashEvent(crashAt(e.reason.stack)));
  });
}

/** Para las pruebas: permite instalar los ganchos otra vez. */
export function resetCrashHooks(): void {
  hooked = false;
}
