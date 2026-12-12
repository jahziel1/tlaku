// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document } from '@/api/types';
import { commands } from '@/commands';
import { ProposalHost } from '@/features/mcpLive/ProposalHost';
import { useProposals } from '@/features/mcpLive/proposalStore';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { ScriptsDialog } from './ScriptsDialog';
import { INSPECT_DELAY_MS } from './scriptActions';
import { openScriptFile } from './scriptFiles';
import { initialScripts, openScriptsDialog, setScriptSource, useScripts } from './scriptsStore';

HTMLCanvasElement.prototype.getContext = (() => null) as unknown as HTMLCanvasElement['getContext'];

/** S2: parámetros del script (formulario), ejemplos incluidos, resaltado del editor y «Ajustar». */

const s = () => useStore.getState();
const doc = (n: number): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, n), layers: sampleLayers() });
const buttons = (label: string) => [...document.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label);
const button = (label: string) => buttons(label).at(-1)!;
const text = () => document.body.textContent ?? '';
const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 5))));
const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, INSPECT_DELAY_MS + 80))));
const textarea = () => document.querySelector('.script-editor__text') as HTMLTextAreaElement;

type Field = HTMLInputElement & HTMLTextAreaElement & HTMLSelectElement;
const labelled = (label: string): Field => {
  const l = [...document.querySelectorAll('label')].find((x) => x.textContent?.trim().startsWith(label));
  if (!l) throw new Error(`no hay un campo «${label}»`);
  return document.getElementById(l.htmlFor) as Field;
};
const setField = async (el: Field, value: string) => {
  const node: HTMLElement = el;
  const proto = node instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : node instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  await act(async () => {
    Object.getOwnPropertyDescriptor(proto, 'value')!.set!.call(el, value);
    el.dispatchEvent(new Event(node instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
  });
};
const blur = async (el: HTMLElement) => {
  await act(async () => {
    el.focus();
    el.blur();
  });
};

let api: MockApi;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(doc(1), null);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  useProposals.setState({ open: [] });
  useScripts.setState({ ...initialScripts(), open: false });
});
afterEach(async () => {
  await cleanup();
});

const mountAll = () =>
  mount(
    <>
      <ScriptsDialog />
      <ProposalHost />
    </>,
  );
const openDialog = async () => {
  await mountAll();
  await act(async () => commands.run('scripts.open'));
};
const preview = async () => {
  await click(button(document.documentElement.lang === 'en' || text().includes('Design scripts') ? 'Preview' : 'Vista previa'));
  await flush();
};
const loadExample = async (title: string) => {
  await click(button(title));
  await settle();
};

const ALL_TYPES = `tlaku.script({ api: 1, name: 'Todos', description: 'Los siete tipos.',
  params: {
    n: { type: 'number', label: 'Número', unit: 'mm', default: 2.5, min: 0, max: 10, step: 0.5 },
    i: { type: 'integer', label: 'Entero', default: 3, min: 1, max: 9 },
    t: { type: 'text', label: 'Texto libre', default: 'hola', max_length: 8 },
    l: { type: 'list', label: 'Lista', default: ['a', 'b'], max_items: 4 },
    b: { type: 'bool', label: 'Casilla', default: true },
    c: { type: 'choice', label: 'Opción', default: 'y', options: [{ value: 'x', label: 'Equis' }, { value: 'y', label: 'Ye' }] },
    y: { type: 'layer', label: 'Capa de trabajo', default: 'Corte' },
  },
  run(p) { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 5, h_mm: 5 }); } });`;

describe('formulario de parámetros', () => {
  it('un ejemplo arma el formulario con sus nueve campos y pasa axe', async () => {
    await openDialog();
    await loadExample('Rejilla numerada');
    const form = document.querySelector('[data-testid="script-params"]')!;
    expect(form).not.toBeNull();
    expect(form.querySelectorAll('input').length).toBe(9);
    expect(labelled('Columnas').value).toBe('4');
    expect(labelled('Lado').value).toBe('20');
    expect(text()).toContain('Lado (mm)');
    expect(labelled('Capa de corte').value).toBe('Corte');
    expect(textarea().value).toContain("name: 'Rejilla numerada'");
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('en inglés se usan los rótulos en inglés del script', async () => {
    setLanguage('en');
    await openDialog();
    await loadExample('Numbered grid');
    expect(labelled('Columns').value).toBe('4');
    expect(text()).toContain('Side (mm)');
    expect(text()).toContain('Parameters');
    expect(document.querySelector('[data-testid="script-params"]')!.textContent).not.toContain('Columnas');
  });

  it('los siete tipos tienen su campo, accesible, con su valor por omisión', async () => {
    await openDialog();
    setScriptSource(ALL_TYPES);
    await settle();
    expect(labelled('Número (mm)').value).toBe('2.5');
    expect(labelled('Entero').value).toBe('3');
    expect(labelled('Texto libre').value).toBe('hola');
    expect(labelled('Texto libre').maxLength).toBe(8);
    expect(labelled('Lista').value).toBe('a\nb');
    expect(text()).toContain('Elementos: 2 (máximo 4)');
    expect(labelled('Casilla').checked).toBe(true);
    expect(labelled('Opción').value).toBe('y');
    expect([...labelled('Opción').options].map((o) => o.textContent)).toEqual(['Equis', 'Ye']);
    expect(labelled('Capa de trabajo').value).toBe('Corte');
    expect(document.querySelector('datalist')).not.toBeNull();
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('los valores llegan al script ya acotados, y la lista es una línea por elemento', async () => {
    await openDialog();
    setScriptSource(ALL_TYPES);
    await settle();
    await setField(labelled('Número'), '99');
    await blur(labelled('Número'));
    expect(labelled('Número').value).toBe('10');
    await setField(labelled('Entero'), '4.6');
    await blur(labelled('Entero'));
    expect(labelled('Entero').value).toBe('5');
    await setField(labelled('Lista'), 'uno\n\ndos\ntres');
    await setField(labelled('Opción'), 'x');
    await click(labelled('Casilla'));
    await setField(labelled('Capa de trabajo'), 'Marcado');
    await preview();
    expect(api.script.lastValues).toEqual({ n: 10, i: 5, t: 'hola', l: ['uno', 'dos', 'tres'], b: false, c: 'x', y: 'Marcado' });
  });

  it('«Valores originales» vuelve a los valores por omisión', async () => {
    await openDialog();
    await loadExample('Rejilla numerada');
    await setField(labelled('Columnas'), '9');
    await click(button('Valores originales'));
    expect(labelled('Columnas').value).toBe('4');
  });

  it('los valores se recuerdan por script durante la sesión', async () => {
    await openDialog();
    await loadExample('Rejilla numerada');
    await setField(labelled('Columnas'), '7');
    await loadExample('Texto en círculo');
    expect(textarea().value).toContain("name: 'Texto en círculo'");
    expect(labelled('Texto').value).toBe('GRACIAS POR VENIR');
    await setField(labelled('Texto'), 'HOLA');
    await loadExample('Rejilla numerada');
    expect(labelled('Columnas').value).toBe('7');
    await loadExample('Texto en círculo');
    expect(labelled('Texto').value).toBe('HOLA');
    // También al cerrar y volver a abrir el diálogo.
    await act(async () => useScripts.setState({ open: false }));
    await act(async () => openScriptsDialog());
    expect(labelled('Texto').value).toBe('HOLA');
  });

  it('«Vista previa» manda los valores del formulario y el historial usa el nombre del idioma', async () => {
    setLanguage('en');
    await openDialog();
    await loadExample('Numbered grid');
    await setField(labelled('Columns'), '6');
    await preview();
    expect(api.script.lastValues).toMatchObject({ cols: 6, rows: 3, size: 20 });
    await click(button('Apply'));
    await flush();
    expect(s().past[0]).toMatchObject({ label: 'history.script', params: { label: 'Numbered grid' } });
  });

  it('«Vista previa» sin esperar a que se lea el formulario lo lee primero', async () => {
    await openDialog();
    await click(button('Rejilla numerada'));
    await preview();
    expect(api.script.inspects).toBe(1);
    expect(api.script.lastValues).toMatchObject({ cols: 4, rows: 3 });
  });

  it('al editar el código, el formulario se vuelve a leer con retardo', async () => {
    await openDialog();
    await settle();
    expect(api.script.inspects).toBe(1);
    setScriptSource(ALL_TYPES);
    await flush();
    expect(api.script.inspects).toBe(1);
    await settle();
    expect(api.script.inspects).toBe(2);
    expect(document.querySelectorAll('[data-testid="script-params"] label').length).toBeGreaterThanOrEqual(7);
    expect(api.script.runs).toBe(0);
  });

  it('un código que no se puede leer lo dice sin tapar el editor ni marcar un error del script', async () => {
    await openDialog();
    setScriptSource('1 + 1');
    await settle();
    expect(text()).toContain('No se pudieron leer los parámetros');
    expect(textarea()).not.toBeNull();
    expect(useScripts.getState().error).toBeNull();
  });

  it('un script de un archivo no se lee solo: pide «Leer parámetros»', async () => {
    await api.writeSettingsBackup({ path: '/tmp/ajeno.tlakuscript', text: ALL_TYPES });
    await mountAll();
    await act(async () => void (await openScriptFile('/tmp/ajeno.tlakuscript')));
    await settle();
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
    expect(document.querySelector('[data-testid="script-params"]')).toBeNull();
    await click(button('Leer parámetros'));
    await flush();
    expect(api.script).toMatchObject({ inspects: 1, runs: 0 });
    expect(labelled('Entero').value).toBe('3');
  });
});

describe('«Ajustar» y ejemplos', () => {
  it('«Ajustar» descarta la propuesta, conserva los valores y lleva el foco al formulario', async () => {
    await openDialog();
    await loadExample('Rejilla numerada');
    await setField(labelled('Filas'), '5');
    await preview();
    expect(text()).toContain('El script propone un cambio');
    expect(buttons('Ajustar')).toHaveLength(1);
    await click(button('Ajustar'));
    await flush();
    expect(useProposals.getState().open).toHaveLength(0);
    expect(s().doc.objects).toHaveLength(1);
    expect(s().past).toHaveLength(0);
    expect(labelled('Filas').value).toBe('5');
    expect(document.querySelector('[data-testid="script-params"]')!.contains(document.activeElement)).toBe(true);
    // Y vuelve a calcular con ese valor.
    await preview();
    expect(api.script.runs).toBe(2);
    expect(api.script.lastValues).toMatchObject({ rows: 5 });
  });

  it('una propuesta del agente no tiene «Ajustar»', async () => {
    await mountAll();
    await act(async () => {
      useProposals.setState({ open: [{ id: 1, source: 'agent', tabId: s().activeTabId, label: 'x', baseRevision: 0, document: doc(2), timeoutS: 60, settle: () => {} }] });
    });
    expect(buttons('Ajustar')).toHaveLength(0);
    expect(buttons('Descartar')).toHaveLength(1);
  });

  it('cargar un ejemplo sobre un código con cambios pide una segunda pulsación', async () => {
    await openDialog();
    setScriptSource('// mi código a medias\n');
    await click(button('Rejilla numerada'));
    expect(textarea().value).toContain('mi código a medias');
    expect(text()).toContain('cambios sin guardar');
    await click(button('Rejilla numerada'));
    await settle();
    expect(textarea().value).toContain("name: 'Rejilla numerada'");
    expect(text()).not.toContain('cambios sin guardar');
  });

  it('el editor pinta el resaltado detrás del texto, sin sacarlo del campo nativo', async () => {
    await openDialog();
    const layer = document.querySelector('[data-testid="script-highlight"]')!;
    expect(layer.parentElement!.getAttribute('aria-hidden')).toBe('true');
    expect(layer.querySelectorAll('.hl-keyword').length).toBeGreaterThan(0);
    expect(layer.querySelectorAll('.hl-string').length).toBeGreaterThan(0);
    expect(layer.querySelectorAll('.hl-comment').length).toBeGreaterThan(0);
    expect(layer.textContent!.replace(/\n$/, '')).toBe(textarea().value);
    setScriptSource('const n = 42;');
    await flush();
    expect(layer.querySelector('.hl-number')?.textContent).toBe('42');
  });
});
