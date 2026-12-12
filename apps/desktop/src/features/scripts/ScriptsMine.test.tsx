// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sanitizeMineName } from '@/api/mock/script';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document } from '@/api/types';
import { commands } from '@/commands';
import { ProposalHost } from '@/features/mcpLive/ProposalHost';
import { useProposals } from '@/features/mcpLive/proposalStore';
import { setLanguage } from '@/i18n';
import { FALLBACK_DEVICE } from '@/lib/device';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { activeBedMm } from './bedMm';
import { ScriptsDialog } from './ScriptsDialog';
import { exportMine, importToMine, refreshMine } from './mineActions';
import { initialScripts, setScriptSource, useScripts } from './scriptsStore';

HTMLCanvasElement.prototype.getContext = (() => null) as unknown as HTMLCanvasElement['getContext'];

const s = () => useStore.getState();
const doc = (): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, 1), layers: sampleLayers() });
const buttons = (label: string) => [...document.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label || b.getAttribute('aria-label') === label);
const button = (label: string) => buttons(label).at(-1)!;
const text = () => document.body.textContent ?? '';
const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 5))));

const CODE = "tlaku.script({ api: 1, name: 'Ajeno', run() { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 5, h_mm: 5 }); } });";

let api: MockApi;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(doc(), null);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  useProposals.setState({ open: [] });
  useScripts.setState({ ...initialScripts(), open: false });
});
afterEach(async () => {
  await cleanup();
});

const openDialog = async () => {
  await mount(
    <>
      <ScriptsDialog />
      <ProposalHost />
    </>,
  );
  await act(async () => commands.run('scripts.open'));
  await flush();
};

const nameInput = () => document.querySelector<HTMLInputElement>('.scripts__mine-save input')!;
const typeName = async (value: string) => {
  const input = nameInput();
  await act(async () => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    set.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
};

describe('Mis scripts', () => {
  it('empieza vacío, con su aviso, y pasa la revisión de accesibilidad', async () => {
    await openDialog();
    expect(text()).toContain('Mis scripts');
    expect(text()).toContain('Todavía no guardaste ninguno');
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('guarda el código del editor con un nombre saneado y lo lista', async () => {
    await openDialog();
    setScriptSource(CODE);
    await typeName('../../Llaveros');
    await click(button('Guardar en Mis scripts'));
    await flush();
    // Sin rutas: «..» y «/» no llegan al nombre.
    expect(useScripts.getState().mine.map((m) => m.name)).toEqual(['_.._Llaveros']);
    expect(useScripts.getState().mineName).toBe('_.._Llaveros');
    expect(api.script.mine.size).toBe(1);
    expect(s().notices.some((n) => n.text.includes('Guardado en Mis scripts'))).toBe(true);
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('abrir uno de Mis scripts lo carga como código ajeno: no lo inspecciona ni lo ejecuta', async () => {
    await api.scriptMineSave({ name: 'Ajeno', source: CODE });
    await openDialog();
    await click(button('Abrir «Ajeno»'));
    await flush();
    expect((document.querySelector('textarea') as HTMLTextAreaElement).value).toContain('Ajeno');
    expect(text()).toContain('Revisa el código antes de ejecutarlo');
    expect(text()).toContain('Leer parámetros');
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
    expect(useScripts.getState()).toMatchObject({ fromFile: true, autoInspect: false, mineName: 'Ajeno' });
    expect(s().doc.objects).toHaveLength(1);
    expect(s().past).toHaveLength(0);
  });

  it('borrar pide una segunda pulsación', async () => {
    await api.scriptMineSave({ name: 'Uno', source: CODE });
    await api.scriptMineSave({ name: 'Dos', source: CODE });
    await openDialog();
    await click(button('Borrar «Uno»'));
    await flush();
    expect(api.script.mine.size).toBe(2);
    expect(text()).toContain('otra vez para quitar «Uno»');
    await click(button('Borrar «Uno»'));
    await flush();
    expect([...api.script.mine.keys()]).toEqual(['Dos']);
    expect(useScripts.getState().mine.map((m) => m.name)).toEqual(['Dos']);
  });

  it('reemplazar uno que ya existe también pide una segunda pulsación; Cancelar lo deja como estaba', async () => {
    await api.scriptMineSave({ name: 'Uno', source: '// viejo' });
    await openDialog();
    setScriptSource(CODE);
    await typeName('uno');
    await click(button('Guardar en Mis scripts'));
    await flush();
    expect(text()).toContain('Ya hay un script «uno»');
    expect(await api.scriptMineLoad({ name: 'Uno' })).toBe('// viejo');
    await click(button('Cancelar'));
    await flush();
    expect(text()).not.toContain('Ya hay un script');
    await click(button('Guardar en Mis scripts'));
    await click(button('Guardar en Mis scripts'));
    await flush();
    expect(await api.scriptMineLoad({ name: 'uno' })).toBe(CODE);
  });

  it('un código de más de 64 KiB no cabe y se avisa', async () => {
    await openDialog();
    setScriptSource('a'.repeat(64 * 1024 + 1));
    await typeName('grande');
    await click(button('Guardar en Mis scripts'));
    await flush();
    expect(api.script.mine.size).toBe(0);
    expect(s().notices.some((n) => n.text.includes('64 KiB'))).toBe(true);
  });

  it('exportar e importar pasan por un archivo y lo importado no se carga ni se ejecuta', async () => {
    await api.scriptMineSave({ name: 'Viaje', source: CODE });
    await refreshMine();
    expect(await exportMine('Viaje')).toBe(true);
    // En el modo simulado «Importar» vuelve a elegir lo último que se exportó.
    await api.scriptMineDelete({ name: 'Viaje' });
    expect(await importToMine()).toBe(true);
    expect(await api.scriptMineLoad({ name: 'Viaje' })).toBe(CODE);
    expect(useScripts.getState().source).toBe('');
    expect(api.script).toMatchObject({ inspects: 0, runs: 0 });
  });

  it('los nombres en inglés son otros', async () => {
    setLanguage('en');
    await openDialog();
    expect(text()).toContain('My scripts');
    expect(button('Save to My scripts')).toBeTruthy();
  });

  it('el mock sanea los nombres como Rust', () => {
    for (const raw of ['../fuera', 'a/b', 'a\\b', 'C:\\x', '.oculto', 'fin.', 'con', 'x.TLAKUSCRIPT', '  hola  ']) {
      const name = sanitizeMineName(raw)!;
      expect(name).not.toMatch(/[/\\:]/);
      expect(name.startsWith('.')).toBe(false);
    }
    expect(sanitizeMineName('x.TLAKUSCRIPT')).toBe('x');
    expect(sanitizeMineName('con')).toBe('_con');
    expect(sanitizeMineName('..')).toBeNull();
    expect(sanitizeMineName('   ')).toBeNull();
    expect(sanitizeMineName('x'.repeat(300))).toHaveLength(80);
  });
});

describe('tamaño de la cama para los scripts', () => {
  it('es la cama del perfil activo y solo esos dos números', () => {
    useStore.setState({ devices: [{ ...FALLBACK_DEVICE, id: 'a', bed: [400, 415] }], activeDeviceId: 'a' });
    expect(activeBedMm()).toEqual([400, 415]);
  });

  it('sin perfil es null', () => {
    useStore.setState({ devices: [], activeDeviceId: '' });
    expect(activeBedMm()).toBeNull();
  });

  it('la Vista previa se la manda al motor', async () => {
    useStore.setState({ devices: [{ ...FALLBACK_DEVICE, id: 'a', bed: [300, 200] }], activeDeviceId: 'a' });
    await openDialog();
    await click(button('Vista previa'));
    await flush();
    expect(api.script.lastBed).toEqual([300, 200]);
    await click(button('Descartar'));
    await flush();
    useStore.setState({ devices: [], activeDeviceId: '' });
    await click(button('Vista previa'));
    await flush();
    expect(api.script.lastBed).toBeNull();
  });
});
