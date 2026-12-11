import type { DeviceKind } from '@/bindings/DeviceKind';
import type { TelemetryEvent } from '@/api/types';
import { ENGINE_ERROR, errorCode } from './errors';

/**
 * Armado de los eventos de telemetría (esquema v1: `telemetry/schema/v1.json`; lado Rust:
 * `src-tauri/src/telemetry/schema.rs`). Funciones puras, sin `@/api`, para que también las use la capa
 * `api/tauri.ts` sin ciclos. Aquí se garantiza que **nunca** salga texto libre: solo ids, códigos estables,
 * intervalos y la forma de cada campo; lo que no cabe en la lista cerrada se cambia por `other`/`uncoded`
 * o se descarta. El envío vive en `telemetry.ts`.
 */

const DOTTED_ID = /^[a-z0-9_]{1,40}(\.[a-z0-9_]{1,40}){0,3}$/;
const CODE = /^[a-z0-9_]{1,48}$/;
const CRASH_FILE = /^[A-Za-z0-9_.-]{1,64}$/;

/** Código que se manda cuando el error no trae uno estable (`[codigo] mensaje`). */
export const UNCODED = 'uncoded';
/** Valor de `crash.at` cuando no se puede sacar un archivo y una línea nuestros. */
export const UNKNOWN_AT = 'unknown:0';

/**
 * Id de un comando del registro como lo pide el esquema: `arrange.alignDialog` se manda como
 * `arrange.align_dialog`. Un id que aun así no cumple (no debería existir; una prueba lo vigila) se manda
 * como `other`.
 */
export function featureId(id: string): string {
  const snake = id.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase();
  return DOTTED_ID.test(snake) ? snake : 'other';
}

/** Igual que {@link featureId} pero `null` si no cumple (para el lugar de un error: no hay `other`). */
function placeId(id: string): string | null {
  const snake = id.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase();
  return DOTTED_ID.test(snake) ? snake : null;
}

/** Cuántas veces por arranque se manda el mismo (código, lugar): un error en bucle no inunda el lote. */
export const MAX_SAME_ERROR = 3;
const errorSeen = new Map<string, number>();

/** Para las pruebas: olvida lo ya anotado en esta ejecución. */
export function resetTelemetryThrottle(): void {
  errorSeen.clear();
  crashSeen.clear();
}

/**
 * Evento `error` con el código estable del error (el prefijo `[codigo]` que pone Rust; `uncoded` si no
 * trae) y el lugar donde ocurrió. **Nunca el mensaje.** `null` si el lugar no es válido o ya se mandó
 * {@link MAX_SAME_ERROR} veces.
 */
/**
 * Códigos que no son fallas sino un estado normal, y no se anotan. `nothing_to_send`: el diseño está vacío o
 * nada produce salida (lo devuelve, por ejemplo, el cálculo del trabajo en segundo plano con el lienzo vacío al
 * abrir la app); anotarlo haría que casi toda instalación reportara un «error» en cada arranque.
 */
const EXPECTED_CODES: ReadonlySet<string> = new Set([ENGINE_ERROR.nothingToSend]);

export function errorEvent(error: unknown, where: string): TelemetryEvent | null {
  const place = placeId(where);
  if (!place) return null;
  const raw = errorCode(error);
  if (raw && EXPECTED_CODES.has(raw)) return null;
  const code = raw && CODE.test(raw) ? raw : UNCODED;
  const key = `${code}|${place}`;
  const n = errorSeen.get(key) ?? 0;
  if (n >= MAX_SAME_ERROR) return null;
  errorSeen.set(key, n + 1);
  return { t: 'error', code, where: place };
}

/** Código de un error de conexión para `machine.err`. */
export function errorCodeOf(error: unknown): string {
  const raw = errorCode(error);
  return raw && CODE.test(raw) ? raw : UNCODED;
}

// ---- máquina y trabajos ---------------------------------------------------------------------------

/** Familias cuyo firmware es solo el nombre y la versión que dice el controlador (`Grbl 1.1h`). */
const FIRMWARE_KINDS: ReadonlySet<DeviceKind> = new Set<DeviceKind>(['grbl', 'grbl_m3', 'grbl_hal', 'fluid_nc', 'grbl_lpc', 'smoothie', 'marlin', 'custom_gcode']);

/**
 * Firmware en la forma del esquema: minúsculas, solo `[a-z0-9 ._-]`, máximo 32. Solo para las máquinas tipo
 * GRBL/Marlin; Ruida, el K40 y el galvo dan `''` porque su texto de firmware lleva el número de tarjeta, el
 * id del USB y un texto traducido (números de serie: nunca se mandan).
 */
export function firmwareLabel(kind: DeviceKind, raw: string): string {
  if (!FIRMWARE_KINDS.has(kind)) return '';
  return raw
    .trim()
    .toLowerCase()
    .replace(/\s/g, ' ')
    .replace(/[^a-z0-9 ._-]/g, '')
    .slice(0, 32);
}

/** Área de la cama redondeada a 50 mm (`400x400`); `''` si no hay medidas válidas. */
export function bedLabel(widthMm: number, heightMm: number): string {
  const round = (v: number) => Math.round(v / 50) * 50;
  const [w, h] = [round(widthMm), round(heightMm)];
  return Number.isFinite(w) && Number.isFinite(h) && w >= 50 && h >= 50 && w < 100_000 && h < 100_000 ? `${w}x${h}` : '';
}

type JobMin = Extract<TelemetryEvent, { t: 'job' }>['min'];
type JobLayers = Extract<TelemetryEvent, { t: 'job' }>['layers'];
type JobMode = Extract<TelemetryEvent, { t: 'job' }>['mode'];
export type JobResultT = Extract<TelemetryEvent, { t: 'job' }>['result'];

/** Duración del trabajo en el intervalo permitido. */
export function minutesBucket(seconds: number): JobMin {
  const m = Number.isFinite(seconds) ? Math.max(0, seconds) / 60 : 0;
  if (m < 1) return '<1';
  if (m < 5) return '1-5';
  if (m < 15) return '5-15';
  return m <= 60 ? '15-60' : '>60';
}

/** Número de capas en el intervalo permitido. */
export function layersBucket(n: number): JobLayers {
  if (n <= 1) return '1';
  if (n <= 3) return '2-3';
  return n <= 8 ? '4-8' : '>8';
}

/** Modo del trabajo: galvo, o corte / grabado / mixto según el modo de las capas que salieron. */
export function jobMode(kind: DeviceKind, layerModes: readonly string[]): JobMode {
  if (kind === 'galvo') return 'galvo';
  const cut = layerModes.some((m) => m === 'line');
  const raster = layerModes.some((m) => m === 'fill' || m === 'image');
  if (cut && raster) return 'mixed';
  return raster ? 'raster' : 'cut';
}

// ---- cierres de la interfaz ---------------------------------------------------------------------------

const crashSeen = new Set<string>();
/** Cierres distintos que se mandan como mucho por arranque. */
const MAX_CRASHES = 20;

/** Nombre de archivo y número de la primera línea de la pila que es de nuestro código. */
function firstFrame(stack: string): { file: string; line: number; col: number } | null {
  for (const frame of stack.split('\n')) {
    if (frame.includes('node_modules') || frame.includes('/.vite/deps/')) continue;
    // `at f (http://localhost:1420/src/a/Panel.tsx?t=1:12:5)` (V8) o `f@tauri://localhost/assets/index-ab.js:1:2345` (WebKit).
    const m = /([^\s()@/\\?#:]+\.(?:tsx|ts|jsx|js|mjs))(?:\?[^\s:)]*)?:(\d+)(?::(\d+))?/.exec(frame);
    if (m) return { file: m[1]!, line: Number(m[2]), col: Number(m[3] ?? 0) };
  }
  return null;
}

/**
 * `crash.at` de la interfaz: `Panel.tsx:12`, solo el nombre del archivo (nunca la ruta ni la URL). En el
 * paquete de producción (`index-ab12.js`, todo en la línea 1) se usa la columna en vez de la línea. Si no
 * se puede sacar, `unknown:0`.
 */
export function crashAt(stack: string | undefined, fallback?: { file?: string; line?: number; col?: number }): string {
  let frame = stack ? firstFrame(stack) : null;
  if (!frame && fallback?.file) {
    const f = firstFrame(`${fallback.file}:${fallback.line ?? 0}:${fallback.col ?? 0}`);
    frame = f;
  }
  if (!frame || !CRASH_FILE.test(frame.file)) return UNKNOWN_AT;
  const n = frame.line > 1 || frame.col === 0 ? frame.line : frame.col;
  return `${frame.file}:${Math.min(Math.max(0, Math.trunc(n)), 999_999)}`;
}

/** Evento `crash` de la interfaz; `null` si ese `at` ya se mandó en este arranque (o ya hay demasiados). */
export function crashEvent(at: string): TelemetryEvent | null {
  if (crashSeen.has(at) || crashSeen.size >= MAX_CRASHES) return null;
  crashSeen.add(at);
  return { t: 'crash', src: 'ui', at };
}
