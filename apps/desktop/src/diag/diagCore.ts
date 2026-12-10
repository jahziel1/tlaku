/**
 * Lógica de la página de diagnóstico (`/diag.html`): qué ofrece el navegador, qué trae el último evento
 * del lápiz o del dedo y si el WebSocket seguro conecta. Todo puro o con el entorno inyectado, para
 * probarlo sin navegador. No manda nada a ningún sitio (salvo el intento de abrir `/design/ws` del
 * propio servidor, que es justo lo que se mide).
 */
import { text, type Lang } from './diagText';

/** Lo que se lee del navegador (en pruebas, un doble). */
export interface EnvSource {
  isSecureContext?: boolean;
  userAgent?: string;
  maxTouchPoints?: number;
  /** `'serviceWorker' in navigator` y su contenedor. */
  serviceWorker?: { getRegistrations?: () => Promise<readonly unknown[]> } | null;
  /** `'getCoalescedEvents' in PointerEvent.prototype`. */
  coalescedEvents: boolean;
  /** `'onpointerrawupdate' in elemento`. */
  rawUpdate: boolean;
  getUserMedia: boolean;
  wakeLock: boolean;
  fullscreenEnabled: boolean;
  protocol: string;
  host: string;
}

export type SwState = 'registered' | 'none' | 'unsupported';

export interface Env {
  secure: boolean;
  sw: SwState;
  coalescedEvents: boolean;
  rawUpdate: boolean;
  userAgent: string;
  touchPoints: number;
  camera: boolean;
  wakeLock: boolean;
  fullscreen: boolean;
  protocol: string;
  host: string;
}

/** El entorno real de la página. */
export function browserEnvSource(probe: Element): EnvSource {
  const nav = navigator as Navigator & { wakeLock?: unknown };
  return {
    isSecureContext: window.isSecureContext,
    userAgent: nav.userAgent,
    maxTouchPoints: nav.maxTouchPoints,
    serviceWorker: 'serviceWorker' in nav ? nav.serviceWorker : null,
    coalescedEvents: typeof PointerEvent !== 'undefined' && 'getCoalescedEvents' in PointerEvent.prototype,
    rawUpdate: 'onpointerrawupdate' in probe,
    getUserMedia: typeof nav.mediaDevices?.getUserMedia === 'function',
    wakeLock: nav.wakeLock !== undefined,
    fullscreenEnabled: document.fullscreenEnabled === true,
    protocol: location.protocol,
    host: location.host,
  };
}

/** Lee el entorno; el service worker se pregunta de forma asíncrona. */
export async function readEnv(src: EnvSource): Promise<Env> {
  let sw: SwState = 'unsupported';
  if (src.serviceWorker && typeof src.serviceWorker.getRegistrations === 'function') {
    try {
      sw = (await src.serviceWorker.getRegistrations()).length > 0 ? 'registered' : 'none';
    } catch {
      sw = 'none';
    }
  }
  return {
    secure: src.isSecureContext === true,
    sw,
    coalescedEvents: src.coalescedEvents,
    rawUpdate: src.rawUpdate,
    userAgent: src.userAgent ?? '',
    touchPoints: src.maxTouchPoints ?? 0,
    camera: src.getUserMedia,
    wakeLock: src.wakeLock,
    fullscreen: src.fullscreenEnabled,
    protocol: src.protocol,
    host: src.host,
  };
}

/** Lo que trae un evento de puntero (los campos que importan para un lápiz). */
export interface PointerLike {
  pointerType: string;
  pressure: number;
  tiltX?: number;
  tiltY?: number;
  altitudeAngle?: number;
  buttons: number;
  getCoalescedEvents?: () => unknown[];
}

export interface PointerSample {
  pointerType: string;
  pressure: number;
  tiltX: number | null;
  tiltY: number | null;
  /** En grados; `null` si el navegador no lo da. */
  altitudeDeg: number | null;
  buttons: number;
  hover: boolean;
  /** Muestras que el navegador fusionó en este evento; `null` si no hay `getCoalescedEvents`. */
  coalesced: number | null;
}

const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

/** Resume un evento de puntero. «Hover» = el lápiz o el ratón se mueve sin tocar ni apretar. */
export function sampleOf(e: PointerLike): PointerSample {
  const alt = num(e.altitudeAngle);
  let coalesced: number | null = null;
  if (typeof e.getCoalescedEvents === 'function') {
    try {
      coalesced = e.getCoalescedEvents().length;
    } catch {
      coalesced = null;
    }
  }
  return {
    pointerType: e.pointerType || '',
    pressure: num(e.pressure) ?? 0,
    tiltX: num(e.tiltX),
    tiltY: num(e.tiltY),
    altitudeDeg: alt === null ? null : (alt * 180) / Math.PI,
    buttons: e.buttons | 0,
    hover: e.buttons === 0 && e.pointerType !== 'touch',
    coalesced,
  };
}

/** Lo que va quedando del rayado: el último evento y las cuentas. */
export interface Tally {
  last: PointerSample | null;
  maxCoalesced: number;
  rawCount: number;
}

export const EMPTY_TALLY: Tally = { last: null, maxCoalesced: 0, rawCount: 0 };

export function tallyEvent(t: Tally, s: PointerSample): Tally {
  return { ...t, last: s, maxCoalesced: Math.max(t.maxCoalesced, s.coalesced ?? 0) };
}

export type WsResult = 'testing' | 'open' | 'fail' | 'na';

/** Lo que se usa de un WebSocket (en pruebas, un doble). */
export interface SocketLike {
  onopen: ((ev: Event) => unknown) | null;
  onclose: ((ev: CloseEvent) => unknown) | null;
  onerror: ((ev: Event) => unknown) | null;
  close(): void;
}

/** Códigos de cierre propios del protocolo del servidor: «sin sesión» y «ocupado»; el canal sí llegó a abrirse. */
const CLOSE_UNAUTHORIZED = 4401;
const CLOSE_BUSY = 4409;

/**
 * ¿Conecta el WebSocket de `/design/ws`? El servidor deja abrir el canal y avisa dentro de él que falta la
 * sesión (cierra con 4401), así que abrir, o cerrar con 4401 o 4409, cuenta como que conecta. Un error antes
 * de abrir (TLS no confiable, red) o pasar `timeoutMs` es que no conecta.
 */
export function probeWs(open: () => SocketLike, timeoutMs = 5000, timers: { set: typeof setTimeout; clear: typeof clearTimeout } = { set: setTimeout, clear: clearTimeout }): Promise<WsResult> {
  return new Promise((resolve) => {
    let socket: SocketLike;
    let done = false;
    const finish = (r: WsResult) => {
      if (done) return;
      done = true;
      timers.clear(timer);
      try {
        socket?.close();
      } catch {
        // ya estaba cerrado
      }
      resolve(r);
    };
    const timer = timers.set(() => finish('fail'), timeoutMs);
    try {
      socket = open();
    } catch {
      finish('fail');
      return;
    }
    socket.onopen = () => finish('open');
    socket.onclose = (ev: CloseEvent) => finish(ev.code === CLOSE_UNAUTHORIZED || ev.code === CLOSE_BUSY ? 'open' : 'fail');
    socket.onerror = () => finish('fail');
  });
}

/** Dirección del canal de edición del propio servidor, o `null` si la página no viene de un servidor. */
export function wsUrl(protocol: string, host: string): string | null {
  if (!host) return null;
  if (protocol === 'https:') return `wss://${host}/design/ws`;
  if (protocol === 'http:') return `ws://${host}/design/ws`;
  return null;
}

export interface Row {
  id: string;
  label: string;
  value: string;
}

export interface DiagState {
  env: Env | null;
  tally: Tally;
  ws: WsResult;
}

const yn = (lang: Lang, v: boolean) => text(lang, v ? 'yes' : 'no');

function buttonsText(lang: Lang, b: number): string {
  const names: string[] = [];
  if (b & 1) names.push(text(lang, 'btnContact'));
  if (b & 2) names.push(text(lang, 'btnBarrel'));
  if (b & 32) names.push(text(lang, 'btnEraser'));
  return names.length > 0 ? `${b} (${names.join(', ')})` : String(b);
}

function wsText(lang: Lang, env: Env, ws: WsResult): string {
  if (ws === 'testing') return text(lang, 'testing');
  if (ws === 'na') return text(lang, 'wsNotApplicable');
  const result = text(lang, ws === 'open' ? 'wsOk' : 'wsFail');
  return env.protocol === 'https:' ? result : text(lang, 'wsPlain', { result });
}

/** La tabla de resultados, en el idioma dado. Sin el entorno leído todavía, solo lo del rayado. */
export function buildRows(state: DiagState, lang: Lang): Row[] {
  const { env, tally, ws } = state;
  const l = tally.last;
  const wait = text(lang, 'waiting');
  const none = text(lang, 'none');
  const unknown = text(lang, 'unknown');
  const orUnknown = (v: number | null, fmt: (n: number) => string) => (l ? (v === null ? unknown : fmt(v)) : wait);
  const rows: Row[] = [];
  if (env) {
    rows.push(
      { id: 'secure', label: text(lang, 'rowSecure'), value: yn(lang, env.secure) },
      { id: 'sw', label: text(lang, 'rowSw'), value: text(lang, env.sw === 'registered' ? 'swRegistered' : env.sw === 'none' ? 'swNone' : 'swUnsupported') },
      { id: 'coalesced', label: text(lang, 'rowCoalesced'), value: yn(lang, env.coalescedEvents) },
      { id: 'raw', label: text(lang, 'rowRaw'), value: yn(lang, env.rawUpdate) },
    );
  }
  rows.push(
    { id: 'type', label: text(lang, 'rowType'), value: l ? l.pointerType || none : wait },
    { id: 'pressure', label: text(lang, 'rowPressure'), value: l ? l.pressure.toFixed(3) : wait },
    { id: 'tilt', label: text(lang, 'rowTilt'), value: l ? (l.tiltX === null || l.tiltY === null ? unknown : `${Math.round(l.tiltX)}° / ${Math.round(l.tiltY)}°`) : wait },
    { id: 'altitude', label: text(lang, 'rowAltitude'), value: orUnknown(l?.altitudeDeg ?? null, (n) => `${n.toFixed(1)}°`) },
    { id: 'buttons', label: text(lang, 'rowButtons'), value: l ? buttonsText(lang, l.buttons) : wait },
    { id: 'hover', label: text(lang, 'rowHover'), value: l ? yn(lang, l.hover) : wait },
    { id: 'coPerEvent', label: text(lang, 'rowCoPerEvent'), value: orUnknown(l?.coalesced ?? null, String) },
    { id: 'coMax', label: text(lang, 'rowCoMax'), value: l ? String(tally.maxCoalesced) : wait },
    { id: 'rawCount', label: text(lang, 'rowRawCount'), value: l ? String(tally.rawCount) : wait },
  );
  if (env) {
    rows.push(
      { id: 'ws', label: text(lang, 'rowWs'), value: wsText(lang, env, ws) },
      { id: 'camera', label: text(lang, 'rowCamera'), value: yn(lang, env.camera) },
      { id: 'wake', label: text(lang, 'rowWake'), value: yn(lang, env.wakeLock) },
      { id: 'fullscreen', label: text(lang, 'rowFullscreen'), value: yn(lang, env.fullscreen) },
      { id: 'touch', label: text(lang, 'rowTouch'), value: String(env.touchPoints) },
      { id: 'ua', label: text(lang, 'rowUa'), value: env.userAgent || unknown },
    );
  }
  return rows;
}

/** El texto que se copia: título, fecha y una línea por fila (para pegarlo en `docs/`). */
export function toClipboardText(rows: readonly Row[], lang: Lang, now: Date = new Date()): string {
  return [text(lang, 'title'), `${text(lang, 'date')}: ${now.toISOString()}`, '', ...rows.map((r) => `${r.label}: ${r.value}`)].join('\n');
}
