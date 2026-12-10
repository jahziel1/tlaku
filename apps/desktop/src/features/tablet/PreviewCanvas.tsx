import { Maximize, Minus, Plus } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { JobPreview } from '@/api/types';
import { readCanvasPalette } from '@/features/canvas/palette';
import { BlockCache } from '@/features/preview/blocks';
import { buildLayerPaths, drawPreviewModel } from '@/features/preview/draw';
import { getModel, type PreviewModel, type PreviewViewOptions } from '@/features/preview/model';
import { t } from '@/i18n';
import { fitBounds, worldToScreen, zoomAround, type ViewTransform } from '@/lib/viewport';
import { panStep, pinchStep, zoomStep, type Touch } from './previewGesture';

interface Props {
  preview: JobPreview;
  /** Cama de la máquina, mm. */
  bed: [number, number];
  /** Velocidad en vacío del perfil (mm/min), para el modelo de tiempos. */
  rapidRate: number;
  /** 0..1: hasta dónde llega el recorrido. */
  scrub: number;
  view: Pick<PreviewViewOptions, 'showTravel' | 'showOverscan' | 'highlightLayer'>;
}

/** Zona que se encuadra al abrir: la cama junto con todo el recorrido. */
export function fitArea(bed: [number, number], preview: JobPreview): [[number, number], [number, number]] {
  const [[x0, y0], [x1, y1]] = preview.bounds;
  return [
    [Math.min(0, x0), Math.min(0, y0)],
    [Math.max(bed[0], x1), Math.max(bed[1], y1)],
  ];
}

const makePath = () => new Path2D();

/**
 * El recorrido del trabajo sobre la cama, con el dibujo de la vista previa de escritorio
 * (`features/preview/draw.ts`). Un dedo desplaza, dos dedos hacen zoom (y desplazan); la rueda y los
 * botones + / − / encuadrar hacen lo mismo con ratón. Solo mira: no hay nada que enviar.
 */
export function PreviewCanvas({ preview, bed, rapidRate, scrub, view: opts }: Props) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [view, setView] = useState<ViewTransform | null>(null);
  const viewRef = useRef<ViewTransform | null>(null);
  viewRef.current = view;
  const pointers = useRef(new Map<number, Touch>());
  const fitted = useRef<JobPreview | null>(null);

  const model: PreviewModel = useMemo(() => getModel(preview, rapidRate), [preview, rapidRate]);
  const cache = useMemo(() => (typeof Path2D === 'undefined' ? null : new BlockCache<Path2D>(model, makePath)), [model]);
  const highlight = useMemo(
    () => (cache && opts.highlightLayer !== null ? buildLayerPaths(model, opts.highlightLayer, makePath) : null),
    [cache, model, opts.highlightLayer],
  );
  const area = useMemo(() => fitArea(bed, preview), [bed, preview]);

  // Tamaño del lienzo.
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const read = () => setSize({ w: Math.max(0, Math.floor(el.clientWidth)), h: Math.max(0, Math.floor(el.clientHeight)) });
    read();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Encuadre inicial (y al llegar otro resultado).
  useEffect(() => {
    if (size.w === 0 || size.h === 0 || fitted.current === preview) return;
    fitted.current = preview;
    setView(fitBounds(area, size.w, size.h, 24));
  }, [size.w, size.h, preview, area]);

  // Dibujo.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !view || size.w === 0 || size.h === 0) return;
    const dpr = typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1;
    canvas.width = Math.round(size.w * dpr);
    canvas.height = Math.round(size.h * dpr);
    const ctx = canvas.getContext('2d');
    if (!ctx) return; // jsdom y navegadores sin lienzo 2D
    const palette = readCanvasPalette(document.documentElement);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.fillStyle = palette.workspace;
    ctx.fillRect(0, 0, size.w, size.h);
    // La cama.
    const [bx, by] = worldToScreen(view, [0, bed[1]]);
    ctx.fillStyle = palette.bed;
    ctx.fillRect(bx, by, bed[0] * view.zoom, bed[1] * view.zoom);
    ctx.strokeStyle = palette.bedEdge;
    ctx.lineWidth = 1;
    ctx.strokeRect(bx + 0.5, by + 0.5, bed[0] * view.zoom, bed[1] * view.zoom);
    if (!cache) return;
    drawPreviewModel({
      ctx,
      model,
      cache,
      factory: makePath,
      view,
      width: size.w,
      height: size.h,
      palette,
      scrub,
      options: { showTravel: opts.showTravel, showOverscan: opts.showOverscan, highlightLayer: opts.highlightLayer },
      highlight,
    });
  }, [view, size.w, size.h, bed, cache, model, scrub, opts.showTravel, opts.showOverscan, opts.highlightLayer, highlight]);

  // Gestos: dedo = desplazar; dos dedos = zoom y desplazar.
  const local = (e: React.PointerEvent | React.WheelEvent): Touch => {
    const r = wrapRef.current?.getBoundingClientRect();
    return { x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) };
  };
  const onDown = (e: React.PointerEvent) => {
    try {
      wrapRef.current?.setPointerCapture?.(e.pointerId);
    } catch {
      // un puntero que ya no existe: el gesto sigue con los eventos del propio elemento
    }
    pointers.current.set(e.pointerId, local(e));
  };
  const onMove = (e: React.PointerEvent) => {
    const prevAll = pointers.current;
    const prev = prevAll.get(e.pointerId);
    const cur = viewRef.current;
    if (!prev || !cur) return;
    const next = local(e);
    if (prevAll.size === 1) {
      setView(panStep(cur, prev, next));
    } else if (prevAll.size === 2) {
      const ids = [...prevAll.keys()];
      const other = prevAll.get(ids[0] === e.pointerId ? ids[1]! : ids[0]!)!;
      const before: [Touch, Touch] = [prev, other];
      const after: [Touch, Touch] = [next, other];
      setView(pinchStep(cur, before, after));
    }
    prevAll.set(e.pointerId, next);
  };
  const onUp = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
  };
  const onWheel = (e: React.WheelEvent) => {
    const cur = viewRef.current;
    if (!cur) return;
    const p = local(e);
    setView(zoomAround(cur, Math.exp(-e.deltaY * 0.002), p.x, p.y));
  };

  const step = (factor: number) => view && setView(zoomStep(view, factor, size.w, size.h));
  const fit = () => size.w > 0 && setView(fitBounds(area, size.w, size.h, 24));

  return (
    <div className="tablet-pv">
      <div
        ref={wrapRef}
        className="tablet-pv__stage"
        data-testid="tablet-preview-stage"
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
        onWheel={onWheel}
      >
        <canvas ref={canvasRef} className="tablet-pv__canvas" role="img" aria-label={t('tablet.preview.canvas')} style={{ width: size.w, height: size.h }} />
      </div>
      <div className="tablet-pv__zoom" role="group" aria-label={t('tablet.preview.zoom')}>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.preview.zoomIn')} title={t('tablet.preview.zoomIn')} onClick={() => step(1.4)}>
          <Plus size={20} aria-hidden="true" />
        </button>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.preview.zoomOut')} title={t('tablet.preview.zoomOut')} onClick={() => step(1 / 1.4)}>
          <Minus size={20} aria-hidden="true" />
        </button>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.preview.fit')} title={t('tablet.preview.fit')} onClick={fit}>
          <Maximize size={20} aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}
