import { roundedRectBez } from '@/lib/bezpath';
import { translation } from '@/lib/geometry';
import type { LaserApi } from '../api';
import type { DesignObject, ScriptFailure, ScriptMineInfo, ScriptValue } from '../types';
import { declaredParams, resolveValues } from './scriptDecl';

type Lag = <T>(value: () => T) => Promise<T>;

/** Lo que el motor de scripts simulado vio (para las pruebas). */
export interface MockScript {
  inspects: number;
  runs: number;
  /** Los valores (ya validados y acotados) de la última corrida. */
  lastValues: Record<string, ScriptValue> | null;
  /** La cama que recibió la última corrida (`tlaku.doc.bed_mm`), o `null`. */
  lastBed: [number, number] | null;
  /** «Mis scripts» simulado: nombre saneado a código. */
  mine: Map<string, { source: string; saved_at_ms: number }>;
}

const MINE_RESERVED = new Set(['con', 'prn', 'aux', 'nul', ...Array.from({ length: 9 }, (_, i) => `com${i + 1}`), ...Array.from({ length: 9 }, (_, i) => `lpt${i + 1}`)]);

/** Mismo saneado que `script/mine.rs`: sin rutas ni caracteres reservados, sin puntos de los bordes, 80 caracteres como máximo. */
export function sanitizeMineName(raw: string): string | null {
  let name = raw.trim().replace(/\.tlakuscript$/i, '');
  // eslint-disable-next-line no-control-regex
  name = name.replace(/[\u0000-\u001f\u007f/\\:*?"<>|]/g, '_');
  name = name.replace(/^[.\s]+|[.\s]+$/g, '').slice(0, 80).replace(/^[.\s]+|[.\s]+$/g, '');
  if (name === '') return null;
  return MINE_RESERVED.has(name.split('.')[0]!.toLowerCase()) ? `_${name}` : name;
}

/** Tope del código de «Mis scripts» (el del motor). */
export const MINE_MAX_BYTES = 64 * 1024;

const fail = (message: string, line: number | null = null): { status: 'error'; error: ScriptFailure } => ({
  status: 'error',
  error: { message, line, column: line === null ? null : 1 },
});

/** Número de línea (desde 1) del primer texto que cumple `re`, o `null`. */
function lineOf(source: string, re: RegExp): number | null {
  const at = source.search(re);
  return at < 0 ? null : source.slice(0, at).split('\n').length;
}

function declared(source: string) {
  if (!/tlaku\.script\s*\(/.test(source)) return null;
  const pick = (key: string) => new RegExp(`\\b${key}\\s*:\\s*(['"\`])(.*?)\\1`).exec(source)?.[2];
  const name = pick('name') ?? 'Script';
  const description = pick('description') ?? '';
  const name_en = pick('name_en');
  const description_en = pick('description_en');
  return { name, description, ...(name_en && { name_en }), ...(description_en && { description_en }), params: declaredParams(source) };
}

/**
 * Motor de scripts simulado (modo mock): **no ejecuta JavaScript**. Lee el nombre, la descripción y los `params`
 * (`scriptDecl.ts`, un lector aproximado de literales) con expresiones regulares y, por cada `tlaku.ops.addShape(` / `addText(` del texto, agrega un rectángulo
 * al documento; un `while (true)` da el error de tiempo y un `throw` o `nope(` uno de ejecución, con su
 * línea. Sirve para ver el diálogo y la vista previa sin Tauri; el comportamiento real está en Rust.
 */
export function mockScript(lag: Lag): Pick<LaserApi, 'scriptInspect' | 'scriptRun' | 'scriptMineList' | 'scriptMineLoad' | 'scriptMineSave' | 'scriptMineDelete'> & { script: MockScript } {
  const script: MockScript = { inspects: 0, runs: 0, lastValues: null, lastBed: null, mine: new Map() };
  const info = (name: string): ScriptMineInfo => {
    const e = script.mine.get(name)!;
    return { name, saved_at_ms: e.saved_at_ms, size_bytes: new TextEncoder().encode(e.source).length };
  };
  return {
    script,
    scriptMineList: () => lag(() => [...script.mine.keys()].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase())).map(info)),
    scriptMineLoad: ({ name }) =>
      lag(() => {
        const key = sanitizeMineName(name);
        const e = key === null ? undefined : script.mine.get(key);
        if (!e) throw new Error(`No existe el script «${name}» en «Mis scripts».`);
        return e.source;
      }),
    scriptMineSave: ({ name, source }) =>
      lag(() => {
        const key = sanitizeMineName(name);
        if (key === null) throw new Error('Escribe un nombre para el script.');
        if (new TextEncoder().encode(source).length > MINE_MAX_BYTES) throw new Error('El código del script pesa más de 64 KiB: no cabe en «Mis scripts».');
        script.mine.set(key, { source, saved_at_ms: Date.now() });
        return info(key);
      }),
    scriptMineDelete: ({ name }) =>
      lag(() => {
        const key = sanitizeMineName(name);
        if (key !== null) script.mine.delete(key);
      }),
    scriptInspect: ({ source }) =>
      lag(() => {
        script.inspects++;
        const meta = declared(source);
        if (!meta) return fail('El archivo no llama a tlaku.script({ ... }), así que no define ningún script.');
        return { status: 'ok' as const, meta: { api: 1, ...meta } };
      }),
    scriptRun: ({ source, document, selection, values, bed_mm }) =>
      lag(() => {
        script.runs++;
        script.lastBed = bed_mm ?? null;
        const meta = declared(source);
        if (!meta) return fail('El archivo no llama a tlaku.script({ ... }), así que no define ningún script.');
        const resolved = resolveValues(meta.params, values ?? {});
        if ('error' in resolved) return fail(resolved.error);
        script.lastValues = resolved.values;
        const loop = lineOf(source, /while\s*\(\s*true\s*\)/);
        if (loop !== null) return fail('El script tardó más de 2 s y se detuvo. Tu diseño no cambió.', loop);
        const thrown = lineOf(source, /\bthrow\b|\bnope\s*\(/);
        if (thrown !== null) return fail('ReferenceError: nope is not defined', thrown);
        const count = Math.min(1000, (source.match(/\bops\.(addShape|addText)\s*\(/g) ?? []).length);
        const layer = document.layers[0]?.color ?? '#ff0000';
        const taken = new Set(document.objects.map((o) => o.id));
        const added: DesignObject[] = [];
        for (let i = 0, n = 0; i < count; i++) {
          let id = `s_${++n}`;
          while (taken.has(id)) id = `s_${++n}`;
          taken.add(id);
          added.push({
            id,
            layer,
            transform: translation(10 + 30 * i, 10),
            kind: { type: 'vector', paths: [roundedRectBez(0, 0, 20, 12, 2)] },
            locked: false,
            hidden: false,
            group: null,
          } as DesignObject);
        }
        void selection;
        return {
          status: 'ok' as const,
          name: meta.name,
          document: { ...document, objects: [...document.objects, ...added] },
          summary: { created: added.length, changed: 0, deleted: 0, ops: count },
          notes: [],
          stats: { ms: 3, ops: count },
        };
      }),
  };
}
