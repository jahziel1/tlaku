import { getApi } from '@/api';
import type { TraceResult, TraceSettings } from '@/api/types';
import { t } from '@/i18n';

/**
 * Calco desde la tablet: la imagen (de la cámara o de la galería) viaja **por sus bytes** al comando
 * `trace_image_bytes` de la computadora, que la vectoriza sin tocar su disco. Nunca una ruta. Los
 * límites son los del servidor (`edit/trace.rs`: 12 MiB, PNG o JPEG); aquí se comprueban antes para
 * no subir de más. La interfaz del calco (elegir la foto, reducirla, los ajustes y colocar el resultado) es `traceImage.ts` y `TraceSheet.tsx`.
 */

/** Tamaño máximo de la imagen, igual que `MAX_TRACE_BYTES` del servidor. */
export const MAX_TRACE_BYTES = 12 * 1024 * 1024;

export class TraceInputError extends Error {}

/** Base64 de unos bytes (por tramos, para que una foto grande no desborde la pila). */
export function bytesToBase64(bytes: Uint8Array): string {
  let out = '';
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) out += String.fromCharCode(...bytes.subarray(i, i + step));
  return btoa(out);
}

/** Calca una imagen (`File` o `Blob` PNG/JPEG) en un área de `size_mm`. Lanza `TraceInputError` si no sirve a simple vista. */
export async function traceBlob(blob: Blob, settings: TraceSettings, sizeMm: [number, number]): Promise<TraceResult> {
  if (blob.size > MAX_TRACE_BYTES) {
    throw new TraceInputError(t('tablet.trace.tooBig', { size: Math.ceil(blob.size / (1024 * 1024)), max: MAX_TRACE_BYTES / (1024 * 1024) }));
  }
  if (blob.type !== 'image/png' && blob.type !== 'image/jpeg') throw new TraceInputError(t('tablet.trace.format'));
  const data = bytesToBase64(new Uint8Array(await blob.arrayBuffer()));
  return getApi().traceImageBytes({ data, settings, size_mm: sizeMm });
}
