import { beforeEach, describe, expect, it } from 'vitest';
import type { JobPreview } from '@/api/types';
import { setLanguage } from '@/i18n';
import { computeCost, DEFAULT_MATERIAL, DEFAULT_SALES, type CostInputs } from './costModel';
import { addDays, buildQuote, longDate, quoteThumbnail, sanitizeValidDays, type QuoteOptions } from './quote';
import { NO_QUOTE_SHOP, sanitizeQuoteShop } from './quoteShop';

const INPUTS: CostInputs = {
  job: { runS: 3600, laserOnS: 1800, bboxMm2: 10_000, realMm2: 6_000 },
  machine: { hourlyRate: 60, tubePrice: 0, tubeLifeH: 2000, watts: 0, accessoryWatts: 0 },
  material: { ...DEFAULT_MATERIAL, sheetPrice: 0, wastePct: 0 },
  materialMode: 'bbox',
  sales: { ...DEFAULT_SALES, margin: 30, commission: 0, tax: 0, currency: 'MXN' },
  piecesInDesign: 1,
  quantity: 4,
  timeUsed: 'estimate',
};

const OPTS: QuoteOptions = {
  shop: { name: 'Taller Luz', contact: 'luz@example.com' },
  piece: 'Llavero',
  isoDate: '2026-10-15',
  validDays: 15,
  notes: 'Entrega en 5 días.',
  thumb: null,
  showBreakdown: false,
  quantity: 4,
  tag: 'es-MX',
  currency: 'MXN',
};

const label = (id: string) => id;

beforeEach(() => setLanguage('es'));

describe('fechas de la cotización', () => {
  it('suma días en calendario, también al cambiar de mes y de año', () => {
    expect(addDays('2026-10-15', 15)).toBe('2026-10-30');
    expect(addDays('2026-10-25', 10)).toBe('2026-11-04');
    expect(addDays('2026-12-25', 10)).toBe('2027-01-04');
    expect(addDays('2028-02-20', 10)).toBe('2028-03-01'); // bisiesto
    expect(addDays('no-fecha', 3)).toBeNull();
  });

  it('escribe la fecha larga en el idioma de la región', () => {
    expect(longDate('2026-10-15', 'es-MX')).toContain('octubre');
    expect(longDate('2026-10-15', 'en-US')).toContain('October');
    expect(longDate('basura', 'es-MX')).toBe('basura');
  });

  it('la validez en días se acota y lo que no es número vuelve al valor de fábrica', () => {
    expect(sanitizeValidDays(10.9)).toBe(10);
    expect(sanitizeValidDays(-3)).toBe(0);
    expect(sanitizeValidDays(99_999)).toBe(365);
    expect(sanitizeValidDays(NaN)).toBe(15);
  });
});

describe('datos del taller', () => {
  it('sanea lo que llega del disco', () => {
    expect(sanitizeQuoteShop(null)).toBe(NO_QUOTE_SHOP);
    expect(sanitizeQuoteShop('x')).toBe(NO_QUOTE_SHOP);
    expect(sanitizeQuoteShop({ name: 3, contact: [] })).toBe(NO_QUOTE_SHOP);
    expect(sanitizeQuoteShop({ name: '  Taller\u0007 Luz ', contact: 'a\r\nb\u0000c' })).toEqual({ name: 'Taller Luz', contact: 'a\nbc' });
    expect(sanitizeQuoteShop({ name: 'x'.repeat(500), contact: '' }).name).toHaveLength(80);
  });
});

describe('buildQuote', () => {
  const result = computeCost(INPUTS, 2); // 1 h × 60 = 60 de costo; precio con 30 % sobre costo = 78

  it('arma pieza, cantidad, precio unitario, total y validez', () => {
    const q = buildQuote(result, OPTS, label)!;
    expect(q.piece).toBe('Llavero');
    expect(q.quantity).toBe(4);
    expect(q.unitPrice).toBe('$78.00');
    expect(q.total).toBe('$312.00');
    expect(q.validUntil).toContain('octubre');
    expect(q.date).toContain('2026');
    expect(q.notes).toBe('Entrega en 5 días.');
    expect(q.shop).toEqual(OPTS.shop);
  });

  it('por omisión NO lleva el desglose interno', () => {
    const q = buildQuote(result, OPTS, label)!;
    expect(q.breakdown).toBeNull();
    // ni el costo ni la ganancia aparecen en nada de lo que se imprime
    expect(JSON.stringify(q)).not.toContain('60.00');
  });

  it('con «mostrar desglose» sí trae costo y ganancia por pieza', () => {
    const q = buildQuote(result, { ...OPTS, showBreakdown: true }, label)!;
    const text = q.breakdown!.map((r) => `${r.label}=${r.value}`).join('|');
    expect(text).toContain('machine=$60.00');
    expect(text).toContain('Costo por pieza=$60.00');
    expect(text).toContain('Ganancia, por pieza=$18.00');
  });

  it('sin días de validez no hay fecha límite', () => {
    expect(buildQuote(result, { ...OPTS, validDays: 0 }, label)!.validUntil).toBeNull();
  });

  it('sin precio posible no hay cotización', () => {
    const impossible = computeCost({ ...INPUTS, sales: { ...INPUTS.sales, commission: 70, tax: 30 } }, 2);
    expect(impossible.price).toBeNull();
    expect(buildQuote(impossible, OPTS, label)).toBeNull();
  });

  it('limpia los textos libres (control fuera, largo acotado)', () => {
    const q = buildQuote(result, { ...OPTS, piece: 'A\u0000B'.padEnd(500, 'x'), notes: 'n'.repeat(5000) }, label)!;
    expect(q.piece.includes('\u0000')).toBe(false);
    expect(q.piece.length).toBe(120);
    expect(q.notes.length).toBe(600);
  });
});

describe('miniatura del diseño', () => {
  const preview = (moves: number[]): JobPreview => ({ layers: [], moves, move_times: [], total_s: 0, bounds: [[0, 0], [0, 0]], order_note: null, warnings: [] });

  it('dibuja el recorrido con láser en blanco y negro, recortado a la caja del diseño', () => {
    const svg = quoteThumbnail(preview([0, 50, 20, 0, 1, 90, 20, 80, 1, 90, 60, 80, 1, 50, 60, 80, 1, 50, 20, 80]))!;
    expect(svg.startsWith('<svg')).toBe(true);
    expect(svg).toContain('stroke="#111"');
    // la caja es 40 × 40 mm con 4 % de margen: nunca la cama completa
    const vb = /viewBox="([^"]+)"/.exec(svg)![1]!.split(' ').map(Number);
    expect(vb[2]).toBeCloseTo(43.2, 0);
    expect(vb[3]).toBeCloseTo(43.2, 0);
  });

  it('sin recorrido con láser no hay miniatura', () => {
    expect(quoteThumbnail(null)).toBeNull();
    expect(quoteThumbnail(preview([]))).toBeNull();
    expect(quoteThumbnail(preview([0, 0, 0, 0, 1, 10, 10, 0]))).toBeNull(); // potencia 0: solo viaje
  });
});
