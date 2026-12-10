// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '@/i18n';
import { cleanup, click, mount } from '@/test/dom';
import { FullscreenButton, fullscreenAvailable } from './FullscreenButton';

const setEnabled = (v: boolean | undefined) => Object.defineProperty(document, 'fullscreenEnabled', { configurable: true, value: v });

beforeEach(() => setLanguage('es'));
afterEach(async () => {
  await cleanup();
  setEnabled(undefined);
  Reflect.deleteProperty(document.documentElement, 'requestFullscreen');
});

describe('botón de pantalla completa', () => {
  it('no aparece si el navegador no la permite', async () => {
    setEnabled(false);
    expect(fullscreenAvailable()).toBe(false);
    const m = await mount(<FullscreenButton />);
    expect(m.host.querySelector('button')).toBeNull();
    // iPad Safari: la propiedad ni siquiera existe.
    setEnabled(undefined);
    const n = await mount(<FullscreenButton />);
    expect(n.host.querySelector('button')).toBeNull();
  });

  it('aparece si está disponible y pide la pantalla completa con el toque', async () => {
    setEnabled(true);
    const request = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(document.documentElement, 'requestFullscreen', { configurable: true, value: request });
    const m = await mount(<FullscreenButton />);
    const btn = m.host.querySelector('button')!;
    expect(btn.getAttribute('aria-label')).toBe('Pantalla completa');
    expect(btn.getAttribute('aria-pressed')).toBe('false');
    await click(btn);
    expect(request).toHaveBeenCalledOnce();
  });

  it('un rechazo del navegador no rompe nada', async () => {
    setEnabled(true);
    Object.defineProperty(document.documentElement, 'requestFullscreen', { configurable: true, value: vi.fn().mockRejectedValue(new Error('denied')) });
    const m = await mount(<FullscreenButton />);
    await click(m.host.querySelector('button')!);
    expect(m.host.querySelector('button')).not.toBeNull();
  });
});
