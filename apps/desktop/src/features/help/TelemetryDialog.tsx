import { useEffect, useState } from 'react';
import { getApi } from '@/api';
import type { TelemetryPreview } from '@/api/types';
import { getLanguage, t, type I18nKey } from '@/i18n';
import { CopyButton } from './CopyButton';
import { Frame } from './HelpFrame';
import { useHelpUi } from './helpStore';
import { PRIVACY_URL } from './links';
import { openExternal } from './openExternal';

/** Capítulo del manual con lo mismo que la página pública. */
export const TELEMETRY_MANUAL_PAGE = '17-privacidad-y-datos.md';

/** Dirección de la página pública según el idioma de la interfaz. */
export const privacyUrl = (): string => PRIVACY_URL[getLanguage()];

/** El lote tal como saldría: JSON con sangría de dos espacios. */
export const batchJson = (preview: TelemetryPreview): string => JSON.stringify(preview.batch, null, 2);

const SENDS: readonly I18nKey[] = ['telemetry.sends.1', 'telemetry.sends.2', 'telemetry.sends.3', 'telemetry.sends.4', 'telemetry.sends.5'];

/**
 * Ayuda > «Qué datos manda Tlaku…»: qué se manda y qué nunca, el próximo lote tal cual saldría (el que
 * arma Rust con `telemetry_preview`, sin sacarlo de la memoria), si esta compilación manda o no, y el
 * enlace a la página pública. Solo lee: no hay nada que apagar aquí (el interruptor es de compilación).
 */
export function TelemetryDialog() {
  const close = useHelpUi((s) => s.close);
  const openManual = useHelpUi((s) => s.openManual);
  const [preview, setPreview] = useState<TelemetryPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [linkFailed, setLinkFailed] = useState(false);

  useEffect(() => {
    let alive = true;
    getApi()
      .telemetryPreview()
      .then((p) => alive && setPreview(p))
      .catch((e: unknown) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, []);

  const url = privacyUrl();
  const json = preview ? batchJson(preview) : '';

  return (
    <Frame id="help-telemetry-title" title={t('telemetry.title')} wide onClose={close}>
      <div className="help__body telemetry">
        <p>{t('telemetry.intro')}</p>

        <section aria-labelledby="telemetry-sends">
          <h3 id="telemetry-sends">{t('telemetry.sends.title')}</h3>
          <ul>
            {SENDS.map((k) => (
              <li key={k}>{t(k)}</li>
            ))}
          </ul>
        </section>

        <section aria-labelledby="telemetry-never">
          <h3 id="telemetry-never">{t('telemetry.never.title')}</h3>
          <p>{t('telemetry.never.text')}</p>
        </section>

        <p>{t('telemetry.noid')}</p>

        {preview && (
          <p className="telemetry__state" data-enabled={preview.enabled} role="status">
            {preview.enabled ? t('telemetry.state.on') : t('telemetry.state.off')}
          </p>
        )}

        <section aria-labelledby="telemetry-batch">
          <div className="mcp__clienthead">
            <h3 id="telemetry-batch">{t('telemetry.batch.title')}</h3>
            {preview && <CopyButton text={json} label={t('telemetry.batch.copy')} />}
          </div>
          <p className="hint">{t('telemetry.batch.hint')}</p>
          {!preview && !error && <p className="hint" role="status">{t('telemetry.batch.loading')}</p>}
          {error && <p className="help__warnnote" role="alert">{t('telemetry.batch.error', { error })}</p>}
          {preview && (
            // Enfocable con el teclado: el bloque puede desbordar y hay que poder desplazarlo.
            // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
            <pre className="mcp__code" tabIndex={0}>
              <code>{json}</code>
            </pre>
          )}
        </section>

        <div className="telemetry__actions">
          <button
            type="button"
            className="btn"
            data-autofocus
            onClick={() => {
              setLinkFailed(false);
              void openExternal(url).then((ok) => setLinkFailed(!ok));
            }}
          >
            {t('telemetry.page')}
          </button>
          <button type="button" className="btn" onClick={() => openManual(TELEMETRY_MANUAL_PAGE)}>
            {t('telemetry.manual')}
          </button>
        </div>
        {linkFailed && <p className="help__warnnote" role="alert">{t('telemetry.pageFailed', { url })}</p>}
      </div>
    </Frame>
  );
}
