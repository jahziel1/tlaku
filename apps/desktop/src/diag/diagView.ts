/**
 * Interfaz de `/diag.html`: título, recuadro para rayar, tabla de resultados y «Copiar resultados».
 * El DOM se arma aquí (sin `innerHTML` y sin atributos `style`: la CSP del servidor solo admite el
 * código propio). Lo que se mide está en `diagCore.ts`.
 */
import {
  buildRows,
  EMPTY_TALLY,
  probeWs,
  readEnv,
  sampleOf,
  tallyEvent,
  toClipboardText,
  wsUrl,
  type DiagState,
  type EnvSource,
  type PointerLike,
  type SocketLike,
} from './diagCore';
import { text, type Lang } from './diagText';

export interface DiagDeps {
  lang: Lang;
  /** Lee el entorno del navegador una vez montado el recuadro (de ahí sale `pointerrawupdate`). */
  envSource: (probe: HTMLElement) => EnvSource;
  openSocket: (url: string) => SocketLike;
  now?: () => Date;
}

/** Copia con la API moderna (solo con HTTPS) y, si no hay, con `execCommand` sobre el área de texto. */
export async function copyText(value: string, area: HTMLTextAreaElement | null): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(value);
      return true;
    }
  } catch {
    // en HTTP o sin permiso: se prueba el respaldo
  }
  if (!area || typeof document.execCommand !== 'function') return false;
  try {
    area.focus();
    area.select();
    return document.execCommand('copy');
  } catch {
    return false;
  }
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, content?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (content !== undefined) node.textContent = content;
  return node;
}

/** Monta la página en `root`. Devuelve una función para desmontarla (las pruebas la usan). */
export function mountDiag(root: HTMLElement, deps: DiagDeps): () => void {
  const { lang } = deps;
  const now = deps.now ?? (() => new Date());
  const state: DiagState = { env: null, tally: EMPTY_TALLY, ws: 'testing' };

  const title = el('h1', 'diag__title', text(lang, 'title'));
  const intro = el('p', 'diag__intro', text(lang, 'intro'));
  const canvas = el('canvas', 'diag__canvas');
  canvas.setAttribute('role', 'img');
  canvas.setAttribute('aria-label', text(lang, 'canvasLabel'));
  const actions = el('div', 'diag__actions');
  const copyBtn = el('button', 'diag__btn diag__btn--accent', text(lang, 'copy'));
  copyBtn.type = 'button';
  const clearBtn = el('button', 'diag__btn', text(lang, 'clear'));
  clearBtn.type = 'button';
  const status = el('p', 'diag__status');
  status.setAttribute('role', 'status');
  actions.append(copyBtn, clearBtn);
  const table = el('table', 'diag__table');
  table.setAttribute('aria-label', text(lang, 'tableLabel'));
  const area = el('textarea', 'diag__text');
  area.readOnly = true;
  area.rows = 8;
  area.setAttribute('aria-label', text(lang, 'textLabel'));
  root.replaceChildren(title, intro, canvas, actions, status, table, area);

  const render = () => {
    const rows = buildRows(state, lang);
    const head = el('thead');
    const hr = el('tr');
    hr.append(el('th', undefined, text(lang, 'colItem')), el('th', undefined, text(lang, 'colValue')));
    head.append(hr);
    const body = el('tbody');
    for (const r of rows) {
      const tr = el('tr');
      tr.dataset.row = r.id;
      const th = el('th', undefined, r.label);
      th.scope = 'row';
      tr.append(th, el('td', 'num', r.value));
      body.append(tr);
    }
    table.replaceChildren(head, body);
    area.value = toClipboardText(rows, lang, now());
  };

  // --- Recuadro para rayar -------------------------------------------------------------------
  const ctx = canvas.getContext('2d');
  const fit = () => {
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
  };
  fit();
  const ink = getComputedStyle(root).getPropertyValue('--diag-ink').trim() || '#2b6cb0';
  let drawing = false;
  let from: [number, number] | null = null;
  const at = (e: PointerEvent): [number, number] => {
    const r = canvas.getBoundingClientRect();
    const k = r.width > 0 ? canvas.width / r.width : 1;
    return [(e.clientX - r.left) * k, (e.clientY - r.top) * k];
  };
  const segment = (a: [number, number], b: [number, number], pressure: number) => {
    if (!ctx) return;
    ctx.strokeStyle = ink;
    ctx.lineCap = 'round';
    ctx.lineWidth = (1 + 5 * (pressure > 0 ? pressure : 0.5)) * (window.devicePixelRatio || 1);
    ctx.beginPath();
    ctx.moveTo(a[0], a[1]);
    ctx.lineTo(b[0], b[1]);
    ctx.stroke();
  };
  const onDown = (e: PointerEvent) => {
    drawing = true;
    from = at(e);
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      // sin captura el trazo igual se ve
    }
    state.tally = tallyEvent(state.tally, sampleOf(e as PointerLike));
    render();
  };
  const onMove = (e: PointerEvent) => {
    state.tally = tallyEvent(state.tally, sampleOf(e as PointerLike));
    if (drawing && from) {
      const list = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : [];
      for (const s of list.length > 0 ? list : [e]) {
        const p = at(s);
        segment(from, p, s.pressure);
        from = p;
      }
    }
    render();
  };
  const onRaw = () => {
    state.tally = { ...state.tally, rawCount: state.tally.rawCount + 1 };
    render();
  };
  const onUp = () => {
    drawing = false;
    from = null;
  };
  canvas.addEventListener('pointerdown', onDown);
  canvas.addEventListener('pointermove', onMove);
  canvas.addEventListener('pointerrawupdate', onRaw);
  canvas.addEventListener('pointerup', onUp);
  canvas.addEventListener('pointercancel', onUp);
  const onResize = () => fit();
  window.addEventListener('resize', onResize);

  clearBtn.addEventListener('click', () => {
    ctx?.clearRect(0, 0, canvas.width, canvas.height);
    state.tally = EMPTY_TALLY;
    render();
  });
  copyBtn.addEventListener('click', () => {
    void copyText(area.value, area).then((ok) => {
      status.textContent = text(lang, ok ? 'copied' : 'copyFailed');
    });
  });

  // --- Lo que ofrece el navegador y el WebSocket ----------------------------------------------
  let alive = true;
  render();
  void readEnv(deps.envSource(canvas)).then((env) => {
    if (!alive) return;
    state.env = env;
    const url = wsUrl(env.protocol, env.host);
    if (url === null) state.ws = 'na';
    render();
    if (url !== null) {
      void probeWs(() => deps.openSocket(url)).then((r) => {
        if (!alive) return;
        state.ws = r;
        render();
      });
    }
  });

  return () => {
    alive = false;
    canvas.removeEventListener('pointerdown', onDown);
    canvas.removeEventListener('pointermove', onMove);
    canvas.removeEventListener('pointerrawupdate', onRaw);
    canvas.removeEventListener('pointerup', onUp);
    canvas.removeEventListener('pointercancel', onUp);
    window.removeEventListener('resize', onResize);
    root.replaceChildren();
  };
}
