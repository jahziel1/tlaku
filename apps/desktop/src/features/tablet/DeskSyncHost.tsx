import { useEffect } from 'react';
import { isMainWindow } from '@/features/tabs/TabsHost';
import { startDeskSync } from './deskSync';

/**
 * Punto de montaje de la sincronización del documento con la tablet, del lado de la computadora (lo monta
 * el shell una sola vez). Solo la ventana principal: las ventanas extra no la atienden (la tablet trabaja
 * sobre las pestañas de la principal). Sin servidor de diseño encendido no llega ninguna petición, así que
 * no cuesta nada.
 */
export function DeskSyncHost() {
  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    void isMainWindow().then((main) => {
      if (main && !cancelled) stop = startDeskSync();
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);
  return null;
}
