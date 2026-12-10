import { getApiKind, hasTauriRuntime } from '@/api';

/**
 * Registro del service worker de la tablet (ver `sw.ts` y `docs/diseno-tablet-t3.md`, sección 4.9).
 * Solo cuando la página es el modo tablet **y** llegó por `https:`: la ventana de escritorio de Tauri y
 * la tablet por HTTP plano no lo registran (el navegador tampoco lo permitiría fuera de un contexto seguro).
 */

/** Compilación de esta página; `sw.js` lleva la misma. En pruebas y en desarrollo no hay: `dev`. */
export const APP_BUILD: string = typeof __TLAKU_BUILD__ === 'string' ? __TLAKU_BUILD__ : 'dev';

export interface PwaEnv {
  /** `location.protocol`. */
  protocol: string;
  /** ¿Es la interfaz que se sirve a una tablet (no la ventana de Tauri ni el modo simulado)? */
  tablet: boolean;
  /** `navigator.serviceWorker`, si el navegador lo trae. */
  serviceWorker: Pick<ServiceWorkerContainer, 'register' | 'getRegistration'> | undefined;
}

/** El entorno real de la página. */
export function currentPwaEnv(): PwaEnv {
  return {
    protocol: typeof location === 'undefined' ? '' : location.protocol,
    tablet: !hasTauriRuntime() && getApiKind() === 'remote',
    serviceWorker: typeof navigator === 'undefined' ? undefined : navigator.serviceWorker,
  };
}

/** ¿Corresponde registrar el service worker? Solo con `https:` y en modo tablet. */
export function shouldRegister(env: PwaEnv): boolean {
  return env.protocol === 'https:' && env.tablet && env.serviceWorker !== undefined;
}

/**
 * Registra `/sw.js` (alcance `/`) si corresponde. Devuelve el registro, o `null` si no se registró
 * (HTTP, escritorio, navegador sin service workers o registro fallido: la tablet funciona igual sin él).
 */
export async function registerPwa(env: PwaEnv = currentPwaEnv()): Promise<ServiceWorkerRegistration | null> {
  if (!shouldRegister(env) || !env.serviceWorker) return null;
  try {
    return await env.serviceWorker.register('/sw.js', { scope: '/', updateViaCache: 'none' });
  } catch {
    return null;
  }
}

/** ¿La compilación del servidor es distinta de la de esta página? Sin dato del servidor no hay desajuste. */
export function buildMismatch(serverBuild: string | null | undefined, pageBuild: string = APP_BUILD): boolean {
  return !!serverBuild && serverBuild !== pageBuild;
}

/**
 * Pide al navegador que busque un `sw.js` nuevo cuando la compilación del servidor no coincide con la de
 * la página. Se conectará al `hello` del WebSocket (que traerá la compilación). Devuelve `true` si pidió la
 * actualización. No recarga la página: eso lo decide quien la llame.
 */
export async function requestUpdateIfStale(
  serverBuild: string | null | undefined,
  env: PwaEnv = currentPwaEnv(),
  pageBuild: string = APP_BUILD,
): Promise<boolean> {
  if (!shouldRegister(env) || !buildMismatch(serverBuild, pageBuild)) return false;
  try {
    const registration = await env.serviceWorker?.getRegistration('/');
    if (!registration) return false;
    await registration.update();
    return true;
  } catch {
    return false;
  }
}
