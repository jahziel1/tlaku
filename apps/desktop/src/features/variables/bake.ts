import type { DesignObject, Document } from '@/api/types';
import { isTextObject } from '@/features/text/signature';
import { resolveTemplate, type Issue, type VarContext } from './resolve';
import { escapeLiteral } from './syntax';
import { hasObjectVariables, isVariableCode, isVariableImage, objectTemplates } from './varObjects';

/**
 * «Hornear» (mejora 14): convertir los textos variables en texto fijo con los valores de la fila actual
 * (serie, fecha, columnas del CSV). El texto, la ruta de una imagen variable o el contenido de un código
 * quedan escritos tal cual. Un objeto cuya plantilla no se puede resolver (columna que no existe, se acabó el
 * CSV) no se toca y se avisa. Es puro: la interfaz lo usa con `applyDocChange` y sale un solo paso de deshacer.
 */

export interface BakeResult {
  doc: Document;
  /** Objetos que quedaron en texto fijo. */
  baked: string[];
  /** Objetos que no se pudieron resolver y se dejaron como estaban. */
  skipped: { id: string; issues: Issue[] }[];
}

function withTemplate(o: DesignObject, template: string): DesignObject {
  if (isTextObject(o)) return { ...o, kind: { ...o.kind, text: template } };
  if (isVariableImage(o)) return { ...o, kind: { ...o.kind, variable: { ...o.kind.variable, source: template } } };
  if (isVariableCode(o)) return { ...o, kind: { ...o.kind, code: { ...o.kind.code, data: template } } };
  return o;
}

/** Objetos con variables que se hornearían: los elegidos entre `ids` o, sin `ids`, todos. */
export function bakeTargets(doc: Pick<Document, 'objects'>, ids: readonly string[] | null): DesignObject[] {
  const wanted = ids && ids.length > 0 ? new Set(ids) : null;
  return doc.objects.filter((o) => hasObjectVariables(o) && (wanted === null || wanted.has(o.id)));
}

export function bakeObjects(doc: Document, ids: readonly string[] | null, ctx: VarContext): BakeResult {
  const baked: string[] = [];
  const skipped: BakeResult['skipped'] = [];
  const fixed = new Map<string, string>();
  for (const o of bakeTargets(doc, ids)) {
    const r = resolveTemplate(objectTemplates(o)[0] ?? '', ctx);
    if (r.issues.length > 0) {
      skipped.push({ id: o.id, issues: r.issues });
      continue;
    }
    // Las llaves que salgan del dato se escapan: así el texto fijo no se confunde con una plantilla.
    fixed.set(o.id, escapeLiteral(r.text));
    baked.push(o.id);
  }
  if (fixed.size === 0) return { doc, baked, skipped };
  return { doc: { ...doc, objects: doc.objects.map((o) => (fixed.has(o.id) ? withTemplate(o, fixed.get(o.id)!) : o)) }, baked, skipped };
}
