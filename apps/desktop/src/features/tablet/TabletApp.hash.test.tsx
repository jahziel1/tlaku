// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '@/i18n';
import { cleanup, mount } from '@/test/dom';

const bootTablet = vi.fn(() => Promise.resolve({ pairError: null }));
vi.mock('./boot', () => ({ bootTablet: () => bootTablet() }));

const { TabletApp } = await import('./TabletApp');

beforeEach(() => {
  setLanguage('es');
  bootTablet.mockClear();
  window.history.replaceState(null, '', '/');
});
afterEach(cleanup);

async function changeHash(hash: string) {
  await act(async () => {
    window.history.replaceState(null, '', `/${hash}`);
    window.dispatchEvent(new HashChangeEvent('hashchange'));
  });
}

describe('enlace del QR sobre una pestaña ya abierta', () => {
  it('un #pair= nuevo vuelve a arrancar para canjear el código (Safari no recarga si solo cambia el fragmento)', async () => {
    await mount(<TabletApp />);
    expect(bootTablet).toHaveBeenCalledTimes(1);
    await changeHash('#pair=0123456789abcdef0123456789abcdef');
    expect(bootTablet).toHaveBeenCalledTimes(2);
  });

  it('otro fragmento cualquiera no arranca de nuevo', async () => {
    await mount(<TabletApp />);
    await changeHash('#algo');
    expect(bootTablet).toHaveBeenCalledTimes(1);
  });

  it('al desmontar deja de escuchar', async () => {
    const m = await mount(<TabletApp />);
    await m.unmount();
    await changeHash('#pair=0123456789abcdef0123456789abcdef');
    expect(bootTablet).toHaveBeenCalledTimes(1);
  });
});
