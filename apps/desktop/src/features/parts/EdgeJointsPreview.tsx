import type { DesignObject, Point } from '@/api/types';
import { t } from '@/i18n';
import { objectPolylines, pointsBounds } from '@/lib/geometry';

const d = (points: readonly Point[], closed: boolean) =>
  points.map(([x, y], i) => `${i === 0 ? 'M' : 'L'}${x.toFixed(3)} ${y.toFixed(3)}`).join('') + (closed ? 'Z' : '');

/**
 * Dibujo SVG de los objetos (Y hacia arriba, como en el documento) con las aristas elegidas resaltadas.
 * `marks` son los segmentos de las aristas elegidas en el objeto original: con la unión ya calculada se
 * dibujan sutiles, para ver dónde estaba cada arista.
 */
export function EdgeJointsPreview({ objects, marks, done }: { objects: readonly DesignObject[]; marks: readonly [Point, Point][]; done: boolean }) {
  const shapes = objects.map((o) => ({ id: o.id, paths: objectPolylines(o) }));
  const all = [...shapes.flatMap((s) => s.paths.flatMap((p) => p.points)), ...marks.flat()];
  const box = pointsBounds(all);
  if (!box) return null;
  const pad = Math.max(2, 0.04 * Math.max(box[1][0] - box[0][0], box[1][1] - box[0][1]));
  const w = box[1][0] - box[0][0] + 2 * pad;
  const h = box[1][1] - box[0][1] + 2 * pad;
  return (
    <svg
      className="parts__svg"
      role="img"
      aria-label={t('parts.edgeJoint.preview.alt')}
      viewBox={`${box[0][0] - pad} ${-(box[1][1] + pad)} ${w} ${h}`}
      preserveAspectRatio="xMidYMid meet"
      data-testid="edge-joint-preview"
      data-done={done ? '' : undefined}
    >
      <g transform="scale(1 -1)" fill="none" strokeLinejoin="round" strokeLinecap="round">
        {shapes.map((s) => (
          <g key={s.id} data-object={s.id}>
            {s.paths.map((p, i) => (
              <path key={i} d={d(p.points, p.closed)} stroke="var(--text)" strokeWidth={1.4} vectorEffect="non-scaling-stroke" />
            ))}
          </g>
        ))}
        {marks.map(([a, b], i) => (
          <path
            key={`m${i}`}
            data-edge-mark=""
            d={d([a, b], false)}
            stroke="var(--accent)"
            strokeWidth={done ? 1 : 3}
            strokeDasharray={done ? '3 3' : undefined}
            vectorEffect="non-scaling-stroke"
          />
        ))}
      </g>
    </svg>
  );
}
