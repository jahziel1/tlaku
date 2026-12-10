/**
 * Cámara en vivo para el calco en la tablet (T3-6). Solo con contexto seguro (HTTPS): ahí el navegador
 * deja pedir la cámara con `getUserMedia`; en HTTP no existe y la hoja del calco se queda con el selector
 * de archivos (`<input capture>`). Lo que sale de aquí (una foto JPEG) sigue el mismo camino que cualquier
 * otra: `traceImage.ts`. La lógica se separó del componente para probarla sin navegador.
 */

/** Lo que se usa del navegador (se inyecta en las pruebas). */
export interface CameraEnv {
  isSecureContext: boolean;
  mediaDevices?: { getUserMedia?: (constraints: MediaStreamConstraints) => Promise<MediaStream> } | null;
}

/** El entorno real; fuera de un navegador no hay cámara. */
export function browserCameraEnv(): CameraEnv {
  if (typeof window === 'undefined' || typeof navigator === 'undefined') return { isSecureContext: false };
  return { isSecureContext: window.isSecureContext === true, mediaDevices: navigator.mediaDevices };
}

/** ¿Se puede pedir la cámara en vivo? Falso en HTTP o si el navegador no trae `getUserMedia`. */
export function liveCameraSupported(env: CameraEnv = browserCameraEnv()): boolean {
  return env.isSecureContext && typeof env.mediaDevices?.getUserMedia === 'function';
}

/** Por qué no hubo cámara: permiso negado, sin cámara, no disponible o cualquier otro fallo. */
export type CameraFailure = 'denied' | 'none' | 'unsupported' | 'other';

export function cameraFailure(e: unknown): CameraFailure {
  const name = typeof e === 'object' && e !== null ? String((e as { name?: unknown }).name ?? '') : '';
  if (name === 'NotAllowedError' || name === 'SecurityError' || name === 'PermissionDeniedError') return 'denied';
  if (name === 'NotFoundError' || name === 'OverconstrainedError' || name === 'DevicesNotFoundError') return 'none';
  return 'other';
}

/** Error de {@link startCamera} con la causa ya clasificada. */
export class CameraError extends Error {
  constructor(readonly failure: CameraFailure) {
    super(failure);
    this.name = 'CameraError';
  }
}

/** Abre la cámara trasera (la que mira a la hoja). Lanza {@link CameraError}. */
export async function startCamera(env: CameraEnv = browserCameraEnv()): Promise<MediaStream> {
  const gum = env.mediaDevices?.getUserMedia;
  if (!env.isSecureContext || typeof gum !== 'function') throw new CameraError('unsupported');
  try {
    return await gum.call(env.mediaDevices, {
      video: { facingMode: { ideal: 'environment' }, width: { ideal: 1920 }, height: { ideal: 1080 } },
      audio: false,
    });
  } catch (e) {
    throw new CameraError(cameraFailure(e));
  }
}

/** Apaga la cámara: sin esto la luz del aparato queda encendida aunque ya no se vea. */
export function stopStream(stream: Pick<MediaStream, 'getTracks'> | null | undefined): void {
  for (const track of stream?.getTracks() ?? []) track.stop();
}

/** Calidad JPEG de la foto sacada del video. */
const SHOT_QUALITY = 0.92;

/** Congela el cuadro actual del video como JPEG; `null` si el video aún no tiene imagen o falla. */
export async function grabFrame(video: HTMLVideoElement): Promise<Blob | null> {
  const w = video.videoWidth;
  const h = video.videoHeight;
  if (!(w > 0) || !(h > 0)) return null;
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  ctx.drawImage(video, 0, 0, w, h);
  return new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/jpeg', SHOT_QUALITY));
}
