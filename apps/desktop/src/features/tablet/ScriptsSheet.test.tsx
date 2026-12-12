// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document } from '@/api/types';
import '@/commands';
import { rectObj } from '@/features/canvas/testUtil';
import { SCRIPT_EXAMPLES } from '@/features/scripts/scriptExamples';
import { initialScripts, useScripts } from '@/features/scripts/scriptsStore';
import { setLanguage } from '@/i18n';
import { FALLBACK_DEVICE } from '@/lib/device';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { ScriptsSheet } from './ScriptsSheet';
import { TabletToolbar } from './TabletToolbar';
import { loadSaved, MAX_SAVED, MAX_SCRIPT_BYTES, saveSource } from './tabletScripts';

HTMLCanvasElement.prototype.getContext = (() => null) as unknown as HTMLCanvasElement['getContext'];

const s = () => useStore.getState();
const doc = (n: number): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, n), layers: sampleLayers() });
const button = (label: string) => [...document.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label).at(-1)!;
const text = () => document.body.textContent ?? '';
const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 5))));
const FILE = "tlaku.script({ api: 1, name: 'De archivo', params: { n: { type: 'integer', label: 'Cuántos', default: 2, min: 1, max: 9 } }, run(p) { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 }); } });";

let api: MockApi;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api, 'remote');
  setLanguage('es');
  localStorage.clear();
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(doc(1), null);
  s().select([]);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  useScripts.setState({ ...initialScripts(), open: false });
});
afterEach(async () => {
  await cleanup();
});

/** Elige un archivo como lo haría el selector de la tablet. */
async function pickFile(content: string, name = 'cosa.tlakuscript') {
  const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
  const file = new File([content], name, { type: 'text/plain' });
  Object.defineProperty(input, 'files', { value: [file], configurable: true });
  await act(async () => {
    input.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await flush();
}

describe('hoja Scripts de la tablet', () => {
  it('lista los tres ejemplos, no ejecuta nada al abrirse y pasa la auditoría de accesibilidad', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    for (const e of SCRIPT_EXAMPLES) expect(button(e.title === 'scripts.examples.grid' ? 'Rejilla numerada' : e.title === 'scripts.examples.circle' ? 'Texto en círculo' : 'Placas con nombres')).toBeTruthy();
    expect(text()).toContain('Todavía no hay scripts guardados');
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('un ejemplo muestra su código de solo lectura y su formulario; ejecutar espera a «Vista previa»', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await click(button('Rejilla numerada'));
    await flush();
    const code = document.querySelector<HTMLTextAreaElement>('textarea[readonly]')!;
    expect(code.value).toContain('tlaku.script(');
    expect(code.readOnly).toBe(true);
    expect(document.querySelector('[data-testid="script-params"]')).not.toBeNull();
    expect(api.script.inspects).toBeGreaterThan(0);
    expect(api.script.runs).toBe(0);
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('abrir un archivo solo carga el texto: ni lo lee ni lo ejecuta hasta «Leer parámetros»', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await pickFile(FILE);
    expect(document.querySelector<HTMLTextAreaElement>('textarea[readonly]')!.value).toBe(FILE);
    expect(text()).toContain('Revisa el código antes de ejecutarlo');
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
    expect(document.querySelector('[data-testid="script-params"]')).toBeNull();
    await click(button('Leer parámetros'));
    await flush();
    expect(api.script).toMatchObject({ inspects: 1, runs: 0 });
    expect(document.querySelector('[data-testid="script-params"]')).not.toBeNull();
  });

  it('un archivo demasiado grande se rechaza sin cargarlo', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await pickFile(`//${'x'.repeat(MAX_SCRIPT_BYTES + 1)}`);
    expect(text()).toContain('pesa más de 64 KiB');
    expect(document.querySelector('textarea[readonly]')).toBeNull();
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
  });

  it('guardar en el dispositivo, volver a abrir y borrar (con segunda pulsación)', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await pickFile(FILE, 'mi-script.tlakuscript');
    await click(button('Guardar en este dispositivo'));
    expect(text()).toContain('Se guardó «mi-script» en esta tablet');
    expect(loadSaved()).toHaveLength(1);
    expect(loadSaved()[0]).toMatchObject({ name: 'mi-script', source: FILE });
    // Guardar con el mismo nombre reemplaza, no duplica.
    await click(button('Guardar en este dispositivo'));
    expect(loadSaved()).toHaveLength(1);
    // Otra sesión de la hoja: aparece en la lista y se abre sin ejecutarse.
    await cleanup();
    await mount(<ScriptsSheet onClose={() => undefined} />);
    expect(button('mi-script')).toBeTruthy();
    await click(button('mi-script'));
    expect(document.querySelector<HTMLTextAreaElement>('textarea[readonly]')!.value).toBe(FILE);
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
    expect(describeViolations(await audit())).toEqual([]);
    // Borrar pide confirmar.
    const del = () => document.querySelector<HTMLButtonElement>('button[aria-label^="Borrar"], button[aria-label^="Confirmar"]')!;
    await click(del());
    expect(loadSaved()).toHaveLength(1);
    expect(del().textContent).toContain('Toca otra vez');
    await click(del());
    expect(loadSaved()).toHaveLength(0);
    expect(text()).toContain('Se borró «mi-script»');
  });

  it('la vista previa llama a script_run con los valores del formulario y muestra la propuesta sin tocar el diseño', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await click(button('Rejilla numerada'));
    await flush();
    const before = s().doc;
    const pastBefore = s().past.length;
    await click(button('Vista previa'));
    await flush();
    expect(api.script.runs).toBe(1);
    expect(api.script.lastValues).toMatchObject({ cols: 4, rows: 3, size: 20 });
    expect(document.querySelector('[role="group"][aria-label="El script propone un cambio"]')).not.toBeNull();
    expect(button('Aplicar')).toBeTruthy();
    expect(s().doc).toBe(before);
    expect(s().past.length).toBe(pastBefore);
    expect(describeViolations(await audit())).toEqual([]);
    // Descartar no toca nada y vuelve al formulario.
    await click(button('Descartar'));
    expect(s().doc).toBe(before);
    expect(document.querySelector('[data-testid="script-params"]')).not.toBeNull();
  });

  it('la corrida lleva la cama del perfil que la tablet conoce (solo dos números) o null', async () => {
    useStore.setState({ devices: [{ ...FALLBACK_DEVICE, id: 'pc', bed: [410, 400] }], activeDeviceId: 'pc' });
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await click(button('Rejilla numerada'));
    await flush();
    await click(button('Vista previa'));
    await flush();
    expect(api.script.lastBed).toEqual([410, 400]);
    await click(button('Descartar'));
    useStore.setState({ devices: [], activeDeviceId: '' });
    await click(button('Vista previa'));
    await flush();
    expect(api.script.lastBed).toBeNull();
  });

  it('aplicar deja una sola entrada de historial «Script: nombre» y cierra la hoja', async () => {
    let closed = 0;
    await mount(<ScriptsSheet onClose={() => closed++} />);
    await click(button('Rejilla numerada'));
    await flush();
    const objects = s().doc.objects.length;
    const past = s().past.length;
    await click(button('Vista previa'));
    await flush();
    await click(button('Aplicar'));
    expect(closed).toBe(1);
    expect(s().past.length).toBe(past + 1);
    expect(s().doc.objects.length).toBeGreaterThan(objects);
    expect(s().past.at(-1)).toMatchObject({ label: 'history.script', params: { label: 'Rejilla numerada' } });
    await act(async () => s().undo());
    expect(s().doc.objects.length).toBe(objects);
  });

  it('si el diseño cambió mientras se veía la propuesta, aplicar no toca nada', async () => {
    let closed = 0;
    await mount(<ScriptsSheet onClose={() => closed++} />);
    await click(button('Rejilla numerada'));
    await flush();
    await click(button('Vista previa'));
    await flush();
    await act(async () => s().addObjects([rectObj('nuevo', 5, 5, 10, 10)]));
    const after = s().doc;
    await click(button('Aplicar'));
    expect(closed).toBe(0);
    expect(s().doc).toBe(after);
    expect(text()).toContain('caducó');
  });

  it('un error del script (con su línea) se muestra y no cambia el diseño', async () => {
    await mount(<ScriptsSheet onClose={() => undefined} />);
    await pickFile("tlaku.script({ name: 'Malo', run() {\n  nope();\n} });");
    await click(button('Leer parámetros'));
    await flush();
    const before = s().doc;
    await click(button('Vista previa'));
    await flush();
    const alert = document.querySelector('[role="alert"]')!;
    expect(alert.textContent).toContain('Línea 2');
    expect(s().doc).toBe(before);
  });

  it('en inglés los textos de la hoja salen en inglés', async () => {
    setLanguage('en');
    await mount(<ScriptsSheet onClose={() => undefined} />);
    expect(text()).toContain('Design scripts');
    expect(text()).toContain('Saved on this tablet');
    expect(text()).toContain('Open file');
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('se abre desde «Más» de la barra de la tablet', async () => {
    await mount(<TabletToolbar canUndo={false} canRedo={false} onUndo={() => undefined} onRedo={() => undefined} onTrace={() => undefined} />);
    await click(button('Más'));
    await click(button('Scripts'));
    expect(document.querySelector('.tablet-sheet--scripts')).not.toBeNull();
  });
});

describe('scripts guardados en la tablet', () => {
  it('respeta el tope de cantidad y de tamaño', () => {
    for (let i = 0; i < MAX_SAVED; i++) expect(saveSource(`s${i}`, `// ${i}`).ok).toBe(true);
    expect(saveSource('otro', '// x')).toEqual({ ok: false, reason: 'tooMany' });
    // Reemplazar uno existente sí se puede aunque la lista esté llena.
    expect(saveSource('s0', '// nuevo').ok).toBe(true);
    expect(loadSaved()).toHaveLength(MAX_SAVED);
    localStorage.clear();
    expect(saveSource('grande', `//${'x'.repeat(MAX_SCRIPT_BYTES)}`)).toEqual({ ok: false, reason: 'tooBig' });
    expect(saveSource('vacío', '  ')).toEqual({ ok: false, reason: 'empty' });
  });

  it('lo ilegible en el almacenamiento se ignora', () => {
    localStorage.setItem('tlaku.tablet.scripts.v1', '{no es json');
    expect(loadSaved()).toEqual([]);
    localStorage.setItem('tlaku.tablet.scripts.v1', JSON.stringify([{ id: 1 }, { id: 'a', name: 'n', source: 's', savedAt: 1 }]));
    expect(loadSaved()).toHaveLength(1);
  });
});
