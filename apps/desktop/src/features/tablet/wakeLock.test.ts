import { describe, expect, it, vi } from 'vitest';
import { keepScreenAwake, wakeLockSupported, type WakeEnv, type WakeLockSentinelLike } from './wakeLock';

/** Un documento falso con `visibilitychange` a mano. */
function fakeDoc(state: 'visible' | 'hidden' = 'visible') {
  const listeners = new Set<() => void>();
  const doc = {
    visibilityState: state,
    addEventListener: vi.fn((_: string, fn: () => void) => listeners.add(fn)),
    removeEventListener: vi.fn((_: string, fn: () => void) => listeners.delete(fn)),
  };
  return {
    doc: doc as unknown as WakeEnv['doc'],
    show(next: 'visible' | 'hidden') {
      doc.visibilityState = next;
      for (const fn of [...listeners]) fn();
    },
    count: () => listeners.size,
  };
}

function fakeLock() {
  const sentinels: (WakeLockSentinelLike & { release: ReturnType<typeof vi.fn> })[] = [];
  const request = vi.fn(async () => {
    const s = { released: false, release: vi.fn(async () => void (s.released = true)) };
    sentinels.push(s);
    return s;
  });
  return { wakeLock: { request }, request, sentinels };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe('Wake Lock de la tablet', () => {
  it('con contexto seguro se pide la pantalla encendida y se suelta al salir', async () => {
    const d = fakeDoc();
    const l = fakeLock();
    const stop = keepScreenAwake({ isSecureContext: true, wakeLock: l.wakeLock, doc: d.doc });
    await tick();
    expect(l.request).toHaveBeenCalledWith('screen');
    expect(d.count()).toBe(1);
    stop();
    expect(l.sentinels[0]!.release).toHaveBeenCalledOnce();
    expect(d.count()).toBe(0);
  });

  it('el navegador lo suelta al ocultar la página: se vuelve a pedir al volver a verla', async () => {
    const d = fakeDoc();
    const l = fakeLock();
    const stop = keepScreenAwake({ isSecureContext: true, wakeLock: l.wakeLock, doc: d.doc });
    await tick();
    // Al ocultarse, el navegador libera el bloqueo por su cuenta.
    d.show('hidden');
    l.sentinels[0]!.released = true;
    await tick();
    expect(l.request).toHaveBeenCalledTimes(1); // oculta: no se pide
    d.show('visible');
    await tick();
    expect(l.request).toHaveBeenCalledTimes(2);
    // Si el bloqueo sigue vivo, volver a verla no pide otro.
    d.show('hidden');
    d.show('visible');
    await tick();
    expect(l.request).toHaveBeenCalledTimes(2);
    stop();
    expect(l.sentinels[1]!.release).toHaveBeenCalledOnce();
  });

  it('no se pide con la página oculta', async () => {
    const d = fakeDoc('hidden');
    const l = fakeLock();
    keepScreenAwake({ isSecureContext: true, wakeLock: l.wakeLock, doc: d.doc })();
    await tick();
    expect(l.request).not.toHaveBeenCalled();
  });

  it('en contexto inseguro o sin la API no se pide nada ni se escucha nada', async () => {
    const d = fakeDoc();
    const l = fakeLock();
    expect(wakeLockSupported({ isSecureContext: false, wakeLock: l.wakeLock, doc: d.doc })).toBe(false);
    const stopHttp = keepScreenAwake({ isSecureContext: false, wakeLock: l.wakeLock, doc: d.doc });
    const stopNone = keepScreenAwake({ isSecureContext: true, wakeLock: undefined, doc: d.doc });
    const stopNull = keepScreenAwake(null);
    await tick();
    expect(l.request).not.toHaveBeenCalled();
    expect(d.doc.addEventListener).not.toHaveBeenCalled();
    expect(() => (stopHttp(), stopNone(), stopNull())).not.toThrow();
  });

  it('si el navegador lo niega no pasa nada, y si se sale antes de que llegue, se suelta', async () => {
    const d = fakeDoc();
    const denied = { request: vi.fn().mockRejectedValue(new Error('NotAllowedError')) };
    const stop = keepScreenAwake({ isSecureContext: true, wakeLock: denied, doc: d.doc });
    await tick();
    expect(() => stop()).not.toThrow();

    const late = fakeDoc();
    let grant!: (s: WakeLockSentinelLike) => void;
    const slow = { request: vi.fn(() => new Promise<WakeLockSentinelLike>((r) => (grant = r))) };
    const stopLate = keepScreenAwake({ isSecureContext: true, wakeLock: slow, doc: late.doc });
    stopLate();
    const s = { released: false, release: vi.fn(async () => undefined) };
    grant(s);
    await tick();
    expect(s.release).toHaveBeenCalledOnce();
  });
});
