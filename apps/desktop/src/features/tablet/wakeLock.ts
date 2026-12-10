/**
 * Pantalla encendida mientras se dibuja en la tablet (T3-6). `navigator.wakeLock` solo existe con
 * contexto seguro (HTTPS): en HTTP o en un navegador sin él no se hace nada, como hasta ahora. El
 * navegador suelta el bloqueo solo cuando la página se oculta, así que se vuelve a pedir al volver.
 */

export interface WakeLockSentinelLike {
  released?: boolean;
  release(): Promise<void>;
}

export interface WakeEnv {
  isSecureContext: boolean;
  wakeLock?: { request(type: 'screen'): Promise<WakeLockSentinelLike> } | null;
  doc: Pick<Document, 'visibilityState' | 'addEventListener' | 'removeEventListener'>;
}

export function browserWakeEnv(): WakeEnv | null {
  if (typeof window === 'undefined' || typeof document === 'undefined') return null;
  const nav = navigator as Navigator & { wakeLock?: WakeEnv['wakeLock'] };
  return { isSecureContext: window.isSecureContext === true, wakeLock: nav.wakeLock, doc: document };
}

/** ¿Hay Wake Lock disponible? */
export function wakeLockSupported(env: WakeEnv | null): env is WakeEnv & { wakeLock: NonNullable<WakeEnv['wakeLock']> } {
  return env !== null && env.isSecureContext && typeof env.wakeLock?.request === 'function';
}

/** Pide mantener la pantalla encendida; devuelve la función que lo suelta. Sin soporte no hace nada. */
export function keepScreenAwake(env: WakeEnv | null = browserWakeEnv()): () => void {
  if (!wakeLockSupported(env)) return () => undefined;
  const lock = env.wakeLock;
  let sentinel: WakeLockSentinelLike | null = null;
  let stopped = false;
  let pending = false;

  const request = async () => {
    if (stopped || pending || env.doc.visibilityState !== 'visible') return;
    if (sentinel && sentinel.released !== true) return;
    pending = true;
    try {
      const s = await lock.request('screen');
      if (stopped) await s.release().catch(() => undefined);
      else sentinel = s;
    } catch {
      // Sin permiso o con la batería baja el navegador lo niega: la pantalla se apagará como siempre.
    } finally {
      pending = false;
    }
  };
  const onVisible = () => void request();

  env.doc.addEventListener('visibilitychange', onVisible);
  void request();
  return () => {
    stopped = true;
    env.doc.removeEventListener('visibilitychange', onVisible);
    const s = sentinel;
    sentinel = null;
    if (s) void s.release().catch(() => undefined);
  };
}
