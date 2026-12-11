import type { JobPreview } from '@/api/types';
import { t } from '@/i18n';
import { cutRuns, simplify } from '@/features/remote/snapshot';
import type { CostResult } from './costModel';
import { formatMoney } from './currency';
import { cleanText, type QuoteShop } from './quoteShop';

/**
 * Cotización para el cliente (mejora 3 del plan de usuarios). Aquí vive lo puro: armar los datos
 * que se imprimen. Por defecto NO lleva el desglose interno (costos ni margen): el cliente solo ve
 * pieza, cantidad, precio unitario y total. El desglose entra únicamente si la persona lo pide.
 */

export const VALID_DAYS_DEFAULT = 15;
export const VALID_DAYS_MAX = 365;
export const NOTES_MAX = 600;
export const PIECE_MAX = 120;

/** Una fila del desglose interno (solo se imprime si se eligió mostrarlo). */
export interface QuoteBreakdownRow {
  label: string;
  /** Importe por pieza, ya con formato regional. */
  value: string;
}

export interface QuoteData {
  shop: QuoteShop;
  piece: string;
  /** Fechas ya escritas en el idioma de la interfaz. */
  date: string;
  validUntil: string | null;
  quantity: number;
  unitPrice: string;
  total: string;
  notes: string;
  /** SVG de la miniatura del diseño (fondo blanco), o `null` si no hay recorrido que dibujar. */
  thumb: string | null;
  /** `null` = sin desglose (lo normal). */
  breakdown: QuoteBreakdownRow[] | null;
}

export interface QuoteOptions {
  shop: QuoteShop;
  piece: string;
  /** Fecha ISO de hoy (`2026-10-15`). */
  isoDate: string;
  /** Días de validez; 0 = sin fecha de validez. */
  validDays: number;
  notes: string;
  thumb: string | null;
  showBreakdown: boolean;
  quantity: number;
  /** Etiqueta regional (`es-MX`) y moneda. */
  tag: string;
  currency: string;
}

/** Entero entre 0 y `VALID_DAYS_MAX`; lo que no es número da el valor de fábrica. */
export function sanitizeValidDays(raw: number): number {
  if (!Number.isFinite(raw)) return VALID_DAYS_DEFAULT;
  return Math.min(VALID_DAYS_MAX, Math.max(0, Math.floor(raw)));
}

/** `2026-10-15` + 15 días = `2026-10-30`. En UTC, para que el horario de verano no corra el día. */
export function addDays(iso: string, days: number): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return null;
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + days));
  if (Number.isNaN(d.getTime())) return null;
  return d.toISOString().slice(0, 10);
}

/** Fecha ISO escrita con el formato regional (`15 de octubre de 2026`); si no es una fecha, tal cual. */
export function longDate(iso: string, tag: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return iso;
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  if (Number.isNaN(d.getTime())) return iso;
  return new Intl.DateTimeFormat(tag, { dateStyle: 'long', timeZone: 'UTC' }).format(d);
}

/** Etiquetas de las líneas de costo por pieza; el resto del desglose se arma aparte. */
export function breakdownRows(result: CostResult, currency: string, tag: string, lineLabel: (id: CostResult['lines'][number]['id']) => string): QuoteBreakdownRow[] {
  const money = (v: number) => formatMoney(v, currency, tag);
  const rows: QuoteBreakdownRow[] = [];
  for (const l of result.lines) if (l.perPiece !== 0) rows.push({ label: lineLabel(l.id), value: money(l.perPiece) });
  rows.push({ label: t('costs.quote.bd.cost'), value: money(result.cost) });
  if (result.commission !== 0) rows.push({ label: t('costs.quote.bd.commission'), value: money(result.commission) });
  if (result.tax !== 0) rows.push({ label: t('costs.quote.bd.tax'), value: money(result.tax) });
  rows.push({ label: t('costs.quote.bd.profit'), value: money(result.profit) });
  return rows;
}

/**
 * Los datos de la cotización. Devuelve `null` si no hay precio (sin trabajo o imposible de calcular):
 * una cotización sin precio no sirve.
 */
export function buildQuote(result: CostResult, opts: QuoteOptions, lineLabel: (id: CostResult['lines'][number]['id']) => string): QuoteData | null {
  if (result.price === null) return null;
  const money = (v: number) => formatMoney(v, opts.currency, opts.tag);
  const q = Math.max(1, Math.floor(opts.quantity));
  const total = result.batchPrice ?? result.price * q;
  const until = opts.validDays > 0 ? addDays(opts.isoDate, opts.validDays) : null;
  return {
    shop: opts.shop,
    piece: cleanText(opts.piece, PIECE_MAX, false),
    date: longDate(opts.isoDate, opts.tag),
    validUntil: until ? longDate(until, opts.tag) : null,
    quantity: q,
    unitPrice: money(result.price),
    total: money(total),
    notes: cleanText(opts.notes, NOTES_MAX, true),
    thumb: opts.thumb,
    breakdown: opts.showBreakdown ? breakdownRows(result, opts.currency, opts.tag, lineLabel) : null,
  };
}

const r1 = (v: number) => String(Math.round(v * 10) / 10);

/** Puntos máximos de la miniatura (la cotización no necesita el detalle fino). */
const THUMB_POINTS = 1200;
/** Más movimientos que esto: no vale la pena resumirlos. */
const MAX_MOVES = 2_000_000;

/**
 * Miniatura del diseño para el papel: el recorrido con láser sobre fondo blanco, recortado a la caja
 * del propio diseño (no a la cama), con Y hacia arriba. `null` si no hay nada que dibujar.
 */
export function quoteThumbnail(preview: JobPreview | null): string | null {
  if (!preview || preview.moves.length === 0 || preview.moves.length / 4 > MAX_MOVES) return null;
  let runs = cutRuns(preview.moves);
  if (runs.length === 0) return null;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const r of runs) {
    for (let i = 0; i + 1 < r.length; i += 2) {
      minX = Math.min(minX, r[i]!);
      maxX = Math.max(maxX, r[i]!);
      minY = Math.min(minY, r[i + 1]!);
      maxY = Math.max(maxY, r[i + 1]!);
    }
  }
  const w = maxX - minX;
  const h = maxY - minY;
  if (![w, h, minX, minY].every(Number.isFinite) || (w <= 0 && h <= 0)) return null;
  const size = Math.max(w, h);
  const eps = size / 400;
  runs = runs.map((r) => simplify(r, eps));
  const points = runs.reduce((a, r) => a + r.length / 2, 0);
  if (points > THUMB_POINTS) {
    const stride = Math.ceil(points / THUMB_POINTS);
    runs = runs.filter((_, i) => i % stride === 0);
  }
  const pad = size * 0.04;
  const d = runs.map((r) => 'M' + r1(r[0]!) + ' ' + r1(r[1]!) + r.slice(2).reduce((acc, v, k) => acc + (k % 2 === 0 ? 'L' : ' ') + r1(v), '')).join('');
  const vw = w + 2 * pad;
  const vh = h + 2 * pad;
  // Y hacia arriba: se voltea dentro de la caja del diseño.
  const flip = `matrix(1 0 0 -1 0 ${r1(minY * 2 + h)})`;
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${r1(minX - pad)} ${r1(minY - pad)} ${r1(vw)} ${r1(vh)}" preserveAspectRatio="xMidYMid meet">` +
    `<g transform="${flip}"><path d="${d}" fill="none" stroke="#111" stroke-width="${r1(Math.max(size / 250, 0.1))}" stroke-linecap="round" stroke-linejoin="round"/></g></svg>`
  );
}
