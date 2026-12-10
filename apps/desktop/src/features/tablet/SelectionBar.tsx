import { Copy, Crosshair, Magnet, RotateCw, Trash2 } from 'lucide-react';
import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import { useCommand } from '@/commands/useCommand';
import { selectionBox } from '@/features/canvas/selectionSummary';
import { useInteraction } from '@/features/canvas/interaction';
import { RULER_SIZE } from '@/features/canvas/Ruler';
import { t } from '@/i18n';
import { worldToScreen } from '@/lib/viewport';
import { useStore } from '@/store';
import { placeFloatingBar, type Box } from './floatingBar';

function Action({ id, icon, label, danger, pressed }: { id: string; icon: React.ReactNode; label?: string; danger?: boolean; pressed?: boolean }) {
  const cmd = useCommand(id);
  const text = label ?? cmd.label;
  return (
    <button
      type="button"
      className={`tablet-btn tablet-btn--icon${danger ? ' tablet-btn--danger' : ''}`}
      aria-label={text}
      title={cmd.enabled ? text : (cmd.tooltip ?? text)}
      aria-pressed={pressed}
      aria-disabled={!cmd.enabled || undefined}
      onClick={() => cmd.enabled && cmd.run()}
    >
      {icon}
    </button>
  );
}

/** Tamaño aproximado de la barra antes de medirla (6 botones de 44 px con huecos). */
const GUESS = { w: 300, h: 56 };

/**
 * Barra flotante junto a la selección con lo básico: duplicar, girar 90°, centrar en la cama, ajuste
 * magnético y borrar. Va debajo del objeto (o arriba, o al lado si no cabe) para no taparlo y se esconde
 * mientras se arrastra. Todo son comandos que ya existen en el registro.
 */
export function SelectionBar() {
  const ids = useStore((s) => s.selectedIds);
  const objects = useStore((s) => s.doc.objects);
  const tool = useStore((s) => s.activeTool);
  const view = useStore(useShallow((s) => ({ zoom: s.zoom, panX: s.panX, panY: s.panY })));
  const viewport = useStore((s) => s.viewport);
  const snap = useStore((s) => s.snapEnabled);
  const live = useInteraction((s) => s.live);
  const ref = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState(GUESS);
  const box = useMemo(() => selectionBox(objects, ids), [objects, ids]);
  const shown = box !== null && tool === 'select' && !live;

  // Se mide una vez a la vista (el ancho cambia con el idioma y con el ajuste de la pantalla).
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    if (w > 0 && h > 0 && (w !== size.w || h !== size.h)) setSize({ w, h });
  }, [shown, size.w, size.h]);

  if (!shown || !box) return null;
  // De mm del documento (Y hacia arriba) a px de la zona del lienzo, y de ahí al contenedor (con las reglas).
  const [x0, y1] = worldToScreen(view, [box.x, box.y]);
  const [x1, y0] = worldToScreen(view, [box.x + box.w, box.y + box.h]);
  const sel: Box = { left: x0 + RULER_SIZE, top: y0 + RULER_SIZE, right: x1 + RULER_SIZE, bottom: y1 + RULER_SIZE };
  const place = placeFloatingBar(sel, size, { w: viewport.width + RULER_SIZE, h: viewport.height + RULER_SIZE });
  return (
    <div
      ref={ref}
      className="tablet-selbar"
      data-side={place.side}
      role="toolbar"
      aria-label={t('tablet.sel.label')}
      style={{ left: place.left, top: place.top }}
    >
      <Action id="edit.duplicate" icon={<Copy size={20} aria-hidden="true" />} />
      <Action id="arrange.rotate.cw90" icon={<RotateCw size={20} aria-hidden="true" />} label={t('tablet.sel.rotate')} />
      <Action id="arrange.centerOnBed" icon={<Crosshair size={20} aria-hidden="true" />} />
      <Action id="view.snap" icon={<Magnet size={20} aria-hidden="true" />} label={t('tablet.sel.snap')} pressed={snap} />
      <Action id="edit.delete" icon={<Trash2 size={20} aria-hidden="true" />} danger />
    </div>
  );
}
