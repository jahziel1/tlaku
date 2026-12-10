// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import type { Document } from '@/api/types';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { audit, cleanup, click, describeViolations, mount, press } from '@/test/dom';
import { handleRequest } from './handlers';
import { ProposalHost, summarizeDiff } from './ProposalHost';
import { useProposals } from './proposalStore';

HTMLCanvasElement.prototype.getContext = (() => null) as unknown as HTMLCanvasElement['getContext'];

const s = () => useStore.getState();
const doc = (n: number): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, n), layers: sampleLayers() });
const buttons = (label: string) => [...document.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label);
const button = (label: string) => buttons(label).at(-1)!;
const text = () => document.body.textContent ?? '';

beforeEach(() => {
  setApi(createMockApi({ latencyMs: 0 }));
  setLanguage('es');
  for (const tab of s().tabs.slice(1)) s().removeTab(tab.id);
  s().replaceDocument(doc(1), null);
  s().setPref('mcpLive', true);
  useStore.setState({ jobState: 'idle', jobOrigin: null, notices: [] });
  useProposals.setState({ open: [] });
});
afterEach(async () => {
  await cleanup();
  s().setPref('mcpLive', false);
});

/** Abre una propuesta de 3 objetos sobre el diseño de 1 y devuelve la respuesta que recibirá el agente. */
function propose() {
  return handleRequest({
    req: 1,
    method: 'propose_document',
    params: { tab_id: s().activeTabId, base_revision: s().revision, label: 'dos piezas más', document: doc(3), timeout_s: 120 },
  });
}

describe('ventana de la propuesta', () => {
  it('no se ve sin propuestas', async () => {
    await mount(<ProposalHost />);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('muestra la etiqueta del agente, lo que cambia y dos botones grandes en español', async () => {
    const answer = propose();
    await mount(<ProposalHost />);
    expect(document.querySelector('[role="dialog"]')).not.toBeNull();
    expect(text()).toContain('El agente propone un cambio');
    expect(text()).toContain('dos piezas más');
    expect(text()).toContain('2 objetos nuevos');
    expect(text()).toContain('No se envía nada a la máquina');
    expect(button('Aplicar')).toBeTruthy();
    expect(button('Descartar')).toBeTruthy();
    expect(document.querySelectorAll('canvas')).toHaveLength(2);
    expect(describeViolations(await audit())).toEqual([]);
    await click(button('Descartar'));
    expect((await answer).result).toEqual({ decision: 'discarded' });
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('el foco inicial está en Descartar y Esc descarta', async () => {
    const answer = propose();
    await mount(<ProposalHost />);
    expect(document.activeElement).toBe(button('Descartar'));
    await press('Escape');
    expect((await answer).result).toEqual({ decision: 'discarded' });
    expect(s().doc.objects).toHaveLength(1);
  });

  it('Aplicar cambia el diseño con una sola entrada de historial y responde applied', async () => {
    const answer = propose();
    await mount(<ProposalHost />);
    await click(button('Aplicar'));
    expect((await answer).result).toMatchObject({ decision: 'applied' });
    expect(s().doc.objects).toHaveLength(3);
    expect(s().past).toHaveLength(1);
    expect(s().past[0]).toMatchObject({ label: 'history.agent' });
  });

  it('en inglés los textos son otros', async () => {
    setLanguage('en');
    const answer = propose();
    await mount(<ProposalHost />);
    expect(text()).toContain('The agent proposes a change');
    expect(text()).toContain('2 new objects');
    expect(button('Apply')).toBeTruthy();
    await click(button('Discard'));
    await answer;
  });

  it('con un trabajo en curso desde la pestaña no se puede aplicar, pero sí descartar', async () => {
    const answer = propose();
    useStore.setState({ jobState: 'running', jobOrigin: { tabId: s().activeTabId } as never });
    await mount(<ProposalHost />);
    expect(button('Aplicar').disabled).toBe(true);
    expect(text()).toContain('trabajo en curso');
    await click(button('Descartar'));
    expect((await answer).result).toEqual({ decision: 'discarded' });
  });

  it('la frase de cambios cuenta nuevos, modificados y quitados, o dice que los objetos no cambian', () => {
    expect(summarizeDiff(1, 2, 3)).toBe('1 objeto nuevo, 2 objetos modificados, 3 objetos quitados');
    expect(summarizeDiff(0, 0, 0)).toContain('Los objetos no cambian');
  });
});
