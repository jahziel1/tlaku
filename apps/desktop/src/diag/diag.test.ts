// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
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
import { pickLang, text } from './diagText';
import { copyText, mountDiag } from './diagView';

const src = (over: Partial<EnvSource> = {}): EnvSource => ({
  isSecureContext: true,
  userAgent: 'UA-de-prueba',
  maxTouchPoints: 5,
  serviceWorker: { getRegistrations: async () => [{}] },
  coalescedEvents: true,
  rawUpdate: false,
  getUserMedia: true,
  wakeLock: true,
  fullscreenEnabled: false,
  protocol: 'https:',
  host: '192.168.1.20:47803',
  ...over,
});

const pen = (over: Partial<PointerLike> = {}): PointerLike => ({
  pointerType: 'pen',
  pressure: 0.62,
  tiltX: 20,
  tiltY: -35,
  altitudeAngle: Math.PI / 4,
  buttons: 1,
  getCoalescedEvents: () => [{}, {}, {}],
  ...over,
});

const value = (rows: { id: string; value: string }[], id: string) => rows.find((r) => r.id === id)?.value;

describe('diag: eventos de puntero', () => {
  it('resume un evento de lápiz con inclinación, presión y puntos coalescidos', () => {
    const s = sampleOf(pen());
    expect(s).toMatchObject({ pointerType: 'pen', pressure: 0.62, tiltX: 20, tiltY: -35, buttons: 1, hover: false, coalesced: 3 });
    expect(s.altitudeDeg).toBeCloseTo(45, 5);
  });

  it('sin getCoalescedEvents ni altitudeAngle lo dice en vez de inventar', () => {
    const s = sampleOf(pen({ getCoalescedEvents: undefined, altitudeAngle: undefined, tiltX: undefined }));
    expect(s.coalesced).toBeNull();
    expect(s.altitudeDeg).toBeNull();
    expect(s.tiltX).toBeNull();
  });

  it('el lápiz en el aire (sin botones) es hover; el dedo nunca', () => {
    expect(sampleOf(pen({ buttons: 0, pressure: 0 })).hover).toBe(true);
    expect(sampleOf(pen({ pointerType: 'touch', buttons: 0 })).hover).toBe(false);
  });

  it('la cuenta guarda el máximo de coalescidos', () => {
    let t = tallyEvent(EMPTY_TALLY, sampleOf(pen()));
    t = tallyEvent(t, sampleOf(pen({ getCoalescedEvents: () => [{}] })));
    t = tallyEvent(t, sampleOf(pen({ getCoalescedEvents: undefined })));
    expect(t.maxCoalesced).toBe(3);
    expect(t.last?.coalesced).toBeNull();
  });
});

describe('diag: entorno', () => {
  it('lee el contexto seguro, el service worker y lo que ofrece el navegador', async () => {
    const env = await readEnv(src());
    expect(env).toMatchObject({ secure: true, sw: 'registered', coalescedEvents: true, rawUpdate: false, camera: true, wakeLock: true, touchPoints: 5, userAgent: 'UA-de-prueba' });
    expect((await readEnv(src({ serviceWorker: { getRegistrations: async () => [] } }))).sw).toBe('none');
    expect((await readEnv(src({ serviceWorker: null, isSecureContext: false }))).sw).toBe('unsupported');
    expect((await readEnv(src({ isSecureContext: undefined }))).secure).toBe(false);
    expect((await readEnv(src({ serviceWorker: { getRegistrations: async () => Promise.reject(new Error('x')) } }))).sw).toBe('none');
  });

  it('el idioma es el del navegador: es o en', () => {
    expect(pickLang('es-MX')).toBe('es');
    expect(pickLang('en-US')).toBe('en');
    expect(pickLang('fr')).toBe('en');
    expect(pickLang(undefined)).toBe('en');
  });
});

describe('diag: WebSocket', () => {
  const fakeSocket = () => {
    const sock = { onopen: null, onclose: null, onerror: null, close: vi.fn() } as unknown as SocketLike & { close: ReturnType<typeof vi.fn> };
    return sock;
  };

  it('abrir cuenta como que conecta', async () => {
    const sock = fakeSocket();
    const p = probeWs(() => sock);
    sock.onopen?.(new Event('open'));
    await expect(p).resolves.toBe('open');
    expect(sock.close).toHaveBeenCalled();
  });

  it('un cierre por falta de sesión (4401) o por ocupado (4409) también cuenta', async () => {
    for (const code of [4401, 4409]) {
      const sock = fakeSocket();
      const p = probeWs(() => sock);
      sock.onclose?.({ code } as CloseEvent);
      await expect(p).resolves.toBe('open');
    }
  });

  it('un error antes de abrir (TLS no confiable), otro cierre o pasar el tiempo es que no conecta', async () => {
    const a = fakeSocket();
    const pa = probeWs(() => a);
    a.onerror?.(new Event('error'));
    await expect(pa).resolves.toBe('fail');
    const b = fakeSocket();
    const pb = probeWs(() => b);
    b.onclose?.({ code: 1006 } as CloseEvent);
    await expect(pb).resolves.toBe('fail');
    await expect(probeWs(() => fakeSocket(), 5)).resolves.toBe('fail');
    await expect(probeWs(() => { throw new Error('SecurityError'); })).resolves.toBe('fail');
  });

  it('la dirección sale del esquema de la página', () => {
    expect(wsUrl('https:', 'h:1')).toBe('wss://h:1/design/ws');
    expect(wsUrl('http:', 'h:1')).toBe('ws://h:1/design/ws');
    expect(wsUrl('file:', '')).toBeNull();
  });
});

describe('diag: tabla y texto para copiar', () => {
  const state = async (tally = EMPTY_TALLY, ws: DiagState['ws'] = 'open'): Promise<DiagState> => ({ env: await readEnv(src()), tally, ws });

  it('sin eventos todavía pide rayar; con un evento llena los datos del lápiz', async () => {
    const empty = buildRows(await state(), 'es');
    expect(value(empty, 'pressure')).toBe('raya en el recuadro');
    expect(value(empty, 'secure')).toBe('sí');
    expect(value(empty, 'sw')).toBe('registrado');
    expect(value(empty, 'ws')).toBe('sí, conecta');
    const t = tallyEvent({ ...EMPTY_TALLY, rawCount: 7 }, sampleOf(pen({ buttons: 3 })));
    const rows = buildRows(await state(t), 'es');
    expect(value(rows, 'type')).toBe('pen');
    expect(value(rows, 'pressure')).toBe('0.620');
    expect(value(rows, 'tilt')).toBe('20° / -35°');
    expect(value(rows, 'altitude')).toBe('45.0°');
    expect(value(rows, 'buttons')).toBe('3 (contacto, botón del lápiz)');
    expect(value(rows, 'hover')).toBe('no');
    expect(value(rows, 'coPerEvent')).toBe('3');
    expect(value(rows, 'coMax')).toBe('3');
    expect(value(rows, 'rawCount')).toBe('7');
    expect(value(rows, 'ua')).toBe('UA-de-prueba');
  });

  it('en una página HTTP el wss se anota como «no hay wss»', async () => {
    const env = await readEnv(src({ protocol: 'http:', isSecureContext: false }));
    const rows = buildRows({ env, tally: EMPTY_TALLY, ws: 'open' }, 'en');
    expect(value(rows, 'ws')).toContain('the page is HTTP');
    expect(value(rows, 'secure')).toBe('no');
  });

  it('el texto copiado lleva título, fecha y una línea por fila, en el idioma pedido', async () => {
    const rows = buildRows(await state(), 'en');
    const out = toClipboardText(rows, 'en', new Date('2026-12-01T10:00:00Z'));
    const lines = out.split('\n');
    expect(lines[0]).toBe('Tablet diagnostics');
    expect(lines[1]).toBe('Date: 2026-12-01T10:00:00.000Z');
    expect(out).toContain('Secure context (isSecureContext): yes');
    expect(out).toContain('User-Agent: UA-de-prueba');
    expect(lines.length).toBe(3 + rows.length);
    expect(toClipboardText(buildRows(await state(), 'es'), 'es')).toContain('Contexto seguro');
  });

  it('los dos idiomas tienen los mismos textos y no son idénticos', () => {
    const keys = ['title', 'copy', 'rowSecure', 'rowWs', 'wsFail', 'waiting'] as const;
    for (const k of keys) expect(text('es', k)).not.toBe(text('en', k));
  });
});

describe('diag: página montada', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    Reflect.deleteProperty(navigator, 'clipboard');
  });
  const tick = () => new Promise((r) => setTimeout(r, 0));

  async function page() {
    const root = document.createElement('div');
    document.body.append(root);
    const sock = { onopen: null, onclose: null, onerror: null, close: vi.fn() } as unknown as SocketLike;
    const stop = mountDiag(root, { lang: 'es', envSource: () => src(), openSocket: () => sock, now: () => new Date('2026-12-01T10:00:00Z') });
    await tick();
    return { root, sock, stop };
  }

  it('arma la tabla con el entorno y, al rayar con eventos sintéticos, con el último evento', async () => {
    const { root, sock } = await page();
    sock.onopen?.(new Event('open'));
    await tick();
    const cell = (id: string) => root.querySelector(`tr[data-row="${id}"] td`)?.textContent;
    expect(cell('secure')).toBe('sí');
    expect(cell('ws')).toBe('sí, conecta');
    expect(cell('pressure')).toBe('raya en el recuadro');
    const canvas = root.querySelector('canvas')!;
    const ev = new Event('pointermove', { bubbles: true }) as Event & Record<string, unknown>;
    Object.assign(ev, pen({ buttons: 0, pressure: 0 }), { clientX: 10, clientY: 10, pointerId: 1 });
    canvas.dispatchEvent(ev);
    canvas.dispatchEvent(new Event('pointerrawupdate'));
    canvas.dispatchEvent(new Event('pointerrawupdate'));
    expect(cell('type')).toBe('pen');
    expect(cell('hover')).toBe('sí');
    expect(cell('coPerEvent')).toBe('3');
    expect(cell('rawCount')).toBe('2');
    const area = root.querySelector('textarea')!;
    expect(area.value).toContain('Último evento: pointerType: pen');
    expect(area.value.split('\n')[1]).toBe('Fecha: 2026-12-01T10:00:00.000Z');
  });

  it('«Copiar resultados» copia el texto de la tabla', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    const { root } = await page();
    const btn = [...root.querySelectorAll('button')].find((b) => b.textContent === 'Copiar resultados')!;
    btn.click();
    await tick();
    expect(writeText).toHaveBeenCalledOnce();
    expect(writeText.mock.calls[0]![0]).toContain('Contexto seguro (isSecureContext): sí');
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Resultados copiados.');
  });

  it('en HTTP no hay portapapeles: usa el respaldo y, si tampoco, avisa', async () => {
    const area = document.createElement('textarea');
    document.body.append(area);
    document.execCommand = vi.fn(() => true);
    await expect(copyText('hola', area)).resolves.toBe(true);
    document.execCommand = vi.fn(() => false);
    await expect(copyText('hola', area)).resolves.toBe(false);
    await expect(copyText('hola', null)).resolves.toBe(false);
  });

  it('el HTML de la página no lleva scripts en línea y es una página aparte de la app', () => {
    const html = readFileSync(resolve(process.cwd(), 'diag.html'), 'utf8');
    const scripts = [...html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/g)];
    expect(scripts.length).toBeGreaterThan(0);
    for (const [, attrs, body] of scripts) {
      expect(attrs).toMatch(/\bsrc="/);
      expect(body!.trim()).toBe('');
    }
    expect(html).not.toMatch(/\son[a-z]+=/i);
    expect(html).not.toMatch(/style=/);
  });
});
