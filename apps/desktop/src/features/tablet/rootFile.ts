import { getApi, getApiKind } from '@/api';
import { t } from '@/i18n';

/** `tlaku-root-<8 hex>.cer`: los primeros cuatro bytes de la huella, para distinguir una raíz de otra. */
export function rootFileName(fingerprint: string): string {
  const hex = fingerprint.replace(/[^0-9a-fA-F]/g, '').slice(0, 8).toLowerCase();
  return `tlaku-root-${hex}.cer`;
}

/**
 * Pide dónde guardar el certificado raíz (diálogo de guardar de la app) y lo escribe con
 * `designRemoteSaveRoot`. En el modo simulado (navegador) no hay diálogo: usa el nombre sugerido.
 * Devuelve la ruta, o `null` si la persona canceló.
 */
export async function saveRootCertificate(fingerprint: string): Promise<string | null> {
  const suggested = rootFileName(fingerprint);
  let path: string | null = suggested;
  if (getApiKind() === 'tauri') {
    const dialog = await import('@tauri-apps/plugin-dialog');
    path = await dialog.save({ filters: [{ name: t('tablet.tls.save.filter'), extensions: ['cer', 'crt'] }], defaultPath: suggested, title: t('tablet.tls.save.title') });
    if (!path) return null;
  }
  await getApi().designRemoteSaveRoot({ path });
  return path;
}
