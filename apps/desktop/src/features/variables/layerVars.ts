import type { DesignObject, Document, LayerSettings, LayerVariable, VariableText } from '@/api/types';
import { FIELD_SPECS, formatNumber, parseDecimal } from '@/features/layers/fields';
import { t } from '@/i18n';
import { rowNumberOf, resolveTemplate, type Issue, type VarContext } from './resolve';
import { shiftTemplate, variablesOf } from './syntax';
import { objectTemplates } from './varObjects';

/**
 * Variables de ajuste de capa (mejora 14): la potencia y la velocidad de una capa pueden salir de una
 * columna del CSV (`{csv:Potencia}`). Un valor que no es un número, una celda vacía o un valor fuera del
 * rango que la app acepta a mano (potencia 0 a 100 %, velocidad 1 a 60 000 mm/min) NO se recorta: bloquea
 * el envío y dice la fila.
 *
 * Con varias filas en el mismo trabajo («Una copia por fila») cada copia lleva su propia potencia y
 * velocidad: al resolver, la capa se parte en una capa derivada por cada valor distinto (la copia 1 se
 * queda con la capa original) y los objetos de cada copia pasan a la capa que les toca, solo en el
 * trabajo resuelto; el documento del usuario no se toca. Filas con el mismo valor comparten capa. Si los
 * valores de una capa cambian entre copias y alguno de sus objetos no tiene copia conocida, se bloquea.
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

/** Desplazamiento de fila que piden las propias variables de un objeto (`{csv:X@2}` = 2); `null` si no usa filas. */
export function ownRowOffset(o: DesignObject): number | null {
  let found: number | null = null;
  for (const template of objectTemplates(o)) {
    for (const v of variablesOf(template)) {
      if (v.name === 'csv' || v.name === 'row') found = Math.max(found ?? 0, v.offset);
    }
  }
  return found;
}

/** Marcas de copia del documento (id del objeto a desplazamiento de fila). */
export function copyMarksOf(doc: Pick<Document, 'variable_text'>): Map<string, number> {
  return new Map((doc.variable_text?.copy_marks ?? []).map((m) => [m.id, m.row]));
}

/**
 * A qué copia de «Una copia por fila» pertenece un objeto (0 = la primera): la que dicen sus propias
 * variables de fila y, si no tiene, su marca de copia. Sin ninguna de las dos la copia es indeterminada:
 * aquí cuenta como la primera, pero `resolveLayers` bloquea si de eso depende la potencia o la velocidad.
 */
export function copyOffsetOf(o: DesignObject, marks: ReadonlyMap<string, number>): number {
  return ownRowOffset(o) ?? marks.get(o.id) ?? 0;
}

/** La copia más lejana de un documento con ajustes de capa desde el CSV (0 si no hay copias). */
export function maxCopyOffset(doc: Pick<Document, 'objects' | 'variable_text'>): number {
  const marks = copyMarksOf(doc);
  return doc.objects.reduce((m, o) => Math.max(m, copyOffsetOf(o, marks)), 0);
}

/** Capas del trabajo resuelto y a qué capa pasa cada objeto que cambia de capa (id a color). */
export interface LayerPlan {
  layers: LayerSettings[];
  relayer: Map<string, string>;
}

const hex2 = (n: number): string => n.toString(16).padStart(2, '0');

/** Un color `#rrggbb` casi igual a `base` que ninguna capa ni objeto usa todavía. */
function freshColor(base: string, taken: Set<string>): string {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(base.trim());
  const [r, g, b] = m ? [parseInt(m[1]!, 16), parseInt(m[2]!, 16), parseInt(m[3]!, 16)] : [128, 128, 128];
  for (let i = 1; i < 0x10000; i++) {
    const c = `#${hex2(r)}${hex2((g + (i >> 8)) & 255)}${hex2((b + i) & 255)}`;
    if (!taken.has(c)) return c;
  }
  return base;
}

/** Nombre de una capa derivada: el de la original con sus valores. */
function derivedName(layer: LayerSettings, values: Partial<Pick<LayerSettings, 'power' | 'speed'>>): string {
  const parts: string[] = [];
  if (values.power !== undefined) parts.push(`${formatNumber(values.power, FIELD_SPECS.power.decimals)} ${FIELD_SPECS.power.unit}`);
  if (values.speed !== undefined) parts.push(`${formatNumber(values.speed, FIELD_SPECS.speed.decimals)} ${FIELD_SPECS.speed.unit}`);
  return `${layer.name} (${parts.join(', ')})`;
}

/**
 * Las capas con sus valores de la fila de ahora. Cada copia que tiene objetos en la capa lleva su valor; una capa cuyas copias no valen lo
 * mismo se parte en una capa derivada por valor distinto (junto a la original, con todos sus demás
 * ajustes, y con su posición forzada seguida para que salgan juntas y en el orden de las copias).
 * Los problemas se suman a `problems`; devuelve `null` si ninguna capa cambia.
 */
export function resolveLayers(doc: Document, ctx: VarContext, problems: Issue[]): LayerPlan | null {
  const active = activeLayerVars(doc);
  if (active.length === 0) return null;
  const marks = copyMarksOf(doc);
  const copyOf = new Map<string, number>(doc.objects.map((o) => [o.id, copyOffsetOf(o, marks)]));
  const taken = new Set<string>([...doc.layers.map((l) => l.color.toLowerCase()), ...doc.objects.map((o) => o.layer.toLowerCase())]);

  type Group = { copies: number[]; values: Partial<Pick<LayerSettings, 'power' | 'speed'>> };
  const groupsOf = new Map<string, Group[]>(); // color de la capa original (minúsculas) a sus grupos
  for (const { layer, vars } of active) {
    // Copias que tienen objetos en la capa (y siempre la primera: la capa original).
    const copies = [...new Set([0, ...doc.objects.filter((o) => sameColor(o.layer, layer.color)).map((o) => copyOf.get(o.id)!)])].sort((a, b) => a - b);
    const perCopy = new Map<number, Partial<Pick<LayerSettings, 'power' | 'speed'>>>(copies.map((k) => [k, {}]));
    for (const field of LAYER_FIELDS) {
      const template = vars[field];
      if (template.trim() === '') continue;
      const values = new Map<number, number>();
      let broken = false;
      for (const k of copies) {
        const r = evalLayerField(template, field, layer, ctx, k);
        if ('issue' in r) {
          problems.push(r.issue);
          broken = true;
          break;
        }
        values.set(k, r.value);
      }
      if (broken) continue;
      for (const [k, v] of values) perCopy.get(k)![field] = v;
    }
    const groups: Group[] = [];
    for (const k of copies) {
      const values = perCopy.get(k)!;
      const key = `${values.power ?? ''}|${values.speed ?? ''}`;
      const same = groups.find((g) => `${g.values.power ?? ''}|${g.values.speed ?? ''}` === key);
      if (same) same.copies.push(k);
      else groups.push({ copies: [k], values });
    }
    // Con valores distintos entre copias, un objeto sin copia conocida (sin `@N` ni marca) podría
    // grabarse con la potencia de otra fila: no se adivina, se bloquea.
    const unknown = doc.objects.filter((o) => sameColor(o.layer, layer.color) && ownRowOffset(o) === null && !marks.has(o.id)).length;
    if (groups.length > 1 && unknown > 0) {
      problems.push({ code: 'layerAmbiguous', raw: '', detail: '', row: rowNumberOf(ctx, 0), params: { layer: layer.name, count: unknown } });
      continue;
    }
    groupsOf.set(layer.color.toLowerCase(), groups);
  }

  // Sin cambios: ninguna capa con valores (todas rotas o vacías).
  const changed = [...groupsOf.values()].some((gs) => gs.some((g) => g.values.power !== undefined || g.values.speed !== undefined));
  if (!changed) return null;

  // Capas derivadas de cada original (la primera copia se queda con la original).
  const derived = new Map<string, { color: string; group: Group }[]>();
  for (const [color, groups] of groupsOf) {
    const base = doc.layers.find((l) => sameColor(l.color, color))!;
    derived.set(
      color,
      groups.slice(1).map((group) => {
        const c = freshColor(base.color, taken);
        taken.add(c);
        return { color: c, group };
      }),
    );
  }

  // Posiciones forzadas: una capa partida ocupa posiciones seguidas y las demás se corren.
  const extra = (l: LayerSettings): number => derived.get(l.color.toLowerCase())?.length ?? 0;
  const shift = (o: number): number => o + doc.layers.reduce((n, l) => (l.order !== null && l.order < o ? n + extra(l) : n), 0);

  const layers: LayerSettings[] = [];
  for (const l of doc.layers) {
    const key = l.color.toLowerCase();
    const first = groupsOf.get(key)?.[0];
    layers.push({ ...l, ...first?.values, ...(l.order !== null ? { order: shift(l.order) } : {}) });
    (derived.get(key) ?? []).forEach(({ color, group }, j) => {
      layers.push({ ...l, ...group.values, color, name: derivedName(l, group.values), ...(l.order !== null ? { order: shift(l.order) + j + 1 } : {}) });
    });
  }

  const relayer = new Map<string, string>();
  for (const o of doc.objects) {
    const key = o.layer.toLowerCase();
    const k = copyOf.get(o.id)!;
    const target = (derived.get(key) ?? []).find((d) => d.group.copies.includes(k));
    if (target) relayer.set(o.id, target.color);
  }
  return { layers, relayer };
}

/** Cambia (o crea) la entrada de una capa; si queda vacía se quita. */
export function withLayerVar(vars: readonly LayerVariable[], color: string, patch: Partial<Pick<LayerVariable, 'power' | 'speed'>>): LayerVariable[] {
  const cur = vars.find((v) => sameColor(v.color, color)) ?? { color, power: '', speed: '' };
  const next = { ...cur, ...patch };
  const rest = vars.filter((v) => !sameColor(v.color, color));
  return next.power.trim() === '' && next.speed.trim() === '' ? rest : [...rest, next];
}
