import { useEffect, useState } from 'react';
import { getTabletTransport, type LinkState } from '@/api/remote';
import { detectLanguage, setLanguage, t } from '@/i18n';
import { bootTablet } from './boot';
import './tablet.css';

export interface TabletAppViewProps {
  link: LinkState;
  pairError: string | null;
  onRetry: () => void;
}

/** Texto del estado cuando la conexión no está abierta. */
function closedText(link: Extract<LinkState, { kind: 'closed' }>): string {
  switch (link.reason) {
    case 'unauthorized':
      return t('tablet.app.unauthorized');
    case 'busy':
      return t('tablet.app.busy', { who: link.holder || '?' });
    case 'revoked':
      return t('tablet.app.revoked');
    default:
      return t('tablet.app.lost');
  }
}

/** Interfaz de la página de la tablet (sin lógica): recibe el estado por propiedades. */
export function TabletAppView({ link, pairError, onRetry }: TabletAppViewProps) {
  let body;
  if (pairError) {
    body = <p role="alert">{t('tablet.app.badCode', { error: pairError })}</p>;
  } else if (link.kind === 'open') {
    body = <p role="status">{t('tablet.app.open', { version: link.hello.app_version })}</p>;
  } else if (link.kind === 'closed') {
    body = <p role="alert">{closedText(link)}</p>;
  } else {
    body = <p role="status">{t('tablet.app.connecting')}</p>;
  }
  return (
    <main className="tablet-app">
      <h1>{t('tablet.app.title')}</h1>
      {body}
      {(pairError || link.kind === 'closed') && (
        <button type="button" className="btn" onClick={onRetry}>
          {t('tablet.app.retry')}
        </button>
      )}
    </main>
  );
}

/**
 * La interfaz cuando la página la abre una tablet (`getApiKind() === 'remote'`). En la fase T2a solo
 * empareja, abre el canal y dice cómo va; el editor táctil llega con la fase T2b.
 */
export function TabletApp() {
  const [link, setLink] = useState<LinkState>(() => getTabletTransport().state);
  const [pairError, setPairError] = useState<string | null>(null);

  useEffect(() => {
    // Sin preferencias de la app: el idioma es el del navegador de la tablet.
    setLanguage(detectLanguage());
    document.title = t('tablet.app.title');
    const off = getTabletTransport().onState(setLink);
    let alive = true;
    void bootTablet().then((r) => alive && setPairError(r.pairError));
    return () => {
      alive = false;
      off();
    };
  }, []);

  const retry = () => {
    setPairError(null);
    void bootTablet().then((r) => setPairError(r.pairError));
  };

  return <TabletAppView link={link} pairError={pairError} onRetry={retry} />;
}
