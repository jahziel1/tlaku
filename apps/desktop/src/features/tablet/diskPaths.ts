import type { DesignObject, Document } from '@/api/types';
import { BridgeFault } from '@/features/mcpLive/handlers';

/**
 * Rutas del disco en un documento: lo que la tablet **no ve ni escribe** (`docs/diseno-tablet-t2.md`,
 * sección 8). El servidor (`design_remote/docsync.rs`) las quita al mandar el documento a la tablet y
 * rechaza uno que llegue con alguna; aquí, en la ventana de la computadora, se devuelven las que el
 * documento ya tenía antes de aplicar el cambio de la tablet, para que editar no las borre.
 *
 * Los campos de ruta son: `source_path` de las imágenes, la plantilla `variable.source` de las
 * imágenes variables, y las fuentes de datos (`variable_text.csv_path` y `sources[].path`).
 */

/** Un objeto imagen del documento actual, por id. */
function imageById(current: Document): Map<string, Extract<DesignObject['kind'], { type: 'image' }>> {
  const out = new Map<string, Extract<DesignObject['kind'], { type: 'image' }>>();
  for (const o of current.objects) if (o.kind.type === 'image') out.set(o.id, o.kind);
  return out;
}

/**
 * Devuelve al documento que mandó la tablet las rutas que tenía el actual (por id de objeto y por
 * nombre de fuente de datos). Lanza `invalid` si la tablet trae una imagen que el documento no tenía:
 * una imagen sin archivo no se puede cortar, y la tablet no puede enlazar archivos del disco (para
 * traer un dibujo de una foto, que use el calco).
 */
export function restoreDiskPaths(current: Document, incoming: Document): Document {
  const known = imageById(current);
  const objects = incoming.objects.map((o): DesignObject => {
    if (o.kind.type !== 'image') return o;
    const before = known.get(o.id);
    if (!before) {
      throw new BridgeFault(
        'invalid',
        `The tablet cannot add images (object "${o.id}"): linking a file is done from the computer. Use trace to bring a drawing in.`,
      );
    }
    const kind = { ...o.kind, source_path: before.source_path };
    if (kind.variable) kind.variable = { ...kind.variable, source: before.variable?.source ?? '' };
    return { ...o, kind };
  });
  const vt = incoming.variable_text;
  if (!vt) return { ...incoming, objects };
  const paths = new Map((current.variable_text?.sources ?? []).map((s) => [s.name, s.path]));
  const sources = vt.sources.map((s) => ({ ...s, path: paths.get(s.name) ?? '' }));
  return {
    ...incoming,
    objects,
    // `csv_path` repite la ruta de la fuente principal (ver `VariableText::normalize`).
    variable_text: { ...vt, csv_path: sources.length > 0 ? sources[0]!.path || null : null, sources },
  };
}

/** Igualdad profunda de datos JSON (sin importar el orden de las claves; una clave `undefined` es una clave ausente). */
export function jsonEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a)) {
    const other = b as unknown[];
    return a.length === other.length && a.every((x, i) => jsonEqual(x, other[i]));
  }
  const left = a as Record<string, unknown>;
  const right = b as Record<string, unknown>;
  const keys = new Set([...Object.keys(left), ...Object.keys(right)]);
  for (const k of keys) if (!jsonEqual(left[k], right[k])) return false;
  return true;
}
