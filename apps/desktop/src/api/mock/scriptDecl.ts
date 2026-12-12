import type { ScriptChoiceOption, ScriptParam, ScriptValue } from '../types';

/**
 * Lectura **aproximada** de lo que declara un script, solo para el modo simulado (sin Tauri): no ejecuta JavaScript. Busca
 * el bloque `params: { ... }` y lo lee como un literal (objetos, arreglos, cadenas, números, true/false/null, comentarios y
 * comas finales). Si el bloque usa expresiones, los parámetros quedan vacíos. El comportamiento real (siete tipos,
 * validación y acotado) está en Rust (`crates/tlaku-script/src/params.rs`); `resolveValues` lo imita para ver el formulario.
 */

/** Hasta dónde llega el bloque `{...}` que empieza en `from` (respeta cadenas y comentarios); `-1` si no cierra. */
function blockEnd(src: string, from: number): number {
  let depth = 0;
  for (let i = from; i < src.length; i++) {
    const c = src[i]!;
    if (c === '"' || c === "'" || c === '`') {
      for (i++; i < src.length && src[i] !== c; i++) if (src[i] === '\\') i++;
    } else if (c === '/' && src[i + 1] === '/') {
      while (i < src.length && src[i] !== '\n') i++;
    } else if (c === '/' && src[i + 1] === '*') {
      i = src.indexOf('*/', i + 2);
      if (i < 0) return -1;
    } else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) return i;
  }
  return -1;
}

class Literal {
  private i = 0;
  constructor(private readonly s: string) {}

  private ws(): void {
    for (;;) {
      while (/\s/.test(this.s[this.i] ?? '')) this.i++;
      if (this.s[this.i] === '/' && this.s[this.i + 1] === '/') while (this.i < this.s.length && this.s[this.i] !== '\n') this.i++;
      else if (this.s[this.i] === '/' && this.s[this.i + 1] === '*') this.i = this.s.indexOf('*/', this.i + 2) + 2 || this.s.length;
      else return;
    }
  }

  private string(): string {
    const q = this.s[this.i++]!;
    let out = '';
    while (this.i < this.s.length && this.s[this.i] !== q) {
      let c = this.s[this.i++]!;
      if (c === '\\') {
        c = this.s[this.i++] ?? '';
        out += c === 'n' ? '\n' : c === 't' ? '\t' : c;
      } else out += c;
    }
    this.i++;
    return out;
  }

  value(): unknown {
    this.ws();
    const c = this.s[this.i];
    if (c === '{') {
      this.i++;
      const o: Record<string, unknown> = {};
      for (;;) {
        this.ws();
        if (this.s[this.i] === '}') {
          this.i++;
          return o;
        }
        let key: string;
        if (/['"`]/.test(this.s[this.i] ?? '')) key = this.string();
        else {
          const m = /^[\w$]+/.exec(this.s.slice(this.i));
          if (!m) throw new Error('clave');
          key = m[0];
          this.i += key.length;
        }
        this.ws();
        if (this.s[this.i++] !== ':') throw new Error(':');
        o[key] = this.value();
        this.ws();
        if (this.s[this.i] === ',') this.i++;
      }
    }
    if (c === '[') {
      this.i++;
      const a: unknown[] = [];
      for (;;) {
        this.ws();
        if (this.s[this.i] === ']') {
          this.i++;
          return a;
        }
        a.push(this.value());
        this.ws();
        if (this.s[this.i] === ',') this.i++;
      }
    }
    if (c === '"' || c === "'" || c === '`') return this.string();
    const word = /^-?(?:\d[\d_]*\.?\d*(?:[eE][+-]?\d+)?|\.\d+|[A-Za-z_$][\w$]*)/.exec(this.s.slice(this.i))?.[0];
    if (word === undefined) throw new Error('valor');
    this.i += word.length;
    if (word === 'true') return true;
    if (word === 'false') return false;
    if (word === 'null') return null;
    const n = Number(word.replaceAll('_', ''));
    if (Number.isNaN(n)) throw new Error('expresión');
    return n;
  }
}

const text = (v: unknown): string | undefined => (typeof v === 'string' && v.trim() !== '' ? v : undefined);
const num = (v: unknown): number | undefined => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);

function normalize(key: string, raw: unknown): ScriptParam | null {
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = raw as Record<string, unknown>;
  const base = { key, label: text(r.label) ?? key, ...(text(r.label_en) ? { label_en: text(r.label_en)! } : {}) };
  switch (r.type) {
    case 'number': {
      const { min, max, step } = { min: num(r.min), max: num(r.max), step: num(r.step) };
      const d = num(r.default) ?? Math.min(Math.max(0, min ?? 0), max ?? Infinity);
      return { ...base, type: 'number', default: d, ...(min !== undefined && { min }), ...(max !== undefined && { max }), ...(step !== undefined && { step }), ...(text(r.unit) && { unit: text(r.unit)! }) };
    }
    case 'integer': {
      const { min, max } = { min: num(r.min), max: num(r.max) };
      const d = Math.round(num(r.default) ?? Math.min(Math.max(0, min ?? 0), max ?? Infinity));
      return { ...base, type: 'integer', default: d, ...(min !== undefined && { min }), ...(max !== undefined && { max }) };
    }
    case 'text':
      return { ...base, type: 'text', default: typeof r.default === 'string' ? r.default : '', max_length: num(r.max_length) ?? 200 };
    case 'list':
      return { ...base, type: 'list', default: Array.isArray(r.default) ? r.default.filter((x): x is string => typeof x === 'string') : [], max_items: num(r.max_items) ?? 100, max_length: num(r.max_length) ?? 200 };
    case 'bool':
      return { ...base, type: 'bool', default: r.default === true };
    case 'choice': {
      const options: ScriptChoiceOption[] = (Array.isArray(r.options) ? r.options : []).flatMap((o: unknown) => {
        const v = o as Record<string, unknown> | null;
        const value = text(v?.value);
        return value ? [{ value, label: text(v?.label) ?? value, ...(text(v?.label_en) && { label_en: text(v?.label_en)! }) }] : [];
      });
      if (options.length === 0) return null;
      const d = typeof r.default === 'string' && options.some((o) => o.value === r.default) ? r.default : options[0]!.value;
      return { ...base, type: 'choice', default: d, options };
    }
    case 'layer':
      return text(r.default) ? { ...base, type: 'layer', default: text(r.default)!.trim() } : null;
    default:
      return null;
  }
}

/** Los parámetros declarados en `source` (hasta 24), en orden. */
export function declaredParams(source: string): ScriptParam[] {
  const at = source.search(/\bparams\s*:\s*\{/);
  if (at < 0) return [];
  const open = source.indexOf('{', at);
  const close = blockEnd(source, open);
  if (close < 0) return [];
  try {
    const raw = new Literal(source.slice(open, close + 1)).value() as Record<string, unknown>;
    return Object.entries(raw)
      .slice(0, 24)
      .flatMap(([k, v]) => {
        const p = normalize(k, v);
        return p ? [p] : [];
      });
  } catch {
    return [];
  }
}

const truncate = (s: string, max: number): string => Array.from(s).slice(0, max).join('');

/** Valida y acota los valores del formulario contra la declaración, como lo hace Rust (`params::resolve_values`). */
export function resolveValues(params: readonly ScriptParam[], given: Record<string, unknown>): { values: Record<string, ScriptValue> } | { error: string } {
  const values: Record<string, ScriptValue> = {};
  for (const p of params) {
    const v = given[p.key];
    if (v === undefined || v === null) {
      values[p.key] = p.type === 'list' ? [...p.default] : p.default;
      continue;
    }
    const bad = (what: string) => ({ error: `Parameter \`${p.key}\`: expected ${what}.` });
    switch (p.type) {
      case 'number':
      case 'integer': {
        if (typeof v !== 'number' || !Number.isFinite(v)) return bad(p.type === 'integer' ? 'a whole number' : 'a finite number');
        const n = p.type === 'integer' ? Math.round(v) : v;
        values[p.key] = Math.min(Math.max(n, p.min ?? -Infinity), p.max ?? Infinity);
        break;
      }
      case 'text':
        if (typeof v !== 'string') return bad('a text');
        values[p.key] = truncate(v, p.max_length);
        break;
      case 'list': {
        const items = typeof v === 'string' ? v.split(/\r?\n/) : Array.isArray(v) && v.every((x) => typeof x === 'string') ? (v as string[]) : null;
        if (!items) return bad('a list of texts');
        values[p.key] = items
          .map((s) => s.trim())
          .filter((s) => s !== '')
          .map((s) => truncate(s, p.max_length))
          .slice(0, p.max_items);
        break;
      }
      case 'bool':
        if (typeof v !== 'boolean') return bad('true or false');
        values[p.key] = v;
        break;
      case 'choice':
        if (typeof v !== 'string' || !p.options.some((o) => o.value === v)) return { error: `Parameter \`${p.key}\`: \`${String(v)}\` is not one of the options (${p.options.map((o) => o.value).join(', ')}).` };
        values[p.key] = v;
        break;
      case 'layer':
        if (typeof v !== 'string') return bad('a layer name');
        values[p.key] = truncate(v.trim(), 100) || p.default;
        break;
    }
  }
  return { values };
}
