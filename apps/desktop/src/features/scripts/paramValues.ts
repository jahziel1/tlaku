import type { ScriptMeta, ScriptParam, ScriptValue } from '@/api/types';
import type { Language } from '@/i18n';

/** Valores del formulario de un script: uno por parámetro declarado, por su clave. */
export type ScriptValues = Record<string, ScriptValue>;

/** El texto en el idioma de la interfaz: el inglés si el script lo trae y la interfaz está en inglés; si no, el original. */
export function localized(lang: Language, original: string, english?: string): string {
  return lang === 'en' && english ? english : original;
}

export const paramLabel = (p: ScriptParam, lang: Language): string => localized(lang, p.label, p.label_en);
export const scriptName = (m: Pick<ScriptMeta, 'name' | 'name_en'>, lang: Language): string => localized(lang, m.name, m.name_en);
export const scriptDescription = (m: Pick<ScriptMeta, 'description' | 'description_en'>, lang: Language): string => localized(lang, m.description, m.description_en);

/** Los valores por omisión que declaró el script. */
export function defaultValues(params: readonly ScriptParam[]): ScriptValues {
  return Object.fromEntries(params.map((p) => [p.key, p.type === 'list' ? [...p.default] : p.default]));
}

/** ¿`value` sirve para este parámetro (mismo tipo y, en una opción, una que exista)? */
export function fitsParam(p: ScriptParam, value: unknown): value is ScriptValue {
  switch (p.type) {
    case 'number':
    case 'integer':
      return typeof value === 'number' && Number.isFinite(value);
    case 'text':
    case 'layer':
      return typeof value === 'string';
    case 'bool':
      return typeof value === 'boolean';
    case 'list':
      return Array.isArray(value) && value.every((v) => typeof v === 'string');
    case 'choice':
      return typeof value === 'string' && p.options.some((o) => o.value === value);
  }
}

/**
 * Valores del formulario para una declaración: de cada parámetro, el valor que ya tenía la persona (`current`) o el
 * recordado de este script en la sesión (`remembered`) si todavía sirve; si no, el `default`. Un parámetro que
 * cambió de tipo vuelve a su valor por omisión.
 */
export function reconcileValues(params: readonly ScriptParam[], ...sources: (Partial<ScriptValues> | undefined)[]): ScriptValues {
  return Object.fromEntries(
    params.map((p) => {
      for (const from of sources) {
        const v = from?.[p.key];
        if (v !== undefined && fitsParam(p, v)) return [p.key, v];
      }
      return [p.key, p.type === 'list' ? [...p.default] : p.default];
    }),
  );
}

/** Acota un número a los límites declarados (igual que lo hace Rust al ejecutar; aquí solo para que el cuadro lo refleje). */
export function clampNumber(p: Extract<ScriptParam, { type: 'number' | 'integer' }>, n: number): number {
  const v = p.type === 'integer' ? Math.round(n) : n;
  const lo = p.min !== undefined ? Math.max(v, p.min) : v;
  return p.max !== undefined ? Math.min(lo, p.max) : lo;
}
