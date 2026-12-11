// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document } from '@/api/types';
import { commands } from '@/commands';
import { expireStaleProposals } from '@/features/mcpLive/handlers';
import { ProposalHost } from '@/features/mcpLive/ProposalHost';
import { useProposals } from '@/features/mcpLive/proposalStore';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { ScriptsDialog } from './ScriptsDialog';
import { openScriptFile } from './scriptFiles';
import { setScriptSource, useScripts } from './scriptsStore';

HTMLCanvasElement.prototype.getContext = (() => null) as unknown as HTMLCanvasElement['getContext'];

const s = () => useStore.getState();
const doc = (n: number): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, n), layers: sampleLayers() });
const buttons = (label: string) => [...document.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label);
const button = (label: string) => buttons(label).at(-1)!;
const text = () => document.body.textContent ?? '';
const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 5))));

let api: MockApi;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(doc(1), null);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  useProposals.setState({ open: [] });
  useScripts.setState({ open: false, source: '', fileName: null, running: false, error: null, result: null, fromFile: false });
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
  await click(button('Vista previa'));
  await flush();
};

describe('diálogo de scripts', () => {
  it('se abre con un script de ejemplo y no ejecuta nada por abrirse', async () => {
    await openDialog();
    expect(document.querySelector('[role="dialog"]')).not.toBeNull();
    expect(text()).toContain('Scripts de diseño');
    expect((document.querySelector('textarea') as HTMLTextAreaElement).value).toContain('tlaku.script(');
    expect(api.script).toEqual({ inspects: 0, runs: 0 });
    expect(describeViolations(await audit())).toEqual([]);
  });

  it('los textos en inglés son otros', async () => {
    setLanguage('en');
    await openDialog();
    expect(text()).toContain('Design scripts');
    expect(button('Preview')).toBeTruthy();
  });

  it('Aplicar es una sola entrada de historial y Deshacer la quita; el diálogo se cierra', async () => {
    await openDialog();
    await preview();
    expect(api.script.runs).toBe(1);
    expect(text()).toContain('El script propone un cambio');
    expect(document.querySelector('textarea')).toBeNull();
    await click(button('Aplicar'));
    await flush();
    expect(s().doc.objects).toHaveLength(3);
    expect(s().past).toHaveLength(1);
    expect(s().past[0]).toMatchObject({ label: 'history.script', params: { label: 'Rectángulo de ejemplo' } });
    expect(useScripts.getState().open).toBe(false);
    await act(async () => s().undo());
    expect(s().doc.objects).toHaveLength(1);
  });

  it('Descartar no cambia nada y devuelve el diálogo con su código', async () => {
    await openDialog();
    await preview();
    await click(button('Descartar'));
    await flush();
    expect(s().doc.objects).toHaveLength(1);
    expect(s().past).toHaveLength(0);
    expect(document.querySelector('textarea')).not.toBeNull();
  });

  it('si el diseño cambia mientras se decide, la propuesta caduca sin aplicar nada', async () => {
    await openDialog();
    await preview();
    s().replaceDocument(doc(2), null);
    await act(async () => expireStaleProposals());
    await flush();
    expect(useProposals.getState().open).toHaveLength(0);
    expect(s().doc.objects).toHaveLength(2);
    expect(s().past).toHaveLength(0);
    expect(s().notices.some((n) => n.text.includes('caducó'))).toBe(true);
  });

  it('con un trabajo en curso desde la pestaña no se puede aplicar', async () => {
    await openDialog();
    await preview();
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: s().activeTabId } as never });
    await flush();
    expect(button('Aplicar').disabled).toBe(true);
    await click(button('Descartar'));
    await flush();
    expect(s().doc.objects).toHaveLength(1);
  });

  it('un error con línea se marca en el editor y el diseño no cambia', async () => {
    await openDialog();
    setScriptSource("tlaku.script({\n  api: 1,\n  name: 'x',\n  run() {\n    nope();\n  },\n});\n");
    await flush();
    await preview();
    expect(text()).toContain('Línea 5');
    expect(document.querySelector('[data-testid="script-error-band"]')).not.toBeNull();
    expect(document.querySelector('.script-editor__no--error')?.textContent).toBe('5');
    expect(document.querySelector('textarea')?.getAttribute('aria-invalid')).toBe('true');
    expect(useProposals.getState().open).toHaveLength(0);
    expect(s().past).toHaveLength(0);
  });

  it('un archivo sin tlaku.script da su error y nada cambia', async () => {
    await openDialog();
    setScriptSource('1 + 1');
    await flush();
    await preview();
    expect(text()).toContain('no define ningún script');
    expect(s().doc.objects).toHaveLength(1);
  });

  it('abrir un .tlakuscript solo lo carga con el aviso de revisarlo: no lo ejecuta', async () => {
    await api.writeSettingsBackup({ path: '/tmp/malo.tlakuscript', text: "tlaku.script({ api: 1, name: 'Ajeno', run() { tlaku.ops.addShape({}); } });" });
    await mountAll();
    await act(async () => void (await openScriptFile('/tmp/malo.tlakuscript')));
    await flush();
    expect((document.querySelector('textarea') as HTMLTextAreaElement).value).toContain('Ajeno');
    expect(text()).toContain('Revisa el código antes de ejecutarlo');
    expect(api.script).toEqual({ inspects: 0, runs: 0 });
    expect(s().doc.objects).toHaveLength(1);
    expect(s().past).toHaveLength(0);
  });

  it('aplicar un script no hace ninguna llamada a la máquina', async () => {
    const calls: string[] = [];
    setApi(
      new Proxy(api, {
        get: (target, key) => {
          const value = (target as unknown as Record<string | symbol, unknown>)[key];
          return typeof value === 'function'
            ? (...args: unknown[]) => {
                calls.push(String(key));
                return (value as (...a: unknown[]) => unknown).apply(target, args);
              }
            : value;
        },
      }),
    );
    await openDialog();
    await preview();
    await click(button('Aplicar'));
    await flush();
    expect(s().doc.objects).toHaveLength(3);
    expect(calls).toContain('scriptRun');
    expect(calls.filter((c) => /^(connect|disconnect|send|start|jog|home|frame|laser|pause|resume|stop|unlock|reset|machine|run)/i.test(c))).toEqual([]);
    expect(api.machine.connected).toBe(false);
    expect(s().jobState).toBe('idle');
  });
});
