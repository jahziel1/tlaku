import { useEffect, useState } from 'react';
import { getTabletTransport, readPairCode, type LinkState } from '@/api/remote';
import { detectLanguage, setLanguage, t } from '@/i18n';
import { bootTablet } from './boot';
import { TabletEditor } from './TabletEditor';
import { useTabletSync } from './sync';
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
 * ¿Se ve el editor? Con el canal abierto, sí. Si se cae la red (`lost`) y ya había un documento cargado
 * también: el editor sigue a la vista mientras reconecta y no se pierde lo que se estaba dibujando.
 * Cualquier otro cierre (no emparejada, otra tablet edita, expulsada) vuelve a la página de estado.
 */
export function showsEditor(link: LinkState, loaded: boolean): boolean {
  return link.kind === 'open' || (loaded && (link.kind === 'connecting' || (link.kind === 'closed' && link.reason === 'lost')));
}

/**
 * La interfaz cuando la página la abre una tablet (`getApiKind() === 'remote'`): empareja, abre el canal
 * y, con el canal abierto, muestra el editor táctil con el documento de la computadora (`TabletEditor`).
 */
export function TabletApp() {
  const [link, setLink] = useState<LinkState>(() => getTabletTransport().state);
  const loaded = useTabletSync((s) => s.tabId !== null);
  const [pairError, setPairError] = useState<string | null>(null);

  useEffect(() => {
    // Sin preferencias de la app: el idioma es el del navegador de la tablet.
    setLanguage(detectLanguage());
    document.title = t('tablet.app.title');
    const off = getTabletTransport().onState(setLink);
    let alive = true;
    void bootTablet().then((r) => alive && setPairError(r.pairError));
    // Un enlace del QR nuevo sobre la misma pestaña (`https://<ip>:<puerto>/#pair=...`) solo cambia el
    // fragmento y no recarga: se vuelve a arrancar para canjear el código.
    const onHash = () => {
      if (!readPairCode(window.location.hash)) return;
      setPairError(null);
      void bootTablet().then((r) => alive && setPairError(r.pairError));
    };
    window.addEventListener('hashchange', onHash);
    return () => {
      alive = false;
      off();
      window.removeEventListener('hashchange', onHash);
    };
  }, []);

  const retry = () => {
    setPairError(null);
    void bootTablet().then((r) => setPairError(r.pairError));
  };

  if (!pairError && showsEditor(link, loaded)) return <TabletEditor />;
  return <TabletAppView link={link} pairError={pairError} onRetry={retry} />;
}
