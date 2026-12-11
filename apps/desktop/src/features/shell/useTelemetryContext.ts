import { useEffect } from 'react';
import { getApi } from '@/api';
import { usePref } from '@/store';

/**
 * Telemetría: avisa a Rust del idioma y del modo de la interfaz que van en el próximo lote (una sola
 * suscripción, en la raíz de la ventana). El modo `ask` (aún no eligió) cuenta como completo. Una falla
 * de este comando nunca se muestra: la telemetría no debe molestar.
 */
export function useTelemetryContext(): void {
  const language = usePref('language');
  const uiMode = usePref('uiMode');
  useEffect(() => {
    getApi()
      .telemetrySetContext({ locale: language, ui: uiMode === 'simple' ? 'simple' : 'full' })
      .catch(() => undefined);
  }, [language, uiMode]);
}
