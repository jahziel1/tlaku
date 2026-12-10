import { Maximize2, Minimize2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { t } from '@/i18n';

/** ¿Deja el navegador poner la página en pantalla completa? (En iPad Safari suele ser falso: ahí sirve la app instalada.) */
export function fullscreenAvailable(doc: Pick<Document, 'fullscreenEnabled'> | null = typeof document === 'undefined' ? null : document): boolean {
  return doc?.fullscreenEnabled === true;
}

/** Botón de la cabecera de la tablet: entra y sale de pantalla completa. No se pinta si no hay soporte. */
export function FullscreenButton() {
  const available = fullscreenAvailable();
  const [on, setOn] = useState(() => available && document.fullscreenElement != null);
  useEffect(() => {
    if (!available) return;
    const sync = () => setOn(document.fullscreenElement != null);
    document.addEventListener('fullscreenchange', sync);
    return () => document.removeEventListener('fullscreenchange', sync);
  }, [available]);
  if (!available) return null;
  const label = t(on ? 'tablet.fs.exit' : 'tablet.fs.enter');
  const Icon = on ? Minimize2 : Maximize2;
  return (
    <button
      type="button"
      className="btn tablet-btn tablet-fs-btn"
      aria-label={label}
      title={label}
      aria-pressed={on}
      // `requestFullscreen` solo se permite dentro del toque del usuario: se llama directo, sin esperar nada antes.
      onClick={() => {
        const run = on ? document.exitFullscreen?.() : document.documentElement.requestFullscreen?.();
        void Promise.resolve(run).catch(() => undefined);
      }}
    >
      <Icon size={20} aria-hidden="true" />
    </button>
  );
}
