import type { DesignObject, Document, LayerVariable, VariableText } from '@/api/types';
import { isTextObject } from '@/features/text/signature';
import { variableTextOf } from './defaults';
import { resolveTemplate, type VarContext } from './resolve';
import { hasObjectVariables, isVariableCode, isVariableImage, objectTemplates } from './varObjects';

/**
 * Buscar y reemplazar en bloque (mejora 14) en las plantillas de los textos variables del diseño: el texto
 * de los textos con variables, la ruta de las imágenes variables y el contenido de los códigos variables, más
 * las plantillas de potencia y velocidad de las capas. Por ejemplo cambiar `{csv:Nombre}` por `{csv:Cliente}` en
 * todos, o un trozo fijo por otro. Es puro: la vista previa y la aplicación usan la misma cuenta.
 */

export interface ReplaceOptions {
  find: string;
  replace: string;
  /** Distinguir mayúsculas de minúsculas. */
  matchCase: boolean;
}

/** Un lugar que cambia: un objeto del diseño o el campo de una capa. */
export interface ReplaceChange {
  target: { kind: 'object'; id: string } | { kind: 'layer'; color: string; field: 'power' | 'speed' };
  before: string;
  after: string;
  /** Coincidencias dentro de esta plantilla. */
  count: number;
  /** Problemas que tendría el resultado al resolverse con la fila actual (columna que no existe, etc.). */
  issues: number;
}

export interface ReplacePlan {
  changes: ReplaceChange[];
  /** Coincidencias en total. */
  occurrences: number;
  /** Objetos del diseño que cambian. */
  objects: number;
  /** Campos de capa que cambian. */
  layers: number;
}

const escapeRegex = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

function matcher(opts: ReplaceOptions): RegExp | null {
  if (opts.find === '') return null;
  return new RegExp(escapeRegex(opts.find), opts.matchCase ? 'gu' : 'giu');
}

/** Reemplaza todas las coincidencias (literales; `$` en el reemplazo no significa nada) y cuenta cuántas hubo. */
export function replaceText(text: string, opts: ReplaceOptions): { text: string; count: number } {
  const re = matcher(opts);
  if (!re) return { text, count: 0 };
  let count = 0;
  const out = text.replace(re, () => {
    count++;
    return opts.replace;
  });
  return { text: out, count };
}

/** El mismo objeto con su (única) plantilla cambiada. */
function withTemplate(o: DesignObject, template: string): DesignObject {
  if (isTextObject(o)) return { ...o, kind: { ...o.kind, text: template } };
  if (isVariableImage(o)) return { ...o, kind: { ...o.kind, variable: { ...o.kind.variable, source: template } } };
  if (isVariableCode(o)) return { ...o, kind: { ...o.kind, code: { ...o.kind.code, data: template } } };
  return o;
}

const LAYER_FIELDS = ['power', 'speed'] as const;

/** Qué cambiaría: solo los objetos que ya llevan variables y los campos de capa con plantilla. */
export function planReplace(doc: Document, opts: ReplaceOptions, ctx: VarContext | null = null): ReplacePlan {
  const changes: ReplaceChange[] = [];
  const issuesOf = (tpl: string) => (ctx ? resolveTemplate(tpl, ctx).issues.length : 0);
  for (const o of doc.objects) {
    if (!hasObjectVariables(o)) continue;
    const before = objectTemplates(o)[0] ?? '';
    const r = replaceText(before, opts);
    if (r.count > 0 && r.text !== before) changes.push({ target: { kind: 'object', id: o.id }, before, after: r.text, count: r.count, issues: issuesOf(r.text) });
  }
  for (const lv of variableTextOf(doc).layer_vars) {
    for (const field of LAYER_FIELDS) {
      const before = lv[field];
      const r = replaceText(before, opts);
      if (r.count > 0 && r.text !== before) changes.push({ target: { kind: 'layer', color: lv.color, field }, before, after: r.text, count: r.count, issues: issuesOf(r.text) });
    }
  }
  return {
    changes,
    occurrences: changes.reduce((n, c) => n + c.count, 0),
    objects: changes.filter((c) => c.target.kind === 'object').length,
    layers: changes.filter((c) => c.target.kind === 'layer').length,
  };
}

/** El documento con el reemplazo aplicado (el mismo objeto si nada cambia). Se usa con `applyDocChange`: un solo paso de historial. */
export function replaceInDocument(doc: Document, opts: ReplaceOptions): Document {
  const plan = planReplace(doc, opts);
  if (plan.changes.length === 0) return doc;
  const byId = new Map<string, string>();
  const layerChanges = new Map<string, string>();
  for (const c of plan.changes) {
    if (c.target.kind === 'object') byId.set(c.target.id, c.after);
    else layerChanges.set(`${c.target.color}|${c.target.field}`, c.after);
  }
  const objects = doc.objects.map((o) => (byId.has(o.id) ? withTemplate(o, byId.get(o.id)!) : o));
  let variable_text: VariableText | undefined = doc.variable_text;
  if (layerChanges.size > 0) {
    const cur = variableTextOf(doc);
    const layer_vars: LayerVariable[] = cur.layer_vars.map((lv) => ({
      ...lv,
      power: layerChanges.get(`${lv.color}|power`) ?? lv.power,
      speed: layerChanges.get(`${lv.color}|speed`) ?? lv.speed,
    }));
    variable_text = { ...cur, layer_vars };
  }
  return { ...doc, objects, variable_text };
}
