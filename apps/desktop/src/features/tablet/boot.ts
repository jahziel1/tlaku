import { getTabletTransport, pairWithCode, readPairCode, RemoteError, type RemoteTransport } from '@/api/remote';
import { registerPwa } from './pwa';

/** Lo que dejó el arranque de la tablet. */
export interface BootResult {
  /** Por qué no se pudo emparejar con el código del QR; `null` si no había código o salió bien. */
  pairError: string | null;
}

interface BootDeps {
  transport: RemoteTransport;
  pair: (code: string) => Promise<void>;
  /** Dirección de la página (de ahí sale el código del QR). */
  location: { hash: string; pathname: string; search: string };
  /** Quita el código de la barra de direcciones y del historial. */
  forget: (url: string) => void;
  /** Registra el service worker (solo con HTTPS y en modo tablet; ver `pwa.ts`). Opcional. */
  registerPwa?: () => Promise<unknown>;
}

/**
 * Arranque de la interfaz en modo tablet: si la dirección trae `#pair=<código>`, lo canjea por la
 * sesión (una sola vez) y borra el código de la barra de direcciones; después abre el canal de
 * edición. Todo lo demás de la app de escritorio (dispositivos, preferencias, actualizador,
 * automatización, versiones...) **no se arranca**: esos comandos no están en la lista blanca de la
 * tablet y pedirlos solo daría errores (ver `docs/diseno-tablet-t2.md`, sección 4).
 */
export async function runBoot(deps: BootDeps): Promise<BootResult> {
  let pairError: string | null = null;
  // No espera: la tablet funciona igual sin service worker, y un fallo del registro no frena el arranque.
  void deps.registerPwa?.().catch(() => undefined);
  const code = readPairCode(deps.location.hash);
  if (code) {
    try {
      await deps.pair(code);
    } catch (e) {
      pairError = e instanceof RemoteError ? e.message : String(e);
    }
    // El código ya se gastó (o falló): no debe quedar en la barra ni en el historial del navegador.
    deps.forget(deps.location.pathname + deps.location.search);
  }
  if (!pairError) {
    try {
      await deps.transport.connect();
    } catch {
      /* el estado del enlace dice qué pasó (no emparejada, ocupada, sin red) */
    }
  }
  return { pairError };
}

let inflight: Promise<BootResult> | null = null;

/** Arranca una vez aunque React monte dos veces el componente (StrictMode); volver a llamar tras terminar reintenta. */
export function bootTablet(): Promise<BootResult> {
  inflight ??= runBoot({
    transport: getTabletTransport(),
    pair: (code) => pairWithCode(code),
    location: window.location,
    forget: (url) => window.history.replaceState(null, '', url),
    registerPwa: () => registerPwa(),
  }).finally(() => {
    inflight = null;
  });
  return inflight;
}
