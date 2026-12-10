import { useEffect, useRef } from 'react';
import type { DesignObject, Document } from '@/api/types';
import { createRenderer } from '@/features/canvas/createRenderer';
import { readCanvasPalette } from '@/features/canvas/palette';
import type { Scene } from '@/features/canvas/renderer';
import { normalizeLayers } from '@/lib/layers';
import { fitBounds } from '@/lib/viewport';
import { selectActiveDevice, useStore } from '@/store';

/** Tamaño de cada vista previa, en px CSS (el lienzo se escala con CSS si el diálogo es más angosto). */
export const PREVIEW_W = 420;
export const PREVIEW_H = 300;

interface Props {
  doc: Document;
  /** Objetos que se resaltan (lo nuevo o lo que cambia; en «Ahora», lo que desaparece). */
  highlight: ReadonlySet<string>;
  alt: string;
}

/**
 * Vista previa de solo lectura de un diseño: dibuja la cama y los objetos con el mismo renderer del
 * lienzo, sin interacción. Lo resaltado usa el color de selección. No toca el diseño de la pestaña.
 */
export function ProposalPreview({ doc, highlight, alt }: Props) {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const renderer = createRenderer();
    renderer.attach(canvas);
    const dpr = window.devicePixelRatio || 1;
    renderer.resize(PREVIEW_W, PREVIEW_H, dpr);
    const s = useStore.getState();
    const dev = selectActiveDevice(s);
    const bed = { width: dev.bed[0], height: dev.bed[1], origin: dev.origin };
    const normalized = normalizeLayers(doc);
    const layers = new Map(normalized.layers.flatMap((l) => [[l.color, l] as const, [l.color.toLowerCase(), l] as const]));
    const selected: DesignObject[] = normalized.objects.filter((o) => highlight.has(o.id));
    const scene: Scene = {
      width: PREVIEW_W,
      height: PREVIEW_H,
      dpr,
      view: fitBounds([[0, 0], [bed.width, bed.height]], PREVIEW_W, PREVIEW_H, 12),
      bed,
      objects: normalized.objects,
      layers,
      selectedIds: highlight,
      selected,
      wireframe: false,
      preview: null,
      palette: readCanvasPalette(document.documentElement, s.prefs.gridContrast),
      gridUnit: s.prefs.units,
      gridMm: s.prefs.gridMm,
      overlay: {
        hoverId: null, live: null, rotating: false, rotateMode: false, canRotate: false,
        marquee: null, guides: [], draft: null, pivot: null, nodes: null,
      },
      head: null,
      backdrop: null,
    };
    const draw = () => renderer.render(scene);
    // Una imagen que termina de cargar pide dibujar de nuevo.
    renderer.setInvalidate(draw);
    draw();
    return () => renderer.dispose();
  }, [doc, highlight]);

  return <canvas ref={ref} className="mcp-prop__canvas" width={PREVIEW_W} height={PREVIEW_H} role="img" aria-label={alt} />;
}
