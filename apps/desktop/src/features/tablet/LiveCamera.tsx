import { Camera } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { t } from '@/i18n';
import { browserCameraEnv, CameraError, grabFrame, startCamera, stopStream, type CameraEnv, type CameraFailure } from './camera';

interface Props {
  /** La foto tomada (JPEG). La cámara se apaga al desmontar este componente. */
  onShot: (photo: Blob) => void;
  /** La cámara no abrió: la hoja ofrece el selector de archivos y muestra el aviso. */
  onFail: (why: CameraFailure) => void;
  env?: CameraEnv;
  /** Congela el cuadro (en pruebas, un doble). */
  grab?: (video: HTMLVideoElement) => Promise<Blob | null>;
}

/** Vista de la cámara en vivo con el botón «Tomar foto». Apaga la cámara al desmontarse. */
export function LiveCamera({ onShot, onFail, env, grab = grabFrame }: Props) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const [ready, setReady] = useState(false);
  const [shotFailed, setShotFailed] = useState(false);
  // Las funciones de arriba cambian de identidad en cada pintado: se leen por una referencia.
  const fail = useRef(onFail);
  fail.current = onFail;

  useEffect(() => {
    let alive = true;
    let stream: MediaStream | null = null;
    const video = videoRef.current;
    startCamera(env ?? browserCameraEnv()).then(
      (s) => {
        if (!alive) {
          stopStream(s); // se cerró la hoja mientras el navegador pedía el permiso
          return;
        }
        stream = s;
        if (video) {
          video.srcObject = s;
          void Promise.resolve(video.play?.()).catch(() => undefined);
        }
        setReady(true);
      },
      (e: unknown) => {
        if (alive) fail.current(e instanceof CameraError ? e.failure : 'other');
      },
    );
    return () => {
      alive = false;
      stopStream(stream);
      if (video) video.srcObject = null;
    };
  }, [env]);

  const shoot = async () => {
    const video = videoRef.current;
    if (!video) return;
    const photo = await grab(video);
    if (photo) onShot(photo);
    else setShotFailed(true);
  };

  return (
    <div className="tablet-camera">
      <video ref={videoRef} className="tablet-camera__video" playsInline muted autoPlay aria-label={t('tablet.camera.view')} />
      <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" disabled={!ready} onClick={() => void shoot()}>
        <Camera size={20} aria-hidden="true" />
        {t('tablet.camera.shoot')}
      </button>
      {shotFailed && (
        <p className="tablet-sheet__status" role="alert" data-kind="error">
          {t('tablet.camera.shotFailed')}
        </p>
      )}
    </div>
  );
}
