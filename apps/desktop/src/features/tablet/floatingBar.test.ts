import { describe, expect, it } from 'vitest';
import { BAR_GAP, BAR_MARGIN, overlaps, placeFloatingBar, type Box } from './floatingBar';

const area = { w: 1000, h: 600 };
const bar = { w: 300, h: 56 };

describe('barra flotante de la selección', () => {
  it('va debajo del objeto, centrada, si cabe', () => {
    const sel: Box = { left: 400, top: 100, right: 600, bottom: 250 };
    const p = placeFloatingBar(sel, bar, area);
    expect(p.side).toBe('below');
    expect(p.top).toBe(250 + BAR_GAP);
    expect(p.left).toBe(350);
    expect(overlaps({ left: p.left, top: p.top, right: p.left + bar.w, bottom: p.top + bar.h }, sel)).toBe(false);
  });

  it('si debajo no cabe, va arriba', () => {
    const sel: Box = { left: 400, top: 380, right: 600, bottom: 560 };
    const p = placeFloatingBar(sel, bar, area);
    expect(p.side).toBe('above');
    expect(p.top).toBe(380 - BAR_GAP - bar.h);
  });

  it('si el objeto ocupa todo el alto, se pone a un lado sin tapar nada', () => {
    const sel: Box = { left: 300, top: 0, right: 600, bottom: 600 };
    const p = placeFloatingBar(sel, bar, area);
    expect(p.side).toBe('right');
    expect(overlaps({ left: p.left, top: p.top, right: p.left + bar.w, bottom: p.top + bar.h }, sel)).toBe(false);
  });

  it('nunca sale del área, ni con el objeto en una esquina', () => {
    const corners: Box[] = [
      { left: 0, top: 0, right: 40, bottom: 40 },
      { left: 960, top: 0, right: 1000, bottom: 40 },
      { left: 0, top: 560, right: 40, bottom: 600 },
      { left: 960, top: 560, right: 1000, bottom: 600 },
    ];
    for (const sel of corners) {
      const p = placeFloatingBar(sel, bar, area);
      expect(p.left, JSON.stringify(sel)).toBeGreaterThanOrEqual(BAR_MARGIN);
      expect(p.top).toBeGreaterThanOrEqual(BAR_MARGIN);
      expect(p.left + bar.w).toBeLessThanOrEqual(area.w - BAR_MARGIN);
      expect(p.top + bar.h).toBeLessThanOrEqual(area.h - BAR_MARGIN);
    }
  });

  it('si no hay sitio libre (el objeto lo llena todo), queda pegada abajo dentro del área', () => {
    const p = placeFloatingBar({ left: 0, top: 0, right: 1000, bottom: 600 }, bar, area);
    expect(p.side).toBe('inside');
    expect(p.top + bar.h).toBeLessThanOrEqual(area.h - BAR_MARGIN);
  });
});
