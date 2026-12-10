import type { DesignObject, TraceResult, TraceSettings } from '@/api/types';
import { DEFAULT_TRACE_SETTINGS } from '@/features/trace/settings';
import { t } from '@/i18n';
import { MAX_TRACE_BYTES, TraceInputError, traceBlob } from './traceBytes';

/**
 * Calco de una foto en la tablet (interfaz de T2b-2): la foto de la cámara se **reduce en el navegador**
 * si pasa de {@link MAX_SIDE_PX} px de lado o de 12 MiB (una foto de tablet pesa 3-10 MiB y mide más de
 * 4000 px), se manda por sus bytes (`traceBlob`) y el resultado entra al documento como **un solo paso
 * de historial** (`addObjects`), centrado en la cama. Nada toca el disco de la computadora.
 */

/** Lado máximo (px) de lo que se manda; el servidor admite hasta 8192 px y 16 megapíxeles. */
export const MAX_SIDE_PX = 4000;
/** Calidades JPEG que se prueban hasta que quepa en el límite del servidor. */
const QUALITIES = [0.9, 0.8, 0.7, 0.55, 0.4];
/** Fracción de la cama que ocupa el calco al colocarlo (se ajusta después con los campos de tamaño). */
const BED_FILL = 0.8;

/** Ajustes del calco en la tablet: los de siempre más dos controles simples. */
export interface TabletTraceOptions {
  /** 0..1: es tinta lo más oscuro que este umbral. */
  threshold: number;
  /** 1..5: 5 conserva los detalles más pequeños. */
  detail: number;
}

export const DEFAULT_TABLET_TRACE: TabletTraceOptions = { threshold: DEFAULT_TRACE_SETTINGS.threshold, detail: 3 };

/** Mancha mínima (px) por nivel de detalle; el nivel 3 es el valor por omisión del motor. */
const SPECKLE_BY_DETAIL = [20, 10, DEFAULT_TRACE_SETTINGS.speckle_px, 2, 1] as const;

export function traceSettingsFor(opts: TabletTraceOptions): TraceSettings {
  const level = Math.min(5, Math.max(1, Math.round(opts.detail)));
  return { ...DEFAULT_TRACE_SETTINGS, threshold: Math.min(1, Math.max(0, opts.threshold)), speckle_px: SPECKLE_BY_DETAIL[level - 1]! };
}

/** Lo que hace falta del navegador para reducir una imagen (se inyecta para poder probarlo sin canvas). */
export interface ImageBackend {
  /** Lee las dimensiones; `null` si no es una imagen que el navegador entienda. */
  decode(blob: Blob): Promise<{ width: number; height: number } | null>;
  /** JPEG de la imagen a `w` × `h` px con la calidad `q` (sobre fondo blanco); `null` si falla. */
  encode(blob: Blob, w: number, h: number, q: number): Promise<Blob | null>;
}

export interface Prepared {
  blob: Blob;
  width: number;
  height: number;
  /** Se tuvo que reducir (para avisarlo). */
  reduced: boolean;
}

/** Escala para que el lado mayor no pase de `max` (nunca agranda). */
export function fitSide(w: number, h: number, max = MAX_SIDE_PX): { w: number; h: number } {
  const k = Math.min(1, max / Math.max(w, h));
  return { w: Math.max(1, Math.round(w * k)), h: Math.max(1, Math.round(h * k)) };
}

/**
 * Deja la imagen lista para mandarla: PNG o JPEG; si pasa de 4000 px de lado o de 12 MiB se pasa a JPEG
 * reduciéndola (primero la calidad y luego el tamaño) hasta que quepa. Lanza `TraceInputError` con un
 * texto traducido si no se puede.
 */
export async function prepareImage(blob: Blob, backend: ImageBackend = browserBackend): Promise<Prepared> {
  if (blob.type !== 'image/png' && blob.type !== 'image/jpeg') throw new TraceInputError(t('tablet.trace.format'));
  const info = await backend.decode(blob);
  if (!info) throw new TraceInputError(t('tablet.trace.decode'));
  const target = fitSide(info.width, info.height);
  const small = target.w === info.width && target.h === info.height;
  const fits = small && blob.size <= MAX_TRACE_BYTES;
  // Un PNG que cabe se manda tal cual. Un JPEG siempre pasa por el lienzo: el navegador aplica la
  // orientación EXIF de la cámara (el servidor no) y así las proporciones que usamos son las que ve él.
  if (fits && blob.type === 'image/png') return { blob, width: info.width, height: info.height, reduced: false };
  let { w, h } = target;
  for (let round = 0; round < 8; round++) {
    const q = QUALITIES[Math.min(round, QUALITIES.length - 1)]!;
    const out = await backend.encode(blob, w, h, q);
    if (!out) throw new TraceInputError(t('tablet.trace.decode'));
    if (out.size <= MAX_TRACE_BYTES) return { blob: out, width: w, height: h, reduced: !fits };
    // Con la calidad ya al mínimo, cada vuelta además achica un 25 % por lado.
    if (round >= QUALITIES.length - 1) {
      w = Math.max(1, Math.round(w * 0.75));
      h = Math.max(1, Math.round(h * 0.75));
    }
  }
  throw new TraceInputError(t('tablet.trace.tooBig', { size: Math.ceil(blob.size / (1024 * 1024)), max: MAX_TRACE_BYTES / (1024 * 1024) }));
}

/** Implementación con `createImageBitmap` y un lienzo (en el navegador de la tablet). */
export const browserBackend: ImageBackend = {
  async decode(blob) {
    try {
      const bmp = await createImageBitmap(blob);
      const size = { width: bmp.width, height: bmp.height };
      bmp.close();
      return size;
    } catch {
      return null;
    }
  },
  async encode(blob, w, h, q) {
    try {
      const bmp = await createImageBitmap(blob);
      const canvas = document.createElement('canvas');
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        bmp.close();
        return null;
      }
      // Un PNG con transparencia saldría negro en JPEG: se pinta sobre blanco.
      ctx.fillStyle = '#fff';
      ctx.fillRect(0, 0, w, h);
      ctx.drawImage(bmp, 0, 0, w, h);
      bmp.close();
      return await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/jpeg', q));
    } catch {
      return null;
    }
  },
};

/** Tamaño en mm del calco: cabe en `BED_FILL` de la cama conservando la proporción de la foto. */
export function traceSizeMm(imageW: number, imageH: number, bed: readonly [number, number]): [number, number] {
  const k = Math.min((bed[0] * BED_FILL) / imageW, (bed[1] * BED_FILL) / imageH);
  return [imageW * k, imageH * k];
}

/** Objeto vectorial con el resultado, centrado en la cama (las curvas vienen en mm locales, 0..size). */
export function traceObject(result: Pick<TraceResult, 'paths'>, size: readonly [number, number], bed: readonly [number, number], layer: string, id: string): DesignObject {
  return {
    id,
    layer,
    transform: [1, 0, 0, 1, (bed[0] - size[0]) / 2, (bed[1] - size[1]) / 2],
    kind: { type: 'vector', paths: result.paths },
    locked: false,
    hidden: false,
    group: null,
  };
}

/** Pasos del calco, para la interfaz. */
export type TracePhase = 'idle' | 'preparing' | 'tracing';

/** Prepara la foto y la calca. Devuelve lo necesario para colocarla. */
export async function traceFile(
  file: Blob,
  opts: TabletTraceOptions,
  bed: readonly [number, number],
  onPhase: (p: TracePhase) => void = () => undefined,
  backend: ImageBackend = browserBackend,
): Promise<{ result: TraceResult; size: [number, number]; prepared: Prepared }> {
  onPhase('preparing');
  const prepared = await prepareImage(file, backend);
  const size = traceSizeMm(prepared.width, prepared.height, bed);
  onPhase('tracing');
  const result = await traceBlob(prepared.blob, traceSettingsFor(opts), size);
  return { result, size, prepared };
}
