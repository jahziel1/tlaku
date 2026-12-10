// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import '@/commands';
import { TABLET_HIDDEN_COMMANDS } from '@/features/contextmenu/ContextMenu';
import { createTextAt, newTextObject } from '@/features/canvas/textTool';
import { rectObj } from '@/features/canvas/testUtil';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { SelectionBar } from './SelectionBar';
import { formatMm, MmField, parseMm, TabletFields } from './TabletFields';
import { TabletEditorView } from './TabletEditor';
import { TabletToolbar } from './TabletToolbar';
import { TextSheet } from './TextSheet';
import { TraceSheet } from './TraceSheet';
import type { SyncView } from './sync';
import type { ImageBackend } from './traceImage';


let api: MockApi;
beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api, 'remote');
  setLanguage('es');
  const s = useStore.getState();
  s.replaceDocument({ version: 2, objects: [], layers: [], device_id: null }, null);
  s.setViewport(800, 500);
  s.setTool('select');
});
afterEach(cleanup);

const text = () => document.body.textContent ?? '';
const byLabel = (label: string) => document.querySelector<HTMLElement>(`[aria-label="${label}"]`);

function selectRect(w = 20, h = 10) {
  const s = useStore.getState();
  s.addObjects([rectObj('r1', 10, 10, 10 + w, 10 + h)]);
  s.select(['r1']);
}

/** Cambia el texto de un campo como lo haría el teclado y lo confirma al salir. */
async function type(input: HTMLInputElement, value: string) {
  await act(async () => {
    input.focus();
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    set.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => input.blur());
}

describe('barra inferior', () => {
  const props = { canUndo: false, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onTrace: () => undefined };

  it('deshacer y rehacer siempre están a la vista (apagados si no hay nada), junto a las herramientas básicas', async () => {
    await mount(<TabletToolbar {...props} />);
    for (const name of ['Deshacer', 'Rehacer', 'Seleccionar', 'Calcar una foto', 'Formas']) expect(byLabel(name) ?? [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(name)), name).toBeTruthy();
    expect((byLabel('Deshacer') as HTMLButtonElement).disabled).toBe(true);
    expect((byLabel('Rehacer') as HTMLButtonElement).disabled).toBe(true);
  });

  it('elegir una herramienta la activa; las formas salen de un solo botón', async () => {
    await mount(<TabletToolbar {...props} />);
    expect(document.querySelector('[role="group"][aria-label="Elegir una forma"]')).toBeNull();
    await click(byLabel('Formas')!);
    const pop = document.querySelector('[aria-label="Elegir una forma"]')!;
    expect(pop.querySelectorAll('button')).toHaveLength(5);
    await click(pop.querySelectorAll('button')[0]!);
    expect(useStore.getState().activeTool).toBe('rect');
    expect(document.querySelector('[aria-label="Elegir una forma"]')).toBeNull();
    expect(byLabel('Formas')!.getAttribute('aria-pressed')).toBe('true');
  });

  it('no ofrece nada de máquina, archivos ni preferencias', async () => {
    await mount(<TabletToolbar {...props} />);
    const names = [...document.querySelectorAll('button')].map((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').toLowerCase()).join('|');
    for (const word of ['importar', 'iniciar', 'conectar', 'guardar', 'abrir', 'preferencias', 'máquina', 'enviar']) expect(names, word).not.toContain(word);
  });

  it('deshacer, rehacer y calcar llaman a sus acciones; el calco se pide con la cámara', async () => {
    const onUndo = vi.fn();
    const onRedo = vi.fn();
    const onTrace = vi.fn();
    await mount(<TabletToolbar canUndo canRedo onUndo={onUndo} onRedo={onRedo} onTrace={onTrace} />);
    await click(byLabel('Deshacer')!);
    await click(byLabel('Rehacer')!);
    await click([...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Calcar una foto')!);
    expect([onUndo.mock.calls.length, onRedo.mock.calls.length, onTrace.mock.calls.length]).toEqual([1, 1, 1]);
  });

  it('en inglés', async () => {
    setLanguage('en');
    await mount(<TabletToolbar {...props} />);
    expect(byLabel('Undo')).toBeTruthy();
    expect(byLabel('Trace a photo')).toBeTruthy();
  });

  it('pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<TabletToolbar {...props} canUndo />);
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('campos de posición y tamaño en mm', () => {
  it('leen números con coma o punto y rechazan lo demás', () => {
    expect(parseMm('12,5')).toBe(12.5);
    expect(parseMm(' -3.25 ')).toBe(-3.25);
    expect(parseMm('.5')).toBe(0.5);
    expect(parseMm('1e3')).toBeNull();
    expect(parseMm('10/3')).toBeNull();
    expect(parseMm('')).toBeNull();
    expect(formatMm(12.3456)).toBe('12.35');
    expect(formatMm(-0.001)).toBe('0');
  });

  it('cada campo pide el teclado decimal y mide al menos 44 px por CSS', async () => {
    selectRect();
    await mount(<TabletFields />);
    const inputs = document.querySelectorAll<HTMLInputElement>('input');
    expect(inputs).toHaveLength(4);
    for (const i of inputs) {
      expect(i.getAttribute('inputmode')).toBe('decimal');
      expect(i.type).toBe('text');
    }
    expect([...inputs].map((i) => i.value)).toEqual(['10', '10', '20', '10']);
  });

  it('no aparecen sin selección', async () => {
    await mount(<TabletFields />);
    expect(document.querySelector('input')).toBeNull();
  });

  it('escribir un ancho cambia el objeto en un solo paso (con la proporción bloqueada, también el alto)', async () => {
    selectRect(20, 10);
    useStore.getState().setLockRatio(true);
    await mount(<TabletFields />);
    const past = useStore.getState().past.length;
    await type(document.querySelectorAll<HTMLInputElement>('input')[2]!, '40,5');
    const inputs = [...document.querySelectorAll<HTMLInputElement>('input')].map((i) => i.value);
    expect(inputs).toEqual(['10', '10', '40.5', '20.25']);
    expect(useStore.getState().past.length).toBe(past + 1);
  });

  it('con la proporción libre solo cambia lo que se escribió; X e Y mueven', async () => {
    selectRect(20, 10);
    useStore.getState().setLockRatio(false);
    await mount(<TabletFields />);
    const [x, , w] = document.querySelectorAll<HTMLInputElement>('input');
    await type(w!, '30');
    await type(x!, '55');
    expect([...document.querySelectorAll<HTMLInputElement>('input')].map((i) => i.value)).toEqual(['55', '10', '30', '10']);
  });

  it('un texto que no es número se descarta sin cambiar nada', async () => {
    selectRect();
    await mount(<TabletFields />);
    const past = useStore.getState().past.length;
    const w = document.querySelectorAll<HTMLInputElement>('input')[2]!;
    await type(w, 'abc');
    expect(w.value).toBe('20');
    expect(useStore.getState().past.length).toBe(past);
  });

  it('MmField confirma con Intro y descarta con Escape', async () => {
    const onApply = vi.fn();
    await mount(<MmField label="Ancho" value={5} onApply={onApply} />);
    const input = document.querySelector('input')!;
    await act(async () => {
      input.focus();
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, '9');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => {
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(onApply).not.toHaveBeenCalled();
    expect(input.value).toBe('5');
    await type(input, '9');
    expect(onApply).toHaveBeenCalledWith(9);
  });

  it('pasa la auditoría de accesibilidad', async () => {
    selectRect();
    const m = await mount(<TabletFields />);
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('barra flotante de la selección', () => {
  it('solo aparece con algo seleccionado y la herramienta Seleccionar', async () => {
    const first = await mount(<SelectionBar />);
    expect(document.querySelector('.tablet-selbar')).toBeNull();
    selectRect();
    await first.rerender(<SelectionBar />);
    expect(document.querySelectorAll('.tablet-selbar')).toHaveLength(1);
    await act(async () => useStore.getState().setTool('rect'));
    expect(document.querySelector('.tablet-selbar')).toBeNull();
  });

  it('duplicar y borrar actúan sobre la selección; girar 90° cambia su caja', async () => {
    selectRect(20, 10);
    await mount(<SelectionBar />);
    const bar = document.querySelector('.tablet-selbar')!;
    expect(bar.querySelectorAll('button').length).toBeLessThanOrEqual(6);
    await click(bar.querySelector('[aria-label="Girar 90°"]')!);
    const o = useStore.getState().doc.objects[0]!;
    expect(o.transform.slice(0, 4).map((n) => Math.round(n))).not.toEqual([1, 0, 0, 1]);
    await click(bar.querySelector('[aria-label="Duplicar"]')!);
    expect(useStore.getState().doc.objects).toHaveLength(2);
    await click(document.querySelector('.tablet-selbar [aria-label="Eliminar"], .tablet-selbar [aria-label="Borrar"]')!);
    expect(useStore.getState().doc.objects).toHaveLength(1);
  });

  it('no tapa la selección: queda debajo (o arriba) de su caja en pantalla', async () => {
    selectRect(20, 10);
    useStore.setState({ zoom: 4, panX: 100, panY: 400 });
    await mount(<SelectionBar />);
    const style = (document.querySelector('.tablet-selbar') as HTMLElement).style;
    // La caja de la selección en el lienzo: y de 10 a 20 mm con 4 px/mm y el origen en panY = 400.
    const selBottom = 400 - 10 * 4 + 22;
    expect(parseFloat(style.top)).toBeGreaterThanOrEqual(selBottom);
  });

  it('pasa la auditoría de accesibilidad', async () => {
    selectRect();
    const m = await mount(<SelectionBar />);
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('hoja de texto', () => {
  it('con un texto seleccionado deja escribirlo y cambiar el tamaño; no ofrece archivos ni variables', async () => {
    const s = useStore.getState();
    s.addObjects([newTextObject('tx', '#ff0000', [5, 5])]);
    s.select(['tx']);
    await mount(<TextSheet />);
    const area = document.querySelector('textarea')!;
    expect(area).toBeTruthy();
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(area, 'Hola');
      area.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const obj = useStore.getState().doc.objects[0]!;
    expect(obj.kind.type === 'text' && obj.kind.text).toBe('Hola');
    await type(document.querySelector('input')!, '18');
    const after = useStore.getState().doc.objects[0]!;
    expect(after.kind.type === 'text' && after.kind.size_mm).toBe(18);
    expect(text().toLowerCase()).not.toMatch(/shx|csv|variable/);
  });

  it('un texto recién creado pide el foco: el teclado de la tablet sube solo', async () => {
    const m = await mount(<TextSheet />);
    await act(async () => {
      createTextAt(useStore.getState(), [5, 5]);
    });
    expect(document.activeElement).toBe(document.querySelector('textarea'));
    await m.unmount();
  });

  it('sin un texto seleccionado no se muestra', async () => {
    selectRect();
    await mount(<TextSheet />);
    expect(document.querySelector('textarea')).toBeNull();
  });
});

describe('hoja del calco', () => {
  const okBackend: ImageBackend = { decode: async () => ({ width: 800, height: 600 }), encode: async () => new Blob([new Uint8Array(10)], { type: 'image/jpeg' }) };
  const photo = new File([new Uint8Array(20)], 'foto.png', { type: 'image/png' });

  it('sin foto ofrece tomarla o elegirla', async () => {
    const onPick = vi.fn();
    await mount(<TraceSheet file={null} onPick={onPick} onClose={() => undefined} />);
    await click([...document.querySelectorAll('button')].find((b) => b.textContent?.includes('Tomar o elegir foto'))!);
    expect(onPick).toHaveBeenCalledOnce();
  });

  it('con foto: dos controles simples, progreso y resultado; el calco se agrega en un solo paso', async () => {
    const onClose = vi.fn();
    await mount(<TraceSheet file={photo} onPick={() => undefined} onClose={onClose} backend={okBackend} />);
    expect(document.querySelectorAll('input[type="range"]')).toHaveLength(2);
    const past = useStore.getState().past.length;
    await click([...document.querySelectorAll('button')].find((b) => b.textContent === 'Calcar')!);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(text()).toContain('se agregó el calco al diseño');
    expect(useStore.getState().past.length).toBe(past + 1);
    expect(useStore.getState().doc.objects).toHaveLength(1);
    // Terminado: ya no ofrece calcar de nuevo la misma foto y el botón dice «Cerrar».
    expect([...document.querySelectorAll('button')].some((b) => b.textContent === 'Calcar')).toBe(false);
    await click([...document.querySelectorAll('button')].find((b) => b.textContent === 'Cerrar' && b.classList.contains('tablet-btn--wide'))!);
    expect(onClose).toHaveBeenCalledOnce();
  });

  it('un fallo del servidor se muestra traducido como alerta', async () => {
    vi.spyOn(api, 'traceImageBytes').mockRejectedValue(new Error('sin red'));
    await mount(<TraceSheet file={photo} onPick={() => undefined} onClose={() => undefined} backend={okBackend} />);
    await click([...document.querySelectorAll('button')].find((b) => b.textContent === 'Calcar')!);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(document.querySelector('[role="alert"]')?.textContent).toBe('No se pudo calcar: sin red');
    expect(useStore.getState().doc.objects).toHaveLength(0);
  });

  it('pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<TraceSheet file={null} onPick={() => undefined} onClose={() => undefined} />);
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('editor táctil completo', () => {
  const view: SyncView = { status: 'ready', name: 'plano.tlaku', tabId: 't1', revision: 1, unsent: false, error: null, gaveUp: false };
  const props = { canUndo: true, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onRetry: () => undefined };

  it('el calco se pide con la cámara y solo acepta PNG o JPEG', async () => {
    await mount(<TabletEditorView {...props} view={view} />);
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
    expect(input.getAttribute('accept')).toBe('image/png,image/jpeg');
    expect(input.getAttribute('capture')).toBe('environment');
    const click_ = vi.spyOn(input, 'click');
    await click([...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Calcar una foto')!);
    expect(click_).toHaveBeenCalledOnce();
  });

  it('elegir una foto abre la hoja del calco con su vista previa', async () => {
    await mount(<TabletEditorView {...props} view={view} />);
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array(5)], 'a.jpg', { type: 'image/jpeg' });
    await act(async () => {
      Object.defineProperty(input, 'files', { value: [file], configurable: true });
      input.dispatchEvent(new Event('change', { bubbles: true }));
    });
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Calcar una foto');
    expect(document.querySelectorAll('input[type="range"]')).toHaveLength(2);
  });

  it('marca la página como interfaz de tablet mientras está montado (menús táctiles)', async () => {
    const m = await mount(<TabletEditorView {...props} view={view} />);
    expect(document.documentElement.classList.contains('tablet-ui')).toBe(true);
    await m.unmount();
    expect(document.documentElement.classList.contains('tablet-ui')).toBe(false);
  });

  it('no trae menú de máquina, archivos ni preferencias', async () => {
    await mount(<TabletEditorView {...props} view={view} />);
    const names = [...document.querySelectorAll('button')].map((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').toLowerCase()).join('|');
    for (const word of ['importar', 'iniciar', 'conectar', 'guardar', 'preferencias', 'enviar a la máquina']) expect(names, word).not.toContain(word);
  });

  it('pasa la auditoría de accesibilidad con una selección', async () => {
    selectRect();
    const m = await mount(<TabletEditorView {...props} view={view} />);
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('zonas táctiles de 44 px', () => {
  const css = readFileSync(resolve(process.cwd(), 'src/features/tablet/tablet.css'), 'utf8');
  /** Cuerpos de las reglas con algún selector que empieza por `needle` (los comentarios no cuentan). */
  const rule = (needle: string, exact = false): string => {
    const out: string[] = [];
    for (const m of css.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^}]*)\}/g)) {
      const sels = m[1]!.split(',').map((x) => x.trim());
      if (sels.some((x) => (exact ? x === needle : x.startsWith(needle)))) out.push(m[2]!);
    }
    return out.join('\n');
  };

  it('todo botón, campo, chip, ícono y entrada de menú de la tablet tiene min-width y min-height de 44 px', () => {
    for (const sel of ['.tablet-editor button', '.tablet-editor .icon-btn', '.tablet-editor .chip', '.tablet-editor select', '.tablet-editor textarea', '.tablet-editor input:not', '.tablet-ui .ctxmenu__item']) {
      const body = rule(sel);
      expect(body, sel).toMatch(/min-width:\s*44px/);
      expect(body, sel).toMatch(/min-height:\s*44px/);
    }
  });

  it('los controles propios son aún más grandes que el mínimo', () => {
    expect(rule('.tablet-btn', true)).toMatch(/min-height:\s*52px/);
    expect(rule('.tablet-btn--icon', true)).toMatch(/min-height:\s*48px/);
    expect(rule('.tablet-field__input')).toMatch(/height:\s*48px/);
  });

  it('el menú contextual no ofrece lo que toca el disco de la computadora', () => {
    expect([...TABLET_HIDDEN_COMMANDS].sort()).toEqual(['tools.saveComponent', 'tools.traceImage']);
  });
});
