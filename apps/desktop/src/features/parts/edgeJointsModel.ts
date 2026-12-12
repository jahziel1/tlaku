import type { DesignObject, Document, EdgeJointArgs, EdgeRef } from '@/api/types';
import type { EdgeJointParams } from '@/bindings/EdgeJointParams';
import type { EdgeRole } from '@/bindings/EdgeRole';
import { edgeChoices, LENGTH_TOLERANCE_MM, type EdgeChoice } from '@/lib/edges';

/** Las aristas de `object` que pueden recibir la contraparte de una arista de `length` mm (excluye la propia). */
export function matingChoices(object: DesignObject, length: number, self: { object: string; key: string } | null): EdgeChoice[] {
  return edgeChoices(object).filter((e) => Math.abs(e.length - length) <= LENGTH_TOLERANCE_MM && !(self && self.object === object.id && self.key === e.key));
}

/** Lo que el diálogo tiene elegido, ya resuelto contra los objetos del documento. */
export interface EdgeSelection {
  /** Objetos que se pueden elegir (los de la selección con aristas usables). */
  candidates: DesignObject[];
  a: { object: DesignObject; choices: EdgeChoice[]; edge: EdgeChoice | null };
  /** `null` si la contraparte está apagada o no hay otra arista de la misma longitud. */
  b: { object: DesignObject; choices: EdgeChoice[]; edge: EdgeChoice } | null;
  /** Objetos con alguna arista de la misma longitud que la de A (donde puede ir la contraparte). */
  bCandidates: DesignObject[];
}

interface Picks {
  objectIds: readonly string[];
  aObject: string | null;
  aKey: string | null;
  withB: boolean;
  bObject: string | null;
  bKey: string | null;
}

/**
 * Resuelve las elecciones: si el objeto o la arista guardados ya no valen (se borró, cambió), toma el primero
 * disponible. B busca primero otro objeto de la selección con una arista de la misma longitud.
 */
export function resolveSelection(doc: Document, p: Picks): EdgeSelection | null {
  const wanted = new Set(p.objectIds);
  const candidates = doc.objects.filter((o) => wanted.has(o.id) && edgeChoices(o).length > 0);
  const aObject = candidates.find((o) => o.id === p.aObject) ?? candidates[0];
  if (!aObject) return null;
  const aChoices = edgeChoices(aObject);
  const aEdge = aChoices.find((e) => e.key === p.aKey) ?? aChoices[0] ?? null;
  const out: EdgeSelection = { candidates, a: { object: aObject, choices: aChoices, edge: aEdge }, b: null, bCandidates: [] };
  if (!aEdge) return out;
  const self = { object: aObject.id, key: aEdge.key };
  const withMatches = candidates.filter((o) => matingChoices(o, aEdge.length, self).length > 0);
  out.bCandidates = withMatches;
  if (!p.withB) return out;
  const bObject = withMatches.find((o) => o.id === p.bObject) ?? withMatches.find((o) => o.id !== aObject.id) ?? withMatches[0];
  if (!bObject) return out;
  const choices = matingChoices(bObject, aEdge.length, self);
  const edge = choices.find((e) => e.key === p.bKey) ?? choices[0];
  if (edge) out.b = { object: bObject, choices, edge };
  return out;
}

const ref = (object: DesignObject, e: EdgeChoice): EdgeRef => ({ object: object.id, subpath: e.subpath, edge: e.edge });

/** Argumentos de `apply_edge_joint` para lo elegido; `null` si no hay arista. */
export function edgeJointArgs(sel: EdgeSelection, role: EdgeRole, params: EdgeJointParams): EdgeJointArgs | null {
  if (!sel.a.edge) return null;
  const objects = [sel.a.object, ...(sel.b && sel.b.object.id !== sel.a.object.id ? [sel.b.object] : [])];
  return { objects, a: ref(sel.a.object, sel.a.edge), b: sel.b ? ref(sel.b.object, sel.b.edge) : null, role, params };
}

/** El documento con los objetos que cambiaron en su lugar (mismo id); los demás quedan igual. */
export function replaceObjects(doc: Document, changed: readonly DesignObject[]): Document {
  const byId = new Map(changed.map((o) => [o.id, o]));
  return { ...doc, objects: doc.objects.map((o) => byId.get(o.id) ?? o) };
}
