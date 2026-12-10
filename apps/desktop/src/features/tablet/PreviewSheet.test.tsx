// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleDevices, sampleDocument } from '@/api/mock/sample';
import type { DesignObject, DeviceProfile, JobOptions } from '@/api/types';
import '@/commands';
import { setLanguage } from '@/i18n';
import { DEFAULT_JOB_OPTIONS } from '@/store/preview';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { TabletEditorView } from './TabletEditor';
import { PreviewSheet } from './PreviewSheet';
import { panStep, pinchStep, zoomStep } from './previewGesture';
import { fetchDevice, loadCutPreview } from './previewRun';
import { fitArea } from './PreviewCanvas';
import type { SyncView } from './sync';

const device: DeviceProfile = sampleDevices()[0]!;

let api: MockApi;
beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api, 'remote');
  setLanguage('es');
  const s = useStore.getState();
  s.replaceDocument(sampleDocument(), null);
  s.setViewport(800, 500);
});
afterEach(cleanup);

/** Deja que termine el cálculo (la API simulada responde en un turno del reloj). */
const settle = () => act(async () => new Promise<void>((r) => setTimeout(r, 15)));
const buttons = () => [...document.querySelectorAll('button')];
const byLabel = (label: string) => buttons().find((b) => (b.getAttribute('aria-label') ?? b.textContent) === label);

/** Una imagen enlazada, como la ve la tablet (sin ruta). */
function image(): DesignObject {
  return {
    id: 'foto',
    layer: '#808080',
    transform: [1, 0, 0, 1, 5, 5],
    kind: { type: 'image', source_path: '', width_px: 4, height_px: 4, size_mm: [10, 10], mask: [], variable: null },
    locked: false,
    hidden: false,
    group: null,
  } as DesignObject;
}

const transport = (reply: unknown = { device }) => ({ request: vi.fn().mockResolvedValue(reply) });

describe('lógica de la vista previa', () => {
  it('pide el perfil con el mensaje get_device y calcula con ese perfil, sin opciones de máquina', async () => {
    const t = transport();
    const calc = vi.fn(async () => ({ preview: await api.computeJob({ doc: sampleDocument(), device, options: DEFAULT_JOB_OPTIONS }), omitted_images: 2 }));
    const options: JobOptions = { ...DEFAULT_JOB_OPTIONS };
    const out = await loadCutPreview(sampleDocument(), options, { transport: t, designCutPreview: calc });
    expect(t.request).toHaveBeenCalledTimes(1);
    expect(t.request).toHaveBeenCalledWith('get_device', {});
    expect(calc).toHaveBeenCalledWith({ doc: sampleDocument(), device, options });
    expect(out.omitted_images).toBe(2);
    expect(out.device).toBe(device);
  });

  it('un perfil que no llega es un error, no un cálculo con un perfil inventado', async () => {
    await expect(fetchDevice(transport({}))).rejects.toThrow();
    await expect(fetchDevice(transport(null))).rejects.toThrow();
  });

  it('por omisión usa la API de la tablet (design_cut_preview), nunca computeJob', async () => {
    const compute = vi.spyOn(api, 'computeJob');
    const cut = vi.spyOn(api, 'designCutPreview');
    const out = await loadCutPreview({ ...sampleDocument(), objects: [...sampleDocument().objects, image()] }, DEFAULT_JOB_OPTIONS, { transport: transport() });
    expect(cut).toHaveBeenCalledOnce();
    expect(out.omitted_images).toBe(sampleDocument().objects.filter((o) => o.kind.type === 'image').length + 1);
    // El mock de `designCutPreview` usa el cálculo interno; el contrato es no pasar por `computeJob` de la API.
    expect(compute).not.toHaveBeenCalled();
  });

  it('el encuadre abarca la cama y todo el recorrido', () => {
    const preview = { bounds: [[-5, 10], [500, 300]] } as never;
    expect(fitArea([400, 415], preview)).toEqual([
      [-5, 0],
      [500, 415],
    ]);
  });
});

describe('gestos', () => {
  const view = { zoom: 2, panX: 10, panY: 100 };

  it('un dedo desplaza la vista', () => {
    expect(panStep(view, { x: 5, y: 5 }, { x: 15, y: 2 })).toEqual({ zoom: 2, panX: 20, panY: 97 });
  });

  it('dos dedos que se separan acercan y el punto bajo los dedos no se mueve', () => {
    const prev: [{ x: number; y: number }, { x: number; y: number }] = [
      { x: 100, y: 100 },
      { x: 200, y: 100 },
    ];
    const next: [{ x: number; y: number }, { x: number; y: number }] = [
      { x: 50, y: 100 },
      { x: 250, y: 100 },
    ];
    const out = pinchStep(view, prev, next);
    expect(out.zoom).toBeCloseTo(4);
    // El punto del dibujo bajo el punto medio (150, 100) sigue bajo el punto medio.
    const world = [(150 - view.panX) / view.zoom, (view.panY - 100) / view.zoom];
    expect(out.panX + world[0]! * out.zoom).toBeCloseTo(150);
    expect(out.panY - world[1]! * out.zoom).toBeCloseTo(100);
  });

  it('dos dedos que se juntan alejan, y el zoom tiene tope', () => {
    const out = pinchStep(view, [{ x: 0, y: 0 }, { x: 200, y: 0 }], [{ x: 0, y: 0 }, { x: 100, y: 0 }]);
    expect(out.zoom).toBeCloseTo(1);
    let z = view;
    for (let i = 0; i < 40; i++) z = zoomStep(z, 2, 800, 500);
    expect(z.zoom).toBeLessThanOrEqual(400);
  });

  it('dedos encimados no rompen nada', () => {
    const out = pinchStep(view, [{ x: 5, y: 5 }, { x: 5, y: 5 }], [{ x: 10, y: 5 }, { x: 10, y: 5 }]);
    expect(Number.isFinite(out.zoom) && Number.isFinite(out.panX)).toBe(true);
  });
});

describe('hoja de la vista previa', () => {
  const load = (omitted = 0, patch: Partial<DeviceProfile> = {}) => async () => {
    const d = { ...device, ...patch };
    const preview = await api.computeJob({ doc: sampleDocument(), device: d, options: DEFAULT_JOB_OPTIONS });
    return { preview, omitted_images: omitted, device: d, doc: useStore.getState().doc };
  };

  it('muestra el tiempo estimado, las capas en orden y avisa de lo omitido', async () => {
    await mount(<PreviewSheet onClose={() => undefined} load={load(2)} />);
    await settle();
    const text = document.body.textContent ?? '';
    expect(text).toContain('Vista previa del corte');
    expect(text).toContain('Tiempo total');
    expect(document.querySelectorAll('.pv__layer').length).toBeGreaterThan(0);
    const note = document.querySelector('[data-testid="tablet-preview-omitted"]');
    expect(note?.textContent).toContain('2');
    expect(note?.textContent).toContain('computadora');
    expect(document.querySelector('canvas')).not.toBeNull();
  });

  it('sin imágenes omitidas no hay aviso', async () => {
    await mount(<PreviewSheet onClose={() => undefined} load={load(0)} />);
    await settle();
    expect(document.querySelector('[data-testid="tablet-preview-omitted"]')).toBeNull();
  });

  it('solo mira: ningún botón inicia, envía, conecta ni encuadra la máquina', async () => {
    await mount(<PreviewSheet onClose={() => undefined} load={load()} />);
    await settle();
    const names = buttons().map((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').toLowerCase()).join('|');
    for (const word of ['iniciar', 'enviar', 'conectar', 'encuadrar la selección', 'empezar', 'exportar', 'guardar', 'start', 'send', 'frame']) expect(names, word).not.toContain(word);
    expect(document.body.textContent).toContain('Solo para mirar');
  });

  it('un error del cálculo se dice con su texto y se puede reintentar', async () => {
    const failing = vi.fn().mockRejectedValueOnce(new Error('el diseño no cabe')).mockImplementation(load());
    await mount(<PreviewSheet onClose={() => undefined} load={failing} />);
    await settle();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('el diseño no cabe');
    await click(byLabel('Reintentar')!);
    await settle();
    expect(document.querySelector('[role="alert"]')).toBeNull();
    expect(document.body.textContent).toContain('Tiempo total');
    expect(failing).toHaveBeenCalledTimes(2);
  });

  it('un diseño sin nada que cortar lo dice', async () => {
    const empty = async () => ({
      preview: { layers: [], moves: [], move_times: [], total_s: 0, bounds: [[0, 0], [0, 0]], order_note: null, warnings: [] },
      omitted_images: 0,
      device,
      doc: useStore.getState().doc,
    });
    await mount(<PreviewSheet onClose={() => undefined} load={empty as never} />);
    await settle();
    expect(document.body.textContent).toContain('No hay nada que cortar');
  });

  it('avisa cuando el diseño cambia después de calcular y ofrece actualizar', async () => {
    const fn = vi.fn(load());
    await mount(<PreviewSheet onClose={() => undefined} load={fn} />);
    await settle();
    expect(document.body.textContent).not.toContain('El diseño cambió');
    await act(async () => useStore.getState().addObjects([{ ...sampleDocument().objects[0]!, id: 'nuevo' }]));
    expect(document.body.textContent).toContain('El diseño cambió');
    await click(byLabel('Actualizar')!);
    await settle();
    expect(fn).toHaveBeenCalledTimes(2);
  });

  it('el botón de cerrar vuelve al diseño y el avance del recorrido es un deslizador', async () => {
    const onClose = vi.fn();
    await mount(<PreviewSheet onClose={onClose} load={load()} />);
    await settle();
    expect(document.querySelector('input[type="range"]')).not.toBeNull();
    await click(byLabel('Volver al diseño')!);
    expect(onClose).toHaveBeenCalledOnce();
  });

  it('pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<PreviewSheet onClose={() => undefined} load={load(1)} />);
    await settle();
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });

  it('en inglés sale en inglés', async () => {
    setLanguage('en');
    await mount(<PreviewSheet onClose={() => undefined} load={load(3)} />);
    await settle();
    const text = document.body.textContent ?? '';
    expect(text).toContain('Cut preview');
    expect(text).toContain('View only');
    expect(document.querySelector('[data-testid="tablet-preview-omitted"]')?.textContent).toContain('Linked images left out: 3');
  });
});

describe('botón de la cabecera', () => {
  const view: SyncView = { status: 'ready', name: 'plano.tlaku', tabId: 't1', revision: 1, unsent: false, error: null, gaveUp: false };
  const props = { canUndo: false, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onRetry: () => undefined };
  const loadPreview = async () => ({
    preview: await api.computeJob({ doc: sampleDocument(), device, options: DEFAULT_JOB_OPTIONS }),
    omitted_images: 0,
    device,
    doc: useStore.getState().doc,
  });

  it('está en la cabecera (no en la barra inferior) y abre y cierra la vista previa', async () => {
    await mount(<TabletEditorView {...props} view={view} loadPreview={loadPreview} />);
    const header = document.querySelector('.tablet-editor__bar')!;
    const open = [...header.querySelectorAll('button')].find((b) => b.textContent?.includes('Vista previa'));
    expect(open).toBeDefined();
    expect(document.querySelector('.tablet-editor__foot')?.textContent).not.toContain('Vista previa');
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    await click(open!);
    await settle();
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Vista previa del corte');
    await click(byLabel('Volver al diseño')!);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('no aparece mientras el documento no ha cargado', async () => {
    await mount(<TabletEditorView {...props} view={{ ...view, tabId: null, status: 'loading' }} />);
    expect(buttons().some((b) => b.textContent?.includes('Vista previa'))).toBe(false);
  });
});

describe('estilo', () => {
  const css = readFileSync(resolve(process.cwd(), 'src/features/tablet/previewSheet.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
  it('el botón de la cabecera y los controles de la hoja miden al menos 44 px y el lienzo no deja gesticular al navegador', () => {
    expect(css).toMatch(/\.tablet-preview-btn\s*\{[^}]*min-height:\s*44px/);
    expect(css).toMatch(/\.tablet-preview button[^{]*\{[^}]*min-height:\s*44px/);
    expect(css).toMatch(/\.tablet-pv__stage\s*\{[^}]*touch-action:\s*none/);
  });
});
