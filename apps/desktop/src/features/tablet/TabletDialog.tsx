import { TriangleAlert } from 'lucide-react';
import { useCallback, useEffect, useId, useState } from 'react';
import { getApi } from '@/api';
import type { DesignRemoteSession, DesignRemoteStatus } from '@/api/api';
import { Frame } from '@/features/help/HelpFrame';
import { useHelpUi } from '@/features/help/helpStore';
import { t } from '@/i18n';
import './tablet.css';

/** Cada cuánto la ventana vuelve a preguntar quién está conectado (ms). */
export const POLL_MS = 2000;

/** Imagen (data URL) de un SVG: así el QR no se inserta como HTML en la ventana. */
export const svgDataUrl = (svg: string) => `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;

/** `95` -> `1:35`. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

function SessionRow({ session, onKick }: { session: DesignRemoteSession; onKick: (s: DesignRemoteSession) => void }) {
  const who = `${session.label} · ${session.ip}`;
  const sub = session.editor ? (session.connected ? t('tablet.session.editor') : t('tablet.session.reserved')) : t('tablet.session.paired');
  return (
    <li className="tablet-session">
      <span className="tablet-dot" data-on={session.editor && session.connected} aria-hidden="true" />
      <div className="tablet-session__who">
        <div>{who}</div>
        <div className="tablet-session__sub">{sub}</div>
      </div>
      <button type="button" className="btn" aria-label={t('tablet.kickLabel', { who })} onClick={() => onKick(session)}>
        {t('tablet.kick')}
      </button>
    </li>
  );
}

export interface TabletViewProps {
  status: DesignRemoteStatus | null;
  /** IP elegida por la persona; `null` = la recomendada. */
  ip: string | null;
  onIp: (ip: string | null) => void;
  onToggle: () => void;
  onNewCode: () => void;
  onKick: (session: DesignRemoteSession) => void;
  /** Error de la última llamada a la app (distinto del `error` de arranque del servidor). */
  failure?: string | null;
}

/** Interfaz del diálogo (sin lógica): recibe todo por propiedades para poder probarla. */
export function TabletView({ status, ip, onIp, onToggle, onNewCode, onKick, failure }: TabletViewProps) {
  const ipId = useId();
  const running = status?.running === true;
  const addrs = status?.addrs ?? [];
  const recommended = addrs.find((a) => a.recommended)?.ip ?? '';
  return (
    <div className="help__body tablet">
      <p>{t('tablet.intro')}</p>
      <p className="help__warnnote">{t('tablet.safety')}</p>
      <p className="warn-line">
        <TriangleAlert size={14} aria-hidden="true" />
        <span>{t('tablet.warn.http')}</span>
      </p>

      <div className="tablet-row">
        <p role="status" className={status?.error ? 'hint hint--danger' : 'hint'}>
          {status?.error ? t('tablet.status.error', { error: status.error }) : running ? t('tablet.status.on', { ip: status?.ip ?? '', port: status?.port ?? 0 }) : t('tablet.status.off')}
        </p>
        <button type="button" className="btn" data-autofocus onClick={onToggle}>
          {running ? t('tablet.disable') : t('tablet.enable')}
        </button>
      </div>
      {failure && <p className="help__warnnote" role="alert">{failure}</p>}

      {running && (
        <>
          {addrs.length > 1 && (
            <div className="field">
              <label className="field__label" htmlFor={ipId}>{t('tablet.ip')}</label>
              <select id={ipId} className="select" value={ip ?? ''} onChange={(e) => onIp(e.target.value || null)}>
                <option value="">{t('tablet.ip.auto', { ip: recommended })}</option>
                {addrs.map((a) => (
                  <option key={a.ip} value={a.ip}>{`${a.ip} (${a.name})`}</option>
                ))}
              </select>
              <p className="hint">{t('tablet.ip.hint')}</p>
            </div>
          )}

          <fieldset className="set-group">
            <legend className="panel-title">{t('tablet.qr.title')}</legend>
            {status?.qr_svg && status.pair_url ? (
              <div className="tablet-pair">
                <img className="tablet-qr" src={svgDataUrl(status.qr_svg)} alt={t('tablet.qr.alt')} width={208} height={208} />
                <div className="tablet-side">
                  <p className="hint">{t('tablet.qr.hint')}</p>
                  <div className="field">
                    <span className="field__label">{t('tablet.url')}</span>
                    <span className="tablet-url">{status.url}</span>
                  </div>
                  <p className="hint">{t('tablet.code.expires', { time: clock(status.code_expires_in_s ?? 0) })}</p>
                  <div>
                    <button type="button" className="btn" onClick={onNewCode}>{t('tablet.code.new')}</button>
                  </div>
                </div>
              </div>
            ) : (
              <div className="tablet-side">
                <p className="hint">{t('tablet.code.none')}</p>
                <div>
                  <button type="button" className="btn" onClick={onNewCode}>{t('tablet.code.new')}</button>
                </div>
              </div>
            )}
          </fieldset>

          <fieldset className="set-group">
            <legend className="panel-title">{t('tablet.editor.title')}</legend>
            <p role="status" className="hint">
              {status?.editor ? t('tablet.editor.busy', { who: status.editor.label }) : t('tablet.editor.free')}
            </p>
            <h3 className="panel-title">{t('tablet.sessions.title')}</h3>
            {(status?.sessions.length ?? 0) === 0 ? (
              <p className="hint">{t('tablet.sessions.none')}</p>
            ) : (
              <ul className="tablet-sessions">
                {status?.sessions.map((s) => (
                  <SessionRow key={s.id} session={s} onKick={onKick} />
                ))}
              </ul>
            )}
          </fieldset>
        </>
      )}
    </div>
  );
}

/**
 * Ayuda > «Diseñar desde una tablet…»: enciende el servidor que le da el editor a la tablet, muestra
 * el QR con el código de un solo uso y dice si la tablet está conectada. No controla la máquina.
 */
export function TabletDialog() {
  const close = useHelpUi((s) => s.close);
  const openManual = useHelpUi((s) => s.openManual);
  const [status, setStatus] = useState<DesignRemoteStatus | null>(null);
  const [ip, setIp] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const run = useCallback((call: () => Promise<DesignRemoteStatus>) => {
    call().then(
      (s) => {
        setStatus(s);
        setFailure(null);
      },
      (e: unknown) => setFailure(String(e)),
    );
  }, []);

  useEffect(() => {
    let alive = true;
    const load = () => {
      getApi()
        .designRemoteStatus()
        .then((s) => alive && setStatus(s))
        .catch((e: unknown) => alive && setFailure(String(e)));
    };
    load();
    const timer = setInterval(load, POLL_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, []);

  return (
    <Frame id="tablet-title" title={t('tablet.title')} wide onClose={close}>
      <TabletView
        status={status}
        ip={ip}
        failure={failure}
        onIp={(next) => {
          setIp(next);
          run(() => getApi().designRemoteConfigure({ config: { enabled: true, ip: next } }));
        }}
        onToggle={() => run(() => getApi().designRemoteConfigure({ config: { enabled: !status?.running, ip } }))}
        onNewCode={() => run(() => getApi().designRemoteNewCode())}
        onKick={(s) => run(() => getApi().designRemoteKick({ id: s.id }))}
      />
      <p>
        <button type="button" className="btn" onClick={() => openManual('06c-disenar-desde-tablet.md')}>
          {t('tablet.manual')}
        </button>
      </p>
    </Frame>
  );
}
