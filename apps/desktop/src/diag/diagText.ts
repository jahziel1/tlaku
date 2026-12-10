/**
 * Textos de la página de diagnóstico (`/diag.html`). Es una página aparte de la app: no carga la
 * interfaz ni `src/i18n`, así que lleva su propio diccionario pequeño. El idioma es el del navegador.
 */

export type Lang = 'es' | 'en';

const es = {
  title: 'Diagnóstico de la tablet',
  intro: 'Raya en el recuadro con el dedo o el lápiz y copia los resultados. Esta página no envía nada a ningún sitio.',
  canvasLabel: 'Recuadro para rayar',
  copy: 'Copiar resultados',
  copied: 'Resultados copiados.',
  copyFailed: 'No se pudo copiar solo: selecciona el texto de abajo y cópialo a mano.',
  clear: 'Borrar el recuadro',
  tableLabel: 'Resultados del diagnóstico',
  colItem: 'Prueba',
  colValue: 'Resultado',
  textLabel: 'Resultados en texto',
  yes: 'sí',
  no: 'no',
  none: '—',
  unknown: 'no disponible',
  waiting: 'raya en el recuadro',
  testing: 'probando…',
  rowSecure: 'Contexto seguro (isSecureContext)',
  rowSw: 'Service worker',
  rowCoalesced: 'getCoalescedEvents disponible',
  rowRaw: 'pointerrawupdate disponible',
  rowType: 'Último evento: pointerType',
  rowPressure: 'Último evento: presión',
  rowTilt: 'Último evento: inclinación (tiltX / tiltY)',
  rowAltitude: 'Último evento: altitudeAngle',
  rowButtons: 'Último evento: botones',
  rowHover: 'Último evento: hover (sin tocar)',
  rowCoPerEvent: 'Puntos coalescidos del último evento',
  rowCoMax: 'Máximo de puntos coalescidos en un evento',
  rowRawCount: 'Eventos pointerrawupdate recibidos',
  rowWs: 'WebSocket seguro (wss) hacia /design/ws',
  rowCamera: 'Cámara en vivo (getUserMedia)',
  rowWake: 'Wake Lock',
  rowFullscreen: 'Pantalla completa',
  rowTouch: 'Puntos táctiles (maxTouchPoints)',
  rowUa: 'User-Agent',
  swRegistered: 'registrado',
  swNone: 'ninguno registrado',
  swUnsupported: 'no disponible en este contexto',
  wsOk: 'sí, conecta',
  wsFail: 'no conecta',
  wsPlain: 'la página es HTTP: no hay wss; ws {result}',
  wsNotApplicable: 'no aplica (la página no viene de un servidor)',
  btnContact: 'contacto',
  btnBarrel: 'botón del lápiz',
  btnEraser: 'borrador',
  date: 'Fecha',
} as const;

export type TextKey = keyof typeof es;

const en: Record<TextKey, string> = {
  title: 'Tablet diagnostics',
  intro: 'Scribble in the box with a finger or a pen and copy the results. This page sends nothing anywhere.',
  canvasLabel: 'Scribble box',
  copy: 'Copy results',
  copied: 'Results copied.',
  copyFailed: 'Could not copy automatically: select the text below and copy it by hand.',
  clear: 'Clear the box',
  tableLabel: 'Diagnostic results',
  colItem: 'Check',
  colValue: 'Result',
  textLabel: 'Results as text',
  yes: 'yes',
  no: 'no',
  none: '—',
  unknown: 'not available',
  waiting: 'scribble in the box',
  testing: 'testing…',
  rowSecure: 'Secure context (isSecureContext)',
  rowSw: 'Service worker',
  rowCoalesced: 'getCoalescedEvents available',
  rowRaw: 'pointerrawupdate available',
  rowType: 'Last event: pointerType',
  rowPressure: 'Last event: pressure',
  rowTilt: 'Last event: tilt (tiltX / tiltY)',
  rowAltitude: 'Last event: altitudeAngle',
  rowButtons: 'Last event: buttons',
  rowHover: 'Last event: hover (not touching)',
  rowCoPerEvent: 'Coalesced points in the last event',
  rowCoMax: 'Most coalesced points in one event',
  rowRawCount: 'pointerrawupdate events received',
  rowWs: 'Secure WebSocket (wss) to /design/ws',
  rowCamera: 'Live camera (getUserMedia)',
  rowWake: 'Wake Lock',
  rowFullscreen: 'Full screen',
  rowTouch: 'Touch points (maxTouchPoints)',
  rowUa: 'User-Agent',
  swRegistered: 'registered',
  swNone: 'none registered',
  swUnsupported: 'not available in this context',
  wsOk: 'yes, it connects',
  wsFail: 'does not connect',
  wsPlain: 'the page is HTTP: there is no wss; ws {result}',
  wsNotApplicable: 'not applicable (the page does not come from a server)',
  btnContact: 'contact',
  btnBarrel: 'pen button',
  btnEraser: 'eraser',
  date: 'Date',
};

const DICT: Record<Lang, Record<TextKey, string>> = { es, en };

/** Idioma de la página según el del navegador: español si empieza por `es`, inglés en los demás casos. */
export function pickLang(language: string | undefined | null): Lang {
  return (language ?? '').toLowerCase().startsWith('es') ? 'es' : 'en';
}

export function text(lang: Lang, key: TextKey, vars?: Record<string, string | number>): string {
  const raw = DICT[lang][key];
  return vars ? raw.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m)) : raw;
}
