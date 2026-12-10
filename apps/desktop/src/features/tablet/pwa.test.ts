import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it, vi } from 'vitest';
import { buildMismatch, registerPwa, requestUpdateIfStale, shouldRegister, type PwaEnv } from './pwa';
import { runBoot } from './boot';

const here = (rel: string) => fileURLToPath(new URL(rel, import.meta.url));

function env(over: Partial<PwaEnv> = {}) {
  const update = vi.fn(async () => undefined);
  const register = vi.fn(async () => ({ update }) as unknown as ServiceWorkerRegistration);
  const getRegistration = vi.fn(async () => ({ update }) as unknown as ServiceWorkerRegistration);
  const e: PwaEnv = { protocol: 'https:', tablet: true, serviceWorker: { register, getRegistration }, ...over };
  return { e, register, getRegistration, update };
}

describe('registro del service worker', () => {
  it('se registra con https y en modo tablet, en la raíz', async () => {
    const { e, register } = env();
    expect(shouldRegister(e)).toBe(true);
    expect(await registerPwa(e)).not.toBeNull();
    expect(register).toHaveBeenCalledWith('/sw.js', { scope: '/', updateViaCache: 'none' });
  });

  it('no se registra con http:', async () => {
    const { e, register } = env({ protocol: 'http:' });
    expect(shouldRegister(e)).toBe(false);
    expect(await registerPwa(e)).toBeNull();
    expect(register).not.toHaveBeenCalled();
  });

  it('no se registra fuera del modo tablet (escritorio, Tauri, simulado)', async () => {
    const { e, register } = env({ tablet: false });
    expect(await registerPwa(e)).toBeNull();
    expect(register).not.toHaveBeenCalled();
  });

  it('no se registra si el navegador no tiene service workers', async () => {
    expect(await registerPwa(env({ serviceWorker: undefined }).e)).toBeNull();
  });

  it('un registro fallido no rompe nada', async () => {
    const { e, register } = env();
    register.mockRejectedValueOnce(new Error('SecurityError'));
    expect(await registerPwa(e)).toBeNull();
  });
});

describe('aviso de versión', () => {
  it('compara la compilación del servidor con la de la página', () => {
    expect(buildMismatch('0.1.5-ffff', '0.1.4-aaaa')).toBe(true);
    expect(buildMismatch('0.1.4-aaaa', '0.1.4-aaaa')).toBe(false);
    expect(buildMismatch(undefined, '0.1.4-aaaa')).toBe(false);
    expect(buildMismatch('', '0.1.4-aaaa')).toBe(false);
  });

  it('pide registration.update() solo si no coincide', async () => {
    const a = env();
    expect(await requestUpdateIfStale('0.1.5-ffff', a.e, '0.1.4-aaaa')).toBe(true);
    expect(a.update).toHaveBeenCalledTimes(1);
    const b = env();
    expect(await requestUpdateIfStale('0.1.4-aaaa', b.e, '0.1.4-aaaa')).toBe(false);
    expect(b.update).not.toHaveBeenCalled();
  });

  it('no pide nada con http: ni fuera del modo tablet, ni sin registro', async () => {
    const http = env({ protocol: 'http:' });
    expect(await requestUpdateIfStale('x', http.e, 'y')).toBe(false);
    const desk = env({ tablet: false });
    expect(await requestUpdateIfStale('x', desk.e, 'y')).toBe(false);
    const none = env();
    none.getRegistration.mockResolvedValueOnce(undefined as never);
    expect(await requestUpdateIfStale('x', none.e, 'y')).toBe(false);
  });
});

describe('arranque de la tablet', () => {
  const deps = () => ({
    transport: { connect: vi.fn(async () => undefined) } as never,
    pair: vi.fn(async () => undefined),
    location: { hash: '', pathname: '/', search: '' },
    forget: vi.fn(),
  });

  it('registra el service worker al arrancar y no espera su resultado', async () => {
    const registerPwa = vi.fn(() => new Promise<void>(() => undefined)); // nunca termina
    await runBoot({ ...deps(), registerPwa });
    expect(registerPwa).toHaveBeenCalledTimes(1);
  });

  it('un registro que falla no frena el arranque', async () => {
    const d = deps();
    await expect(runBoot({ ...d, registerPwa: () => Promise.reject(new Error('x')) })).resolves.toEqual({ pairError: null });
    expect((d.transport as unknown as { connect: () => unknown }).connect).toHaveBeenCalled();
  });
});

describe('manifiesto', () => {
  const manifest = JSON.parse(readFileSync(here('../../../public/manifest.webmanifest'), 'utf8'));

  it('trae los campos del diseño (4.9)', () => {
    expect(manifest).toMatchObject({
      name: 'Tlaku',
      short_name: 'Tlaku',
      id: '/',
      start_url: '/',
      scope: '/',
      display: 'standalone',
      display_override: ['fullscreen', 'standalone'],
      orientation: 'any',
    });
    expect(manifest.theme_color).toMatch(/^#[0-9a-f]{6}$/i);
    expect(manifest.background_color).toMatch(/^#[0-9a-f]{6}$/i);
  });

  it('declara iconos de 192 y 512, uno maskable, y todos existen como PNG del tamaño dicho', () => {
    const icons: { src: string; sizes: string; type: string; purpose?: string }[] = manifest.icons;
    expect(icons.map((i) => i.sizes)).toEqual(expect.arrayContaining(['192x192', '512x512']));
    expect(icons.some((i) => i.purpose === 'maskable')).toBe(true);
    for (const icon of icons) {
      const png = readFileSync(here('../../../public' + icon.src));
      expect(png.subarray(1, 4).toString(), icon.src).toBe('PNG');
      const [w, h] = icon.sizes.split('x').map(Number);
      expect([png.readUInt32BE(16), png.readUInt32BE(20)], icon.src).toEqual([w, h]);
    }
  });

  it('no lleva datos del usuario ni códigos de emparejamiento', () => {
    expect(JSON.stringify(manifest)).not.toMatch(/pair|session|token|code=/i);
    expect(manifest.start_url).toBe('/');
  });

  it('index.html enlaza el manifiesto y el icono de iOS, y no tiene scripts en línea', () => {
    const html = readFileSync(here('../../../index.html'), 'utf8');
    expect(html).toContain('<link rel="manifest" href="/manifest.webmanifest"');
    expect(html).toContain('rel="apple-touch-icon"');
    expect(html).toContain('name="theme-color"');
    expect(html).toContain('apple-mobile-web-app-capable');
    const apple = readFileSync(here('../../../public/icons/apple-touch-icon.png'));
    expect([apple.readUInt32BE(16), apple.readUInt32BE(20)]).toEqual([180, 180]);
    for (const m of html.matchAll(/<script\b([^>]*)>/g)) expect(m[1], m[0]).toMatch(/\bsrc=/);
  });
});
