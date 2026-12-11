import { ShieldCheck } from 'lucide-react';
import { useEffect, useState } from 'react';
import { getApi } from '@/api';
import { isLiveWindow } from '@/features/live/windowMode';
import { telemetryOn } from '@/lib/telemetry';
import { t } from '@/i18n';
import { useStore } from '@/store';
import { useHelpUi } from './helpStore';
import './telemetry.css';

/**
 * Tarjeta del primer arranque de una versión que manda datos anónimos (diseño: `docs/diseno-telemetria.md`,
 * sección 5). Discreta (no bloquea, no pide permiso) y aparece **solo** si esta compilación de verdad manda
 * (`telemetry_preview().enabled`): una compilación propia que no manda nada no debe decir que manda.
 * Espera a que se lean las preferencias y a que la persona ya haya elegido el modo (la pregunta del primer
 * arranque va antes). No aparece en la tablet ni en la ventana aparte de la vista en vivo. Se recuerda con
 * `telemetryNoticeSeen`, tanto con «Entendido» como al abrir «Ver qué se manda».
 */
export function TelemetryNotice() {
  const ready = useStore((s) => s.prefsLoaded && s.prefs.uiMode !== 'ask');
  const seen = useStore((s) => s.prefs.telemetryNoticeSeen);
  const setPref = useStore((s) => s.setPref);
  const openDialog = useHelpUi((s) => s.open);
  const [enabled, setEnabled] = useState(false);
  const eligible = ready && !seen && telemetryOn() && !isLiveWindow();

  useEffect(() => {
    if (!eligible) return;
    let alive = true;
    try {
      getApi()
        .telemetryPreview()
        .then((p) => alive && setEnabled(p.enabled === true))
        .catch(() => undefined);
    } catch {
      /* sin API: la tarjeta no sale */
    }
    return () => {
      alive = false;
    };
  }, [eligible]);

  if (!eligible || !enabled) return null;
  const dismiss = () => setPref('telemetryNoticeSeen', true);
  return (
    <aside className="telemetry-notice" role="region" aria-labelledby="telemetry-notice-title">
      <ShieldCheck size={16} aria-hidden="true" className="telemetry-notice__icon" />
      <div className="telemetry-notice__body">
        <p id="telemetry-notice-title" className="telemetry-notice__title">{t('telemetry.notice.title')}</p>
        <p className="telemetry-notice__text">{t('telemetry.notice.text')}</p>
        <div className="telemetry-notice__actions">
          <button
            type="button"
            className="btn"
            onClick={() => {
              dismiss();
              openDialog('telemetry');
            }}
          >
            {t('telemetry.notice.see')}
          </button>
          <button type="button" className="btn btn--accent" onClick={dismiss}>
            {t('telemetry.notice.ok')}
          </button>
        </div>
      </div>
    </aside>
  );
}
