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
  /** Segundos que le quedan al puerto de instalación; `null` = cerrado. */
  setupSeconds: number | null;
  /** Una tablet ya abrió una sesión HTTPS con éxito. */
  trustedOnce: boolean;
  /** Rechazos TLS simulados y la IP del último (las pruebas los fijan a mano). */
  tlsRejects: number;
  tlsLastRejectIp: string | null;
  /** Fin de validez de la raíz (ms desde 1970); `null` = dentro de cinco años. */
  rootNotAfter: number | null;
  /** Rutas donde se «guardó» el certificado (`designRemoteSaveRoot`). */
  savedRoots: string[];
}

function randomFingerprint(): string {
  return Array.from({ length: 32 }, () => Math.floor(Math.random() * 256).toString(16).padStart(2, '0').toUpperCase()).join(':');
}

const ROOT_YEARS_MS = 5 * 365 * 24 * 3600 * 1000;

function randomCode(): string {
  return Array.from({ length: 32 }, () => Math.floor(Math.random() * 16).toString(16)).join('');
}

/** Servidor de diseño para tablets simulado: no abre ningún socket; guarda la configuración y el código. */
export function mockDesignRemote(lag: Lag): Pick<LaserApi, 'designRemoteConfigure' | 'designRemoteStatus' | 'designRemoteNewCode' | 'designRemoteKick' | 'designRemoteTlsRegenerate' | 'designRemoteSetupOpen' | 'designRemoteSetupClose' | 'designRemoteSaveRoot' | 'designRemoteReply' | 'designRemoteDocumentChanged'> & { designRemote: MockDesignRemote } {
  const designRemote: MockDesignRemote = { config: null, sessions: [], codeSeconds: null, code: randomCode(), replies: [], changes: [], listening: true, rootFingerprint: randomFingerprint(), rootRegenerated: false, setupSeconds: null, trustedOnce: false, tlsRejects: 0, tlsLastRejectIp: null, rootNotAfter: null, savedRoots: [] };
  const status = (): DesignRemoteStatus => {
    const c = designRemote.config;
    const running = !!c && c.enabled;
    const ip = c?.ip && ADDRS.some((a) => a.ip === c.ip) ? c.ip : ADDRS[0]!.ip;
    const tls = c?.tls ?? true;
    const url = running ? `${tls ? 'https' : 'http'}://${ip}:47803/` : null;
    const setupOpen = running && tls && designRemote.setupSeconds !== null;
    const setupUrl = setupOpen ? `http://${ip}:47804/setup` : null;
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
      root_not_after: running && tls ? (designRemote.rootNotAfter ?? Date.now() + ROOT_YEARS_MS) : null,
      root_regenerated: running && tls && designRemote.rootRegenerated,
      setup_url: setupUrl,
      setup_qr_svg: setupUrl ? QR : null,
      setup_expires_in_s: setupOpen ? designRemote.setupSeconds : null,
      tls_rejects: running && tls ? designRemote.tlsRejects : 0,
      tls_last_reject_ip: running && tls ? designRemote.tlsLastRejectIp : null,
      tls_trusted_once: running && tls && designRemote.trustedOnce,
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
          designRemote.tlsRejects = 0;
          designRemote.tlsLastRejectIp = null;
        }
        if (!config.enabled || config.tls === false) designRemote.setupSeconds = null;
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
        designRemote.trustedOnce = false;
        designRemote.tlsRejects = 0;
        designRemote.tlsLastRejectIp = null;
        designRemote.setupSeconds = null;
        return status();
      }),
    designRemoteSetupOpen: () =>
      lag(() => {
        const c = designRemote.config;
        if (!c?.enabled) throw new Error('El servidor de la tablet está apagado.');
        if (c.tls === false) throw new Error('La instalación del certificado solo existe en modo HTTPS.');
        designRemote.setupSeconds = 600;
        return status();
      }),
    designRemoteSetupClose: () =>
      lag(() => {
        designRemote.setupSeconds = null;
        return status();
      }),
    designRemoteSaveRoot: ({ path }) =>
      lag(() => {
        designRemote.savedRoots.push(path);
      }),
    designRemoteKick: ({ id }) =>
      lag(() => {
        designRemote.sessions = designRemote.sessions.filter((s) => s.id !== id);
        return status();
      }),
  };
}
