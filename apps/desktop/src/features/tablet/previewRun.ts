import { getApi } from '@/api';
import type { DesignCutPreview, DeviceProfile, Document, JobOptions } from '@/api/types';
import { getTabletTransport } from '@/api/remote';

/**
 * Vista previa del corte en la tablet (fase T2c-B). Solo para mirar: nunca envía nada a la máquina.
 *
 * 1. Pide a la computadora el perfil de la máquina activa con el mensaje del transporte `get_device`
 *    (no es un comando; el servidor le quita puerto, host, URL, macros y posiciones antes de darlo).
 * 2. Llama a `design_cut_preview` (en la lista blanca): el motor calcula el recorrido con un punto de
 *    partida fijo, sin leer la máquina, y deja fuera las imágenes enlazadas (las cuenta).
 */

/** Lo que necesita pedir `get_device`: el transporte de la tablet. */
export interface DeviceSource {
  request<T = unknown>(cmd: string, args?: object): Promise<T>;
}

/** Perfil de la máquina de la computadora, sin datos de conexión. */
export async function fetchDevice(transport: DeviceSource = getTabletTransport()): Promise<DeviceProfile> {
  const out = await transport.request<{ device?: DeviceProfile }>('get_device', {});
  if (!out || typeof out !== 'object' || !out.device) throw new Error('get_device: invalid reply');
  return out.device;
}

export interface CutPreviewResult extends DesignCutPreview {
  /** El perfil con el que se calculó (su cama y su velocidad en vacío sirven para dibujar). */
  device: DeviceProfile;
  /** El documento que se calculó, para saber si luego cambió. */
  doc: Document;
}

export interface CutPreviewDeps {
  transport?: DeviceSource;
  designCutPreview?: (args: { doc: Document; device: DeviceProfile; options: JobOptions }) => Promise<DesignCutPreview>;
}

/** Calcula la vista previa de `doc` con `options`. Rechaza con el error del canal o del motor. */
export async function loadCutPreview(doc: Document, options: JobOptions, deps: CutPreviewDeps = {}): Promise<CutPreviewResult> {
  const device = await fetchDevice(deps.transport);
  const run = deps.designCutPreview ?? ((a) => getApi().designCutPreview(a));
  const result = await run({ doc, device, options });
  return { ...result, device, doc };
}
