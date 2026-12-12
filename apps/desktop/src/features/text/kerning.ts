import type { TextKerning, TextObject } from '@/api/types';

/** Cuántos huecos se ofrecen para editar a mano (el resto del texto no se muestra). */
export const MAX_KERN_GAPS = 48;

/** Un hueco editable: entre el carácter `index - 1` y el `index` del texto. */
export interface KernSlot {
  /** Posición del carácter que va después del hueco, sobre el texto entero. */
  index: number;
  before: string;
  after: string;
}

/**
 * Texto tal como lo ve el motor para numerar los huecos: saltos `\r\n` como uno, tabuladores
 * como cuatro espacios y, si el objeto fuerza mayúsculas, en mayúsculas.
 */
export function kerningText(t: Pick<TextObject, 'text' | 'uppercase'>): string {
  const base = t.text.replace(/\r\n/g, '\n').replace(/\r/g, '\n').replace(/\t/g, '    ');
  return t.uppercase ? base.toUpperCase() : base;
}

/** Huecos entre dos letras seguidas de la misma línea (sin espacios), en orden de lectura. */
export function kernSlots(t: Pick<TextObject, 'text' | 'uppercase'>): { slots: KernSlot[]; truncated: boolean } {
  const chars = [...kerningText(t)];
  const slots: KernSlot[] = [];
  for (let i = 1; i < chars.length; i++) {
    const [a, b] = [chars[i - 1]!, chars[i]!];
    if (/\s/.test(a) || /\s/.test(b)) continue;
    slots.push({ index: i, before: a, after: b });
  }
  return { slots: slots.slice(0, MAX_KERN_GAPS), truncated: slots.length > MAX_KERN_GAPS };
}

/** Milésimas de em que el kerning manual suma en este hueco (el hueco manda sobre el par). */
export function kernValue(k: TextKerning | undefined, slot: KernSlot): number {
  const gap = k?.gaps.find((g) => g.index === slot.index);
  if (gap) return gap.value;
  return k?.pairs.find((p) => p.pair === slot.before + slot.after)?.value ?? 0;
}

/** Valor que da solo la regla del par (sin el ajuste del hueco). */
export function pairValue(k: TextKerning | undefined, slot: KernSlot): number {
  return k?.pairs.find((p) => p.pair === slot.before + slot.after)?.value ?? 0;
}

/** Deja `undefined` si no queda ningún ajuste: un documento sin kerning no guarda el campo. */
export function compactKerning(k: TextKerning): TextKerning | undefined {
  const pairs = k.pairs.filter((p) => p.value !== 0);
  return pairs.length === 0 && k.gaps.length === 0 ? undefined : { pairs, gaps: k.gaps };
}

/**
 * Fija el kerning de un hueco. Con `byPair` escribe la regla del par (vale para todas las
 * apariciones) y quita el ajuste propio de ese hueco; si no, escribe el ajuste del hueco, y si
 * coincide con lo que ya da el par lo quita para no guardar de más.
 */
export function withKerning(k: TextKerning | undefined, slot: KernSlot, value: number, byPair: boolean): TextKerning | undefined {
  const cur: TextKerning = { pairs: [...(k?.pairs ?? [])], gaps: [...(k?.gaps ?? [])] };
  const key = slot.before + slot.after;
  cur.gaps = cur.gaps.filter((g) => g.index !== slot.index);
  if (byPair) {
    cur.pairs = cur.pairs.filter((p) => p.pair !== key);
    if (value !== 0) cur.pairs.push({ pair: key, value });
  } else if (value !== pairValue(cur, slot)) {
    cur.gaps.push({ index: slot.index, value });
    cur.gaps.sort((a, b) => a.index - b.index);
  }
  return compactKerning(cur);
}

/** Cuántos ajustes manuales hay (pares más huecos). */
export function kerningCount(k: TextKerning | undefined): number {
  return (k?.pairs.length ?? 0) + (k?.gaps.length ?? 0);
}
