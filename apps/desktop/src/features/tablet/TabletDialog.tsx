import { TriangleAlert } from 'lucide-react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { getApi } from '@/api';
import type { DesignRemoteSession, DesignRemoteStatus } from '@/api/api';
import { Frame } from '@/features/help/HelpFrame';
import { useHelpUi } from '@/features/help/helpStore';
import { locale, t } from '@/i18n';
import { rootFileName, saveRootCertificate } from './rootFile';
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

/** `AB:CD:…` (32 bytes) -> filas de ocho bytes, para compararla a ojo con la de la tablet. */
export function fingerprintRows(fp: string): string[] {
  const bytes = fp.split(':').filter(Boolean);
  const rows: string[] = [];
  for (let i = 0; i < bytes.length; i += 8) rows.push(bytes.slice(i, i + 8).join(' '));
  return rows;
}

/** Días antes del vencimiento de la raíz en que el diálogo empieza a avisar. */
export const EXPIRY_WARN_DAYS = 30;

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

/** Avisos del certificado: cambió, una tablet no confía, o está por vencer. */
function TlsNotices({ status, now }: { status: DesignRemoteStatus | null; now: number }) {
  if (!status) return null;
  const notes: string[] = [];
  if (status.root_regenerated) notes.push(t('tablet.tls.changed'));
  if (status.tls_rejects > 0) {
    notes.push(status.tls_last_reject_ip ? t('tablet.tls.untrusted.ip', { ip: status.tls_last_reject_ip }) : t('tablet.tls.untrusted'));
  }
  const end = status.root_not_after;
  if (end !== null) {
    if (end <= now) notes.push(t('tablet.tls.expired'));
    else if (end - now <= EXPIRY_WARN_DAYS * 86_400_000) notes.push(t('tablet.tls.expires', { date: new Date(end).toLocaleDateString(locale(), { dateStyle: 'long' }) }));
  }
  if (notes.length === 0) return null;
  return (
    <div role="status" className="tablet-notices">
      {notes.map((n) => (
        <p key={n} className="help__warnnote">{n}</p>
      ))}
    </div>
  );
}

interface Step1Props {
  status: DesignRemoteStatus | null;
  open: boolean;
  onOpen: (open: boolean) => void;
  setupWasOpen: boolean;
  onSetupOpen: () => void;
  onSaveRoot: () => void;
  savedPath: string | null;
}

/** Paso 1 (una vez por tablet): instalar el certificado raíz. Se pliega cuando una tablet ya confía. */
function Step1({ status, open, onOpen, setupWasOpen, onSetupOpen, onSaveRoot, savedPath }: Step1Props) {
  const fp = status?.root_fingerprint ?? null;
  if (!open) {
    return (
      <fieldset className="set-group">
        <legend className="panel-title">{t('tablet.tls.step1')}</legend>
        <p className="hint">{t('tablet.tls.step1.done')}</p>
        <div>
          <button type="button" className="btn" onClick={() => onOpen(true)}>{t('tablet.tls.step1.reopen')}</button>
        </div>
      </fieldset>
    );
  }
  return (
    <fieldset className="set-group">
      <legend className="panel-title">{t('tablet.tls.step1')}</legend>
      {status?.setup_url && status.setup_qr_svg ? (
        <div className="tablet-pair">
          <img className="tablet-qr" src={svgDataUrl(status.setup_qr_svg)} alt={t('tablet.tls.setup.qr.alt')} width={208} height={208} />
          <div className="tablet-side">
            <p className="hint">{t('tablet.tls.setup.hint')}</p>
            <div className="field">
              <span className="field__label">{t('tablet.url')}</span>
              <span className="tablet-url">{status.setup_url}</span>
            </div>
            <p className="hint">{t('tablet.tls.setup.closes', { time: clock(status.setup_expires_in_s ?? 0) })}</p>
          </div>
        </div>
      ) : (
        <div className="tablet-side">
          {setupWasOpen && <p className="hint">{t('tablet.tls.setup.closed')}</p>}
          <div>
            <button type="button" className="btn" onClick={onSetupOpen}>{t('tablet.tls.setup.open')}</button>
          </div>
        </div>
      )}
      {fp && (
        <div className="field">
          <span className="field__label" id="tablet-fp-label">{t('tablet.tls.fingerprint')}</span>
          <code className="tablet-fp" aria-labelledby="tablet-fp-label">
            {fingerprintRows(fp).map((row) => (
              <span key={row} className="tablet-fp__row">{row}</span>
            ))}
          </code>
        </div>
      )}
      <div className="tablet-side">
        <div className="tablet-actions">
          <button type="button" className="btn" disabled={!fp} onClick={onSaveRoot} title={fp ? rootFileName(fp) : undefined}>
            {t('tablet.tls.save')}
          </button>
          {status?.tls_trusted_once && (
            <button type="button" className="btn" onClick={() => onOpen(false)}>{t('tablet.tls.step1.fold')}</button>
          )}
        </div>
        <p className="hint">{t('tablet.tls.send.hint')}</p>
        {savedPath && <p className="hint" role="status">{t('tablet.tls.saved', { path: savedPath })}</p>}
      </div>
    </fieldset>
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
  /** ¿HTTPS? Encendido, lo que dice el servidor; apagado, lo que se usará al encender. */
  tls: boolean;
  onTls: (next: boolean) => void;
  /** ¿Está desplegado el paso 1 (instalar el certificado)? */
  step1Open: boolean;
  onStep1: (open: boolean) => void;
  /** ¿Se abrió ya el puerto de instalación en esta ventana? (para avisar que se cerró) */
  setupWasOpen: boolean;
  onSetupOpen: () => void;
  onSaveRoot: () => void;
  /** Ruta donde se guardó el certificado hace un momento. */
  savedPath: string | null;
  onRegenerate: () => void;
  /** Ahora, en ms (se inyecta para poder probar el aviso de vencimiento). */
  now?: number;
}

/** Interfaz del diálogo (sin lógica): recibe todo por propiedades para poder probarla. */
export function TabletView({ status, ip, onIp, onToggle, onNewCode, onKick, failure, tls, onTls, step1Open, onStep1, setupWasOpen, onSetupOpen, onSaveRoot, savedPath, onRegenerate, now }: TabletViewProps) {
  const ipId = useId();
  const [confirming, setConfirming] = useState(false);
  const running = status?.running === true;
  const addrs = status?.addrs ?? [];
  const recommended = addrs.find((a) => a.recommended)?.ip ?? '';
  const tlsOn = running && tls;
  return (
    <div className="help__body tablet">
      <p>{t('tablet.intro')}</p>
      <p className="help__warnnote">{t('tablet.safety')}</p>

      <fieldset className="set-group">
        <legend className="panel-title">{t('tablet.tls.title')}</legend>
        <label className="set-check">
          <input type="checkbox" checked={tls} onChange={(e) => onTls(e.target.checked)} />
          {t('tablet.tls.toggle')}
        </label>
        {tls ? (
          <p className="hint">{t('tablet.tls.intro')}</p>
        ) : (
          <p className="warn-line">
            <TriangleAlert size={14} aria-hidden="true" />
            <span>{t('tablet.tls.off.warn')}</span>
          </p>
        )}
      </fieldset>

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

          {tlsOn && (
            <TlsNotices status={status} now={now ?? Date.now()} />
          )}

          {tlsOn && (
            <Step1
              status={status}
              open={step1Open}
              onOpen={onStep1}
              setupWasOpen={setupWasOpen}
              onSetupOpen={onSetupOpen}
              onSaveRoot={onSaveRoot}
              savedPath={savedPath}
            />
          )}

          <fieldset className="set-group">
            <legend className="panel-title">{tlsOn ? t('tablet.tls.step2') : t('tablet.qr.title')}</legend>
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

          {tlsOn && (
            <div className="tablet-regen">
              {confirming ? (
                <div className="help__warnnote" role="alertdialog" aria-label={t('tablet.tls.regenerate')}>
                  <p>{t('tablet.tls.regenerate.confirm')}</p>
                  <div className="tablet-actions">
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        setConfirming(false);
                        onRegenerate();
                      }}
                    >
                      {t('tablet.tls.regenerate.yes')}
                    </button>
                    <button type="button" className="btn" data-autofocus onClick={() => setConfirming(false)}>
                      {t('tablet.tls.cancel')}
                    </button>
                  </div>
                </div>
              ) : (
                <button type="button" className="btn" onClick={() => setConfirming(true)}>
                  {t('tablet.tls.regenerate')}
                </button>
              )}
            </div>
          )}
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
  /** Modo elegido con el servidor apagado; encendido manda el del servidor. */
  const [tlsPref, setTlsPref] = useState<boolean | null>(null);
  /** `null` = el paso 1 se pliega solo cuando una tablet ya confía; si la persona lo toca, manda ella. */
  const [step1, setStep1] = useState<boolean | null>(null);
  const [setupWasOpen, setSetupWasOpen] = useState(false);
  const [savedPath, setSavedPath] = useState<string | null>(null);

  const running = status?.running === true;
  const tls = running ? status.tls : (tlsPref ?? status?.tls ?? true);
  const step1Open = step1 ?? !status?.tls_trusted_once;
  const setupLive = !!status?.setup_url;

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

  // El puerto de instalación solo vive mientras el paso 1 está a la vista: al plegarlo se cierra.
  useEffect(() => {
    if (!step1Open && setupLive) run(() => getApi().designRemoteSetupClose());
  }, [step1Open, setupLive, run]);

  // ...y al cerrar el diálogo (con la X, Esc o el fondo; el componente se desmonta).
  const setupLiveRef = useRef(false);
  setupLiveRef.current = setupLive;
  useEffect(
    () => () => {
      if (setupLiveRef.current) void getApi().designRemoteSetupClose().catch(() => undefined);
    },
    [],
  );

  const config = (enabled: boolean, nextIp: string | null, nextTls: boolean) => ({ config: { enabled, ip: nextIp, tls: nextTls } });

  const onClose = () => {
    if (setupLiveRef.current) {
      setupLiveRef.current = false;
      void getApi().designRemoteSetupClose().catch(() => undefined);
    }
    close();
  };

  return (
    <Frame id="tablet-title" title={t('tablet.title')} wide onClose={onClose}>
      <TabletView
        status={status}
        ip={ip}
        failure={failure}
        tls={tls}
        onTls={(next) => {
          setTlsPref(next);
          if (running) run(() => getApi().designRemoteConfigure(config(true, ip, next)));
        }}
        onIp={(next) => {
          setIp(next);
          run(() => getApi().designRemoteConfigure(config(true, next, tls)));
        }}
        onToggle={() => run(() => getApi().designRemoteConfigure(config(!running, ip, tls)))}
        onNewCode={() => run(() => getApi().designRemoteNewCode())}
        onKick={(s) => run(() => getApi().designRemoteKick({ id: s.id }))}
        step1Open={step1Open}
        onStep1={setStep1}
        setupWasOpen={setupWasOpen}
        onSetupOpen={() => {
          setSetupWasOpen(true);
          run(() => getApi().designRemoteSetupOpen());
        }}
        savedPath={savedPath}
        onSaveRoot={() => {
          const fp = status?.root_fingerprint;
          if (!fp) return;
          saveRootCertificate(fp).then(
            (path) => {
              if (path) {
                setSavedPath(path);
                setFailure(null);
              }
            },
            (e: unknown) => setFailure(String(e)),
          );
        }}
        onRegenerate={() => {
          setStep1(null);
          setSavedPath(null);
          setSetupWasOpen(false);
          run(() => getApi().designRemoteTlsRegenerate());
        }}
      />
      <p>
        <button type="button" className="btn" onClick={() => openManual('06c-disenar-desde-tablet.md')}>
          {t('tablet.manual')}
        </button>
      </p>
    </Frame>
  );
}
