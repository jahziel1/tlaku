import { t } from '@/i18n';
import { useStore } from '@/store';
import { type FreehandSettings, useFreehandTool } from './freehandTool';
import './tool-bars.css';

const OPTIONS: readonly (keyof FreehandSettings)[] = ['autoClose', 'joinNear', 'snapAngles', 'fingerDraws', 'recognizeShapes'];

/**
 * Opciones de la herramienta Dibujo a mano: cerrar el trazo si termina cerca del inicio, unirlo a
 * extremos cercanos, enderezar a 0/45/90°, dejar que el dedo también dibuje y reconocer la forma al
 * sostener el lápiz quieto. Cada una es un botón
 * de dos estados (`aria-pressed`); los botones miden al menos 44 px de alto en pantallas táctiles.
 */
export function FreehandBar() {
  const active = useStore((s) => s.activeTool === 'freehand');
  const settings = useFreehandTool();
  if (!active) return null;
  return (
    <div className="tool-bar tool-bar--touch" role="group" aria-label={t('canvas.freehand.bar')} data-testid="freehand-bar">
      {OPTIONS.map((key) => (
        <button key={key} type="button" className="chip" aria-pressed={settings[key]} onClick={() => settings.patch({ [key]: !settings[key] })}>
          {t(`canvas.freehand.${key}`)}
        </button>
      ))}
    </div>
  );
}
