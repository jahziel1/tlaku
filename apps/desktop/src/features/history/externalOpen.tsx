import { useEffect } from 'react';
import { getApi } from '@/api';
import { isMainWindow, whenTabsReady } from '@/features/tabs/TabsHost';
import { isScriptPath, openScriptFile } from '@/features/scripts';
import { openPathInTab } from './files';

/**
 * Archivos que llegan a la app desde fuera: doble clic en un `.tlaku` («Abrir con»), el archivo con el
 * que se lanzó Tlaku, o un segundo Tlaku lanzado con un archivo mientras ya había uno abierto (el
 * motor, con instancia única, se los pasa a este y se cierra). Cada archivo se abre con el flujo normal
 * de la app, sin diálogos, en una pestaña (ver `openPathInTab`); un `.tlakuscript` se carga en el diálogo de scripts. El motor trae la ventana al frente.
 */

/** Abre las rutas una tras otra (las que fallan avisan por su cuenta). */
export async function openExternalPaths(paths: string[], open: (path: string) => Promise<boolean> = openPathInTab): Promise<void> {
  for (const path of paths) {
    // Un script nunca se ejecuta al abrirlo: se carga en el diálogo «Scripts» con el aviso de revisar el código.
    if (isScriptPath(path)) await openScriptFile(path);
    else await open(path);
  }
}

/**
 * Se suscribe a `app://open-files`, espera a que termine el arranque de las pestañas (para que lo
 * abierto desde fuera quede después de la sesión anterior y no al revés) y pide al motor lo que llegó
 * antes de estar listos. Devuelve cómo deshacerlo.
 */
export function startExternalOpen(open: (path: string) => Promise<boolean> = openPathInTab): () => void {
  const api = getApi();
  let stopped = false;
  let off: (() => void) | undefined;
  let queue: Promise<void> = Promise.resolve();
  const enqueue = (paths: string[]) => {
    queue = queue.then(() => openExternalPaths(paths, open));
  };
  void (async () => {
    // Primero la suscripción y después la pregunta: lo que llegue entre las dos no se pierde.
    const unlisten = await api.on('app://open-files', (p) => enqueue(p.paths));
    if (stopped) return unlisten();
    off = unlisten;
    await whenTabsReady();
    if (stopped) return;
    enqueue(await api.openRequestsTake());
  })();
  return () => {
    stopped = true;
    off?.();
  };
}

/** Punto de montaje (lo monta el shell una sola vez; solo la ventana principal recibe estos archivos). */
export function ExternalOpenHost() {
  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    void isMainWindow().then((main) => {
      if (main && !cancelled) stop = startExternalOpen();
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);
  return null;
}
