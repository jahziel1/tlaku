/** Datos opcionales del taller que salen en la cotización. Viven en la preferencia `quoteShop` (`preferences.json`). */
export interface QuoteShop {
  name: string;
  /** Teléfono, correo, dirección o lo que la persona quiera que vea su cliente (hasta 300 caracteres). */
  contact: string;
}

export const MAX_SHOP_NAME = 80;
export const MAX_SHOP_CONTACT = 300;

/** Valor de fábrica compartido (nadie lo modifica). */
export const NO_QUOTE_SHOP: QuoteShop = { name: '', contact: '' };

/** Quita caracteres de control (salvo el salto de línea del contacto) y recorta. */
export function cleanText(raw: unknown, max: number, multiline: boolean): string {
  if (typeof raw !== 'string') return '';
  let out = '';
  for (const ch of raw.replace(/\r\n?/g, '\n')) {
    const code = ch.codePointAt(0)!;
    if (code === 10 && multiline) out += ch;
    else if (code >= 32 && code !== 127) out += ch;
  }
  return out.trim().slice(0, max);
}

/** Saneado de lo que llega del disco o de un paquete; siempre devuelve un valor usable. */
export function sanitizeQuoteShop(raw: unknown): QuoteShop {
  if (!raw || typeof raw !== 'object') return NO_QUOTE_SHOP;
  const o = raw as Record<string, unknown>;
  const name = cleanText(o.name, MAX_SHOP_NAME, false);
  const contact = cleanText(o.contact, MAX_SHOP_CONTACT, true);
  return name || contact ? { name, contact } : NO_QUOTE_SHOP;
}
