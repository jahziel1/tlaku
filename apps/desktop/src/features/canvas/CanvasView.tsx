import { useEffect, useMemo, useRef } from 'react';
import { getApiKind } from '@/api';
import type { DesignObject } from '@/api/types';
import { FileUp } from 'lucide-react';
import { t } from '@/i18n';
import { useCommand } from '@/commands/useCommand';
import { useArrangeUi } from '@/features/arrange';
import { ContextMenuHost } from '@/features/contextmenu';
import { canvasDisplayObjects, onCanvasDisplayChange } from '@/features/variables/canvasDisplay';
import { useVariablesUi } from '@/features/variables/context';
import { onTonalChange } from '@/features/tonal/layers';
import { useTonal } from '@/features/tonal/store';
import { selectSceneTiles } from '@/features/tiling/overlay';
import { useTilingUi } from '@/features/tiling/store';
import { selectActiveDevice, usePref, useStore, type AppState } from '@/store';
import { objectIndex, objectsByIds } from '@/store/objectIndex';
import { formatSize, unitSymbol } from '@/lib/units';
import { selectHeadDoc } from '@/store/machine';
import './canvas-overlay.css';
import { FilletBar } from './FilletBar';
import { FreehandBar } from './FreehandBar';
import { usePointerPolicy } from './pointerPolicy';
import { WarpBar } from './WarpBar';
import { CanvasTip } from './CanvasTip';
import { CANVAS_DESC_ID, CanvasSummary } from './CanvasSummary';
import { useInteraction } from './interaction';
import { NodeBar } from './NodeBar';
import { buildNodeOverlay, withPreview } from './nodeview';
import { NumericBar } from './NumericBar';
import { readCanvasPalette } from './palette';
import { createRenderer } from './createRenderer';
import { MeasureReadout } from './MeasureReadout';
import { buildMarks } from './marks';
import { GuidesDialogHost } from './GuidesDialog';
import type { CanvasPalette, Scene } from './renderer';
import { Ruler, RULER_SIZE } from './Ruler';
import { PositionIndicator } from './PositionIndicator';
import { PriorityBadges } from './PriorityBadges';
import { ShapeProps } from './ShapeProps';
import { PartsBar } from '@/features/parts';
import { QuickBar } from '@/features/production';
import { SnapBar } from './SnapBar';
import { canRotate } from './transform';
import { useCanvasTools } from './useCanvasTools';
import { useViewportControls } from './useViewportControls';
import { ZoomControls } from './ZoomControls';

/** Campos del store que, al cambiar, obligan a volver a dibujar. */
const WATCHED: (keyof AppState)[] = [
  'zoom', 'panX', 'panY', 'viewport', 'doc', 'selectedIds', 'wireframe', 'theme',
  'preview', 'previewVisible', 'previewView', 'scrub', 'devices', 'activeDeviceId', 'status', 'connection',
  'cameraBackdrop', 'nodeSel', 'nodeCorners', 'activeTool', 'showGuides', 'showStartMarks', 'prefs',
];

// Estructuras derivadas que solo cambian con el documento / la selección: se recalculan por identidad.
let layersFor: AppState['doc']['layers'] | null = null;
let layersMap = new Map<string, AppState['doc']['layers'][number]>();
let selFor: string[] | null = null;
let selSet: ReadonlySet<string> = new Set();
// Objetos seleccionados (y los no bloqueados): se recalculan solo si cambia el arreglo de objetos o la selección.
let pickFor: { objects: DesignObject[]; ids: string[] } | null = null;
let pickedAll: DesignObject[] = [];
let pickedFree: DesignObject[] = [];

/**
 * ¿Sigue siendo válida la selección tras un cambio del documento? Comprueba solo los ids elegidos (por
 * índice), sin recorrer los 100 000 objetos como `pruneSelection`; ante la duda dice que no y se poda de verdad.
 */
function selectionIntact(s: AppState): boolean {
  if (s.selectedIds.length === 0 || Object.keys(s.nodeSel).length > 0) return false;
  const idx = objectIndex(s.doc.objects);
  if (!idx.unique) return false;
  const layers = new Map(s.doc.layers.map((l) => [l.color.toLowerCase(), l] as const));
  for (const id of s.selectedIds) {
    const i = idx.at.get(id);
    const o = i === undefined ? undefined : s.doc.objects[i];
    if (!o || o.hidden || o.locked || !(layers.get(o.layer.toLowerCase())?.visible ?? true)) return false;
  }
  return true;
}

function buildScene(s: AppState, palette: CanvasPalette, dpr: number): Scene {
  const dev = selectActiveDevice(s);
  if (layersFor !== s.doc.layers) {
    layersFor = s.doc.layers;
    layersMap = new Map(s.doc.layers.flatMap((l) => [[l.color, l] as const, [l.color.toLowerCase(), l] as const]));
  }
  if (selFor !== s.selectedIds) {
    selFor = s.selectedIds;
    selSet = new Set(s.selectedIds);
  }
  const bed = { width: dev.bed[0], height: dev.bed[1], origin: dev.origin };
  const ix = useInteraction.getState();
  const nodeMode = s.activeTool === 'nodes';
  const preview = nodeMode ? ix.nodePreview : null;
  const objects = preview ? s.doc.objects.map((o) => (preview[o.id] ? withPreview(o, preview[o.id]) : o)) : s.doc.objects;
  if (!pickFor || pickFor.objects !== objects || pickFor.ids !== s.selectedIds) {
    pickFor = { objects, ids: s.selectedIds };
    pickedAll = s.selectedIds.length ? objectsByIds(objects, s.selectedIds) : [];
    pickedFree = pickedAll.some((o) => o.locked) ? pickedAll.filter((o) => !o.locked) : pickedAll;
  }
  const picked = pickedFree;
  return {
    width: s.viewport.width,
    height: s.viewport.height,
    dpr,
    view: { zoom: s.zoom, panX: s.panX, panY: s.panY },
    bed,
    // Las imágenes y los códigos variables se ven con los datos de la fila actual; la selección y los
    // controladores (`selected`) siguen usando el objeto real del documento.
    objects: canvasDisplayObjects(s.doc, objects),
    layers: layersMap,
    selectedIds: selSet,
    selected: pickedAll,
    wireframe: s.wireframe,
    primaryId: useArrangeUi.getState().primaryId,
    preview: s.previewVisible && s.preview ? { data: s.preview, scrub: s.scrub } : null,
    palette,
    gridUnit: s.prefs.units,
    gridMm: s.prefs.gridMm,
    overlay: {
      hoverId: ix.hoverId,
      live: ix.live,
      rotating: ix.gesture === 'rotate',
      rotateMode: ix.rotateMode,
      canRotate: canRotate(picked),
      marquee: ix.marquee,
      guides: ix.guides,
      draft: ix.draft,
      pivot: ix.pivot,
      snapMark: ix.snapMark,
      measure: ix.measure,
      nodes: nodeMode
        ? buildNodeOverlay({
            objects: s.doc.objects, selectedIds: s.selectedIds, nodeSel: s.nodeSel, nodeCorners: s.nodeCorners,
            preview: ix.nodePreview, hover: ix.nodeHover,
          })
        : null,
    },
    // La posición de trabajo de la máquina se convierte al documento según el origen del perfil.
    head: selectHeadDoc(s),
    backdrop: s.cameraBackdrop,
    marks: buildMarks(s, ix),
    tiles: selectSceneTiles(),
  };
}

export function CanvasView() {
  const areaRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  usePointerPolicy(areaRef, canvasRef);
  useViewportControls(areaRef);
  useCanvasTools(areaRef, canvasRef);

  const viewport = useStore((s) => s.viewport);
  const nodeTool = useStore((s) => s.activeTool === 'nodes');
  const bed = useStore((s) => selectActiveDevice(s).bed);
  const units = usePref('units');
  const deviceName = useStore((s) => selectActiveDevice(s).name);
  const empty = useStore((s) => s.doc.objects.length === 0);
  const importCmd = useCommand('file.import');
  // En la tablet (transporte remoto) no hay archivos ni máquina: sin «Importar», sin barra de producción
  // ni barra numérica de escritorio (la interfaz táctil trae las suyas, ver `features/tablet`).
  const tablet = getApiKind() === 'remote';

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const renderer = createRenderer();
    renderer.attach(canvas);
    let palette = readCanvasPalette(document.documentElement, useStore.getState().prefs.gridContrast);
    let frame = 0;
    let lastW = 0;
    let lastH = 0;
    let lastDpr = 0;

    const draw = () => {
      frame = 0;
      const s = useStore.getState();
      const dpr = window.devicePixelRatio || 1;
      if (s.viewport.width !== lastW || s.viewport.height !== lastH || dpr !== lastDpr) {
        renderer.resize(s.viewport.width, s.viewport.height, dpr);
        lastW = s.viewport.width;
        lastH = s.viewport.height;
        lastDpr = dpr;
      }
      renderer.render(buildScene(s, palette, dpr));
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(draw);
    };

    renderer.setInvalidate(schedule);
    const unsub = useStore.subscribe((s, prev) => {
      if (s.theme !== prev.theme || s.prefs.gridContrast !== prev.prefs.gridContrast) palette = readCanvasPalette(document.documentElement, s.prefs.gridContrast);
      // Lo seleccionado que se bloquea, se oculta o desaparece deja de estar seleccionado.
      if (s.doc !== prev.doc && !selectionIntact(s)) s.pruneSelection();
      if (WATCHED.some((k) => s[k] !== prev[k])) schedule();
    });
    // La interacción (hover, arrastres, guías) también repinta.
    const unsubInteraction = useInteraction.subscribe(schedule);
    // Las imágenes y los códigos variables siguen a la fila, al CSV cargado y a la vista de plantilla.
    const unsubVariables = useVariablesUi.subscribe((ui, prev) => {
      if (ui.csv !== prev.csv || ui.extra !== prev.extra || ui.showTemplate !== prev.showTemplate || ui.clock !== prev.clock) schedule();
    });
    const unsubDisplay = onCanvasDisplayChange(schedule);
    // La vista previa «por tonos»: llegan imágenes nuevas o se cambia de modo.
    const unsubTonal = onTonalChange(schedule);
    const unsubTonalMode = useTonal.subscribe((s, prev) => {
      if (s.mode !== prev.mode) schedule();
    });
    // La forma principal de una booleana se resalta mientras el diálogo está abierto.
    // Los tramos del asistente de tiling.
    const unsubTiling = useTilingUi.subscribe(schedule);
    const unsubArrange = useArrangeUi.subscribe((s, prev) => {
      if (s.primaryId !== prev.primaryId) schedule();
    });
    schedule();
    return () => {
      unsub();
      unsubInteraction();
      unsubVariables();
      unsubDisplay();
      unsubTonal();
      unsubTonalMode();
      unsubArrange();
      unsubTiling();
      if (frame) cancelAnimationFrame(frame);
      renderer.dispose();
    };
  }, []);

  const rulerW = Math.max(0, viewport.width);
  const rulerH = Math.max(0, viewport.height);
  const bedSize = useMemo(() => ({ x: bed[0], y: bed[1] }), [bed]);

  return (
    <div className="canvas-view" style={{ ['--ruler' as string]: `${RULER_SIZE}px` }}>
      {tablet ? null : nodeTool ? <NodeBar /> : <NumericBar />}
      <div className="canvas-corner" aria-hidden="true">{unitSymbol(units)}</div>
      <Ruler axis="x" length={rulerW} bedLength={bedSize.x} />
      <Ruler axis="y" length={rulerH} bedLength={bedSize.y} />
      <div ref={areaRef} className="canvas-area" data-testid="canvas-area">
        <canvas ref={canvasRef} id="canvas-main" className="canvas" tabIndex={-1} style={{ width: viewport.width, height: viewport.height }} aria-label={t('canvas.label')} aria-describedby={CANVAS_DESC_ID} role="img" />
        <CanvasSummary />
        <div className="canvas-hud canvas-hud--tl" aria-hidden="true">
          <span className="canvas-hud__name">{deviceName}</span>
          <span className="canvas-hud__dim num">{formatSize(bed[0], bed[1], units, 0)}</span>
        </div>
        <PriorityBadges />
        <SnapBar />
        {tablet ? null : <QuickBar />}
        <WarpBar />
        <FilletBar />
        <FreehandBar />
        <ShapeProps />
        <PartsBar />
        <MeasureReadout />
        <PositionIndicator />
        <CanvasTip />
        <ZoomControls />
        {empty && (
          <div className="canvas-empty">
            <p className="canvas-empty__title">{t('canvas.empty.title')}</p>
            <p className="canvas-empty__text">{t(tablet ? 'tablet.empty.text' : 'canvas.empty.text')}</p>
            {!tablet && (
              <button type="button" className="btn btn--accent" onClick={importCmd.run}>
                <FileUp size={15} aria-hidden="true" />
                {importCmd.label}
                <kbd className="kbd">{importCmd.shortcut}</kbd>
              </button>
            )}
          </div>
        )}
      </div>
      <ContextMenuHost />
      <GuidesDialogHost />
    </div>
  );
}
