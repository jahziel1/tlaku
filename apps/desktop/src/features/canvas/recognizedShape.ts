/**
 * La forma que el motor reconoció en un trazo a mano (`recognize_shape`): cómo se ve de vista previa, cómo
 * se ajusta su tamaño mientras sigue el dedo o el lápiz, y qué objeto del documento resulta al soltar.
 *
 * Círculo, elipse y rectángulo salen como formas con parámetros (`shape`, con campos editables en
 * «Propiedades de forma»), igual que las de las herramientas de rectángulo y elipse; la línea y el
 * polígono son caminos.
 */
import type { DesignObject, Point, RecognizedShape, ShapeKind } from '@/api/types';
import type { I18nKey } from '@/i18n';
import { polylineBez } from '@/lib/bezpath';
import { objectCurves } from '@/lib/geometry';
import { newShapeObject } from '@/lib/paramShape';
import { newVectorObject, polylinePaths } from './shapes';

const dist = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** Etiqueta del paso de historial: «Forma reconocida: <tipo>». */
export const RECOGNIZED_LABEL: Record<ShapeKind, I18nKey> = {
  line: 'canvas.freehand.recognized.line',
  circle: 'canvas.freehand.recognized.circle',
  ellipse: 'canvas.freehand.recognized.ellipse',
  rect: 'canvas.freehand.recognized.rect',
  polygon: 'canvas.freehand.recognized.polygon',
};

/** La forma con su tamaño multiplicado por `k` desde su centro (en línea no cambia nada: ahí se mueve un extremo). */
export function scaleShape(rec: RecognizedShape, k: number): RecognizedShape {
  if (rec.kind === 'line' || !(k > 0)) return rec;
  const [cx, cy] = rec.center;
  const grow = (p: Point): Point => [cx + (p[0] - cx) * k, cy + (p[1] - cy) * k];
  return { ...rec, rx: rec.rx * k, ry: rec.ry * k, vertices: rec.vertices.map(grow) };
}

/** Índice del extremo de la línea más cercano a `p` (el que seguirá al puntero). */
export function nearestEnd(rec: RecognizedShape, p: Point): number {
  const [a, b] = rec.vertices;
  if (!a || !b) return 0;
  return dist(p, a) <= dist(p, b) ? 0 : 1;
}

/** La línea con su extremo `end` desplazado `delta`. */
export function moveLineEnd(rec: RecognizedShape, end: number, delta: Point): RecognizedShape {
  if (rec.kind !== 'line') return rec;
  const vertices = rec.vertices.map((v, i): Point => (i === end ? [v[0] + delta[0], v[1] + delta[1]] : v));
  const [a, b] = vertices;
  return { ...rec, vertices, center: a && b ? [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2] : rec.center };
}

/** Radio mínimo, en mm, para que valga la pena crear la forma. */
const MIN_SIZE_MM = 0.05;

/** Objeto del documento para la forma, o `null` si quedó degenerada (sin tamaño). */
export function shapeObject(rec: RecognizedShape, id: string, layer: string): DesignObject | null {
  switch (rec.kind) {
    case 'circle':
    case 'ellipse': {
      const rx = rec.rx;
      const ry = rec.kind === 'circle' ? rec.rx : rec.ry;
      if (rx < MIN_SIZE_MM || ry < MIN_SIZE_MM) return null;
      const rot = rec.kind === 'circle' ? 0 : (rec.rotation_deg * Math.PI) / 180;
      return newShapeObject(id, layer, { type: 'ellipse', w: 2 * rx, h: 2 * ry }, rec.center, rot);
    }
    case 'rect': {
      if (rec.rx < MIN_SIZE_MM || rec.ry < MIN_SIZE_MM) return null;
      return newShapeObject(id, layer, { type: 'rect', w: 2 * rec.rx, h: 2 * rec.ry, radius: 0 }, rec.center, (rec.rotation_deg * Math.PI) / 180);
    }
    case 'line': {
      const paths = polylinePaths(rec.vertices, false);
      return paths ? newVectorObject(id, layer, paths) : null;
    }
    case 'polygon': {
      if (rec.vertices.length < 3) return null;
      return newVectorObject(id, layer, [polylineBez(rec.vertices, true)]);
    }
  }
}

/** Contornos de la vista previa (mm), o vacío si la forma quedó degenerada. */
export function previewPaths(rec: RecognizedShape): ReturnType<typeof objectCurves> {
  const obj = shapeObject(rec, 'preview', '#000000');
  return obj ? objectCurves(obj) : [];
}
