import { useEffect, useMemo, useState } from 'react';
import { getApi, getApiKind } from '@/api';
import type { McpLaunchInfo } from '@/api/types';
import { t, type I18nKey } from '@/i18n';
import { CopyButton } from './CopyButton';
import { Frame } from './HelpFrame';
import { useHelpUi } from './helpStore';
import { buildSnippets } from './mcpConnect';

/** Carpeta que devuelve el selector en modo simulado. */
export const MOCK_MCP_FOLDER = '/mock/Tlaku';

/** Diálogo de carpetas del sistema; `null` si se cancela. */
export async function pickMcpFolder(): Promise<string | null> {
  if (getApiKind() !== 'tauri') return MOCK_MCP_FOLDER;
  const dialog = await import('@tauri-apps/plugin-dialog');
  const picked = await dialog.open({ directory: true, multiple: false, title: t('help.mcp.pickTitle') });
  return typeof picked === 'string' ? picked : null;
}

/**
 * Ayuda > «Conectar un agente de IA (MCP)…»: explica qué es, deja elegir la carpeta de trabajo y
 * muestra los bloques para copiar. No inicia nada ni toca la configuración del cliente de IA.
 */
export function McpDialog() {
  const close = useHelpUi((s) => s.close);
  const openManual = useHelpUi((s) => s.openManual);
  const [launch, setLaunch] = useState<McpLaunchInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [folder, setFolder] = useState('');

  useEffect(() => {
    let alive = true;
    getApi()
      .mcpLaunchInfo()
      .then((l) => alive && setLaunch(l))
      .catch((e: unknown) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, []);

  const placeholder = t('help.mcp.placeholder');
  const snippets = useMemo(() => (launch ? buildSnippets(launch, folder || placeholder) : []), [launch, folder, placeholder]);

  const pick = () => {
    void pickMcpFolder()
      .then((p) => p && setFolder(p))
      .catch((e: unknown) => setError(String(e)));
  };

  return (
    <Frame id="help-mcp-title" title={t('help.mcp.title')} wide onClose={close}>
      <div className="help__body mcp">
        <p>{t('help.mcp.intro')}</p>
        <p className="mcp__safety">{t('help.mcp.safety')}</p>

        <div className="mcp__folder">
          <span>{t('help.mcp.folder')}</span>
          <code className="md__url">{folder || t('help.mcp.noFolderShort')}</code>
          <button type="button" className="btn" data-autofocus onClick={pick}>
            {t('help.mcp.pick')}
          </button>
        </div>
        {!folder && <p className="hint">{t('help.mcp.noFolder')}</p>}

        {error && <p className="help__warnnote" role="alert">{t('help.mcp.loadError', { error })}</p>}
        {launch?.note && <p className="help__warnnote">{t(`help.mcp.note.${launch.note}` as I18nKey)}</p>}

        {snippets.map((s) => (
          <section key={s.client} className="mcp__client" aria-labelledby={`mcp-client-${s.client}`}>
            <div className="mcp__clienthead">
              <h3 id={`mcp-client-${s.client}`}>{t(`help.mcp.client.${s.client}` as I18nKey)}</h3>
              <CopyButton text={s.text} label={t('help.mcp.copyFor', { client: t(`help.mcp.client.${s.client}` as I18nKey) })} />
            </div>
            <p className="hint">{t(`help.mcp.where.${s.client}` as I18nKey)}</p>
            {/* Enfocable con el teclado: el bloque puede desbordar y hay que poder desplazarlo. */}
            {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex */}
            <pre className="mcp__code" tabIndex={0}>
              <code>{s.text}</code>
            </pre>
          </section>
        ))}

        <p>
          <button type="button" className="btn" onClick={() => openManual('06b-servidor-mcp.md')}>
            {t('help.mcp.manual')}
          </button>
        </p>
      </div>
    </Frame>
  );
}
