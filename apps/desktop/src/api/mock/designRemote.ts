import type { McpBridgeReply } from '../types';
import type { DesignRemoteConfig, DesignRemoteSession, DesignRemoteStatus, LaserApi, RemoteAddr } from '../api';

type Lag = <T>(value: () => T) => Promise<T>;

const ADDRS: RemoteAddr[] = [
  { ip: '192.168.1.20', name: 'en0', recommended: true },
  { ip: '10.0.0.7', name: 'en1', recommended: false },
];

const QR = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#fff"/><rect x="1" y="1" width="3" height="3"/></svg>';

/** Lo que el servidor de diseño simulado guarda (para las pruebas: `sessions` se llena a mano). */
export interface MockDesignRemote {
  config: DesignRemoteConfig | null;
  sessions: DesignRemoteSession[];
  /** Segundos que le quedan al código; `null` = ya se usó o caducó. */
  codeSeconds: number | null;
  code: string;
  /** Lo que la ventana contestó a la tablet (`designRemoteReply`) y los avisos de documento que mandó. */
  replies: { req: number; reply: McpBridgeReply }[];
  changes: { tab_id: string; revision: number }[];
  /** ¿Hay una tablet escuchando? Es lo que devuelve `designRemoteDocumentChanged`. */
  listening: boolean;
  /** Huella de la raíz simulada; `designRemoteTlsRegenerate` la cambia. */
  rootFingerprint: string;
  /** ¿La raíz es nueva desde que se encendió? */
  rootRegenerated: boolean;
}

function randomFingerprint(): string {
  return Array.from({ length: 32 }, () => Math.floor(Math.random() * 256).toString(16).padStart(2, '0').toUpperCase()).join(':');
}

const ROOT_YEARS_MS = 5 * 365 * 24 * 3600 * 1000;

function randomCode(): string {
  return Array.from({ length: 32 }, () => Math.floor(Math.random() * 16).toString(16)).join('');
}

/** Servidor de diseño para tablets simulado: no abre ningún socket; guarda la configuración y el código. */
export function mockDesignRemote(lag: Lag): Pick<LaserApi, 'designRemoteConfigure' | 'designRemoteStatus' | 'designRemoteNewCode' | 'designRemoteKick' | 'designRemoteTlsRegenerate' | 'designRemoteReply' | 'designRemoteDocumentChanged'> & { designRemote: MockDesignRemote } {
  const designRemote: MockDesignRemote = { config: null, sessions: [], codeSeconds: null, code: randomCode(), replies: [], changes: [], listening: true, rootFingerprint: randomFingerprint(), rootRegenerated: false };
  const status = (): DesignRemoteStatus => {
    const c = designRemote.config;
    const running = !!c && c.enabled;
    const ip = c?.ip && ADDRS.some((a) => a.ip === c.ip) ? c.ip : ADDRS[0]!.ip;
    const tls = c?.tls ?? true;
    const url = running ? `${tls ? 'https' : 'http'}://${ip}:47803/` : null;
    const pairUrl = url && designRemote.codeSeconds !== null ? `${url}#pair=${designRemote.code}` : null;
    return {
      running,
      port: 47803,
      ip: running ? ip : null,
      url,
      pair_url: pairUrl,
      qr_svg: pairUrl ? QR : null,
      code_expires_in_s: running ? designRemote.codeSeconds : null,
      editor: running ? (designRemote.sessions.find((s) => s.editor && s.connected) ?? null) : null,
      sessions: running ? designRemote.sessions : [],
      error: null,
      addrs: ADDRS,
      tls,
      root_fingerprint: running && tls ? designRemote.rootFingerprint : null,
      root_not_after: running && tls ? Date.now() + ROOT_YEARS_MS : null,
      root_regenerated: running && tls && designRemote.rootRegenerated,
    };
  };
  return {
    designRemote,
    designRemoteConfigure: ({ config }) =>
      lag(() => {
        designRemote.config = config;
        if (config.enabled) {
          designRemote.code = randomCode();
          designRemote.codeSeconds = 120;
        } else {
          designRemote.sessions = [];
          designRemote.codeSeconds = null;
          designRemote.rootRegenerated = false;
        }
        return status();
      }),
    designRemoteStatus: () => lag(status),
    designRemoteNewCode: () =>
      lag(() => {
        if (designRemote.config?.enabled) {
          designRemote.code = randomCode();
          designRemote.codeSeconds = 120;
        }
        return status();
      }),
    designRemoteReply: ({ req, reply }) =>
      lag(() => {
        designRemote.replies.push({ req, reply });
        return true;
      }),
    designRemoteDocumentChanged: (change) =>
      lag(() => {
        designRemote.changes.push(change);
        return designRemote.listening;
      }),
    designRemoteTlsRegenerate: () =>
      lag(() => {
        designRemote.rootFingerprint = randomFingerprint();
        designRemote.sessions = [];
        if (designRemote.config?.enabled) {
          designRemote.code = randomCode();
          designRemote.codeSeconds = 120;
        }
        designRemote.rootRegenerated = true;
        return status();
      }),
    designRemoteKick: ({ id }) =>
      lag(() => {
        designRemote.sessions = designRemote.sessions.filter((s) => s.id !== id);
        return status();
      }),
  };
}
