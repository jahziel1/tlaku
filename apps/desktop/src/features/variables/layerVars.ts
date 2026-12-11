import type { Document, LayerSettings, LayerVariable, VariableText } from '@/api/types';
import { FIELD_SPECS, formatNumber, parseDecimal } from '@/features/layers/fields';
import { t } from '@/i18n';
import { rowNumberOf, resolveTemplate, type Issue, type VarContext } from './resolve';
import { shiftTemplate } from './syntax';

/**
 * Variables de ajuste de capa (mejora 14): la potencia y la velocidad de una capa pueden salir de una
 * columna del CSV (`{csv:Potencia}`). Un valor que no es un número, una celda vacía o un valor fuera del
 * rango que la app acepta a mano (potencia 0 a 100 %, velocidad 1 a 60 000 mm/min) NO se recorta: bloquea
 * el envío y dice la fila. Un trabajo lleva un solo ajuste por capa; si cubre varias filas (copias por fila)
 * y el valor cambia entre ellas, el envío se bloquea (mandar de a una fila o igualar los valores).
 */

export type LayerField = 'power' | 'speed';
export const LAYER_FIELDS: readonly LayerField[] = ['power', 'speed'];

/** Misma capa: el color se compara sin mayúsculas. */
export const sameColor = (a: string, b: string): boolean => a.trim().toLowerCase() === b.trim().toLowerCase();

/** Lo que el documento dice de una capa (vacío si no lleva variables). */
export function layerVarOf(vt: Pick<VariableText, 'layer_vars'>, color: string): LayerVariable {
  return (vt.layer_vars ?? []).find((v) => sameColor(v.color, color)) ?? { color, power: '', speed: '' };
}

/** Las variables de capa con una plantilla escrita cuya capa existe en el documento. */
export function activeLayerVars(doc: Pick<Document, 'layers' | 'variable_text'>): { layer: LayerSettings; vars: LayerVariable }[] {
  const out: { layer: LayerSettings; vars: LayerVariable }[] = [];
  for (const v of doc.variable_text?.layer_vars ?? []) {
    if (v.power.trim() === '' && v.speed.trim() === '') continue;
    const layer = doc.layers.find((l) => sameColor(l.color, v.color));
    if (layer) out.push({ layer, vars: v });
  }
  return out;
}

/** ¿Alguna capa toma su potencia o velocidad del CSV? */
export function hasLayerVars(doc: Pick<Document, 'layers' | 'variable_text'>): boolean {
  return activeLayerVars(doc).length > 0;
}

/** Plantillas escritas de las variables de capa (para saber qué columnas se piden al leer el CSV). */
export function layerTemplates(doc: Pick<Document, 'layers' | 'variable_text'>): string[] {
  return activeLayerVars(doc).flatMap(({ vars }) => [vars.power, vars.speed].filter((x) => x.trim() !== ''));
}

const fieldLabel = (field: LayerField): string => t(field === 'power' ? 'variables.layers.fieldPower' : 'variables.layers.fieldSpeed');

/**
 * Valor de una plantilla de capa para el paso `offset` desde la fila actual, o el problema (con su fila y
 * la capa) si la celda está vacía, no es un número o cae fuera del rango.
 */
export function evalLayerField(
  template: string,
  field: LayerField,
  layer: Pick<LayerSettings, 'name' | 'min_power'>,
  ctx: VarContext,
  offset = 0,
): { value: number } | { issue: Issue } {
  const row = rowNumberOf(ctx, offset);
  const params = { layer: layer.name, field: fieldLabel(field) };
  const res = resolveTemplate(shiftTemplate(template, offset), ctx);
  if (res.issues.length > 0) {
    const first = res.issues[0]!;
    return { issue: { ...first, row: first.row ?? row } };
  }
  const text = res.text.trim();
  if (text === '') return { issue: { code: 'layerEmpty', raw: template, detail: '', row, params } };
  const n = parseDecimal(text);
  if (n === null) return { issue: { code: 'layerNotNumber', raw: template, detail: text, row, params: { ...params, value: text } } };
  const spec = FIELD_SPECS[field];
  if (n < spec.min || n > spec.max) {
    const range = { value: formatNumber(n, spec.decimals), min: formatNumber(spec.min, spec.decimals), max: formatNumber(spec.max, spec.decimals), unit: spec.unit };
    return { issue: { code: 'layerRange', raw: template, detail: text, row, params: { ...params, ...range } } };
  }
  if (field === 'power' && n < layer.min_power) {
    return { issue: { code: 'layerBelowMin', raw: template, detail: text, row, params: { ...params, value: formatNumber(n, 1), min: formatNumber(layer.min_power, 1) } } };
  }
  return { value: n };
}

/**
 * Las capas con sus valores de la fila de ahora. `span` = cuántas filas cubre el trabajo (copias por
 * fila); si el valor cambia entre ellas se anota `layerVaries`. Los problemas se suman a `problems`;
 * devuelve `null` si ninguna capa cambia.
 */
export function resolveLayers(doc: Document, ctx: VarContext, span: number, problems: Issue[]): LayerSettings[] | null {
  const active = activeLayerVars(doc);
  if (active.length === 0) return null;
  const changes = new Map<string, Partial<LayerSettings>>();
  for (const { layer, vars } of active) {
    for (const field of LAYER_FIELDS) {
      const template = vars[field];
      if (template.trim() === '') continue;
      const values: number[] = [];
      let broken = false;
      for (let k = 0; k < Math.max(1, span); k++) {
        const r = evalLayerField(template, field, layer, ctx, k);
        if ('issue' in r) {
          problems.push(r.issue);
          broken = true;
          break;
        }
        values.push(r.value);
      }
      if (broken) continue;
      if (values.some((v) => v !== values[0])) {
        problems.push({
          code: 'layerVaries',
          raw: template,
          detail: '',
          row: rowNumberOf(ctx, 0),
          params: { layer: layer.name, field: fieldLabel(field), count: values.length },
        });
        continue;
      }
      changes.set(layer.color, { ...changes.get(layer.color), [field]: values[0]! });
    }
  }
  if (changes.size === 0) return null;
  return doc.layers.map((l) => {
    const c = changes.get(l.color);
    return c ? { ...l, ...c } : l;
  });
}

/** Cambia (o crea) la entrada de una capa; si queda vacía se quita. */
export function withLayerVar(vars: readonly LayerVariable[], color: string, patch: Partial<Pick<LayerVariable, 'power' | 'speed'>>): LayerVariable[] {
  const cur = vars.find((v) => sameColor(v.color, color)) ?? { color, power: '', speed: '' };
  const next = { ...cur, ...patch };
  const rest = vars.filter((v) => !sameColor(v.color, color));
  return next.power.trim() === '' && next.speed.trim() === '' ? rest : [...rest, next];
}
