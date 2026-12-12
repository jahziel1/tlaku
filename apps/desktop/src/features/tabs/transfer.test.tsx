// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import type { Document } from '@/api/types';
import { commands } from '@/commands';
import { CanvasView } from '@/features/canvas';
import { clearGesture } from '@/features/canvas/interaction';
import { rectObj } from '@/features/canvas/testUtil';
import { usePrompts } from '@/features/history/prompt';
import { setLanguage, t } from '@/i18n';
import { makeLayer } from '@/lib/layers';
import { worldToScreen } from '@/lib/viewport';
import { tabViews, useStore } from '@/store';
import { emptyDocument } from '@/store/document';
import { cleanup, click, mount } from '@/test/dom';
import { resetTabs } from '@/test/tabs';
import { TabBar } from './TabBar';
import { pickTabAndSend, tabIdAt, useTabDrop } from './transfer';

const s = () => useStore.getState();

const docOf = (objects: Document['objects'], layers: Document['layers']): Document => ({ ...emptyDocument(), objects, layers });
const RED = makeLayer('#ff0000', 'Rojo', { speed: 777 });

/** Dos pestañas: A (con dos rectángulos rojos, uno bloqueado) y B (vacía, sin la capa roja). Queda activa A. */
function twoTabs(): { a: string; b: string } {
  s().openInTab(docOf([rectObj('r1', 0, 0, 10, 10), rectObj('r2', 20, 0, 30, 10), rectObj('lock', 40, 0, 50, 10, { locked: true })], [RED]), '/p/a.tlaku');
  const a = s().activeTabId;
  s().openInTab(docOf([], []), '/p/b.tlaku');
  const b = s().activeTabId;
  s().activateTab(a);
  s().clearHistory();
  return { a, b };
}

const docIn = (id: string): Document => tabViews(s()) && (id === s().activeTabId ? s().doc : s().tabs.find((e) => e.id === id)!.data!.doc);
const pastIn = (id: string): number => (id === s().activeTabId ? s().past.length : s().tabs.find((e) => e.id === id)!.data!.past.length);

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  setLanguage('es');
  setApi(createMockApi({ latencyMs: 0 }), 'mock');
  resetTabs();
  for (const n of s().notices) s().dismissNotice(n.id);
});

afterEach(async () => {
  while (usePrompts.getState().current) usePrompts.getState().answer(usePrompts.getState().current!.cancelId);
  await cleanup();
  clearGesture();
  useTabDrop.getState().set(null, false);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('mandar objetos a otra pestaña (store)', () => {
  it('copiar: llegan al mismo lugar con la capa y sus ajustes, quedan seleccionados y el origen no cambia', () => {
    const { a, b } = twoTabs();
    const before = s().doc;
    const made = s().sendObjectsToTab(['r1', 'r2'], b);
    expect(made).toHaveLength(2);
    // Cambia a la pestaña de destino con las copias seleccionadas.
    expect(s().activeTabId).toBe(b);
    expect(s().selectedIds).toEqual(made);
    expect(s().doc.objects.map((o) => o.layer)).toEqual(['#ff0000', '#ff0000']);
    expect(s().doc.objects[0]!.transform).toEqual(before.objects[0]!.transform);
    // Las capas que no existían se crean con los ajustes de origen.
    expect(s().doc.layers.find((l) => l.color === '#ff0000')?.speed).toBe(777);
    // El origen quedó intacto y sin historial nuevo.
    expect(docIn(a)).toBe(before);
    expect(pastIn(a)).toBe(0);
  });

  it('en el destino es UN paso de deshacer; deshacer lo quita', () => {
    const { b } = twoTabs();
    s().sendObjectsToTab(['r1', 'r2'], b);
    expect(s().past).toHaveLength(1);
    expect(s().past[0]!.label).toBe('history.sendToTab');
    s().undo();
    expect(s().doc.objects).toHaveLength(0);
    expect(s().doc.layers).toHaveLength(0);
  });

  it('una capa que ya existe en el destino se respeta (no se duplica ni se pisa)', () => {
    const { b } = twoTabs();
    s().activateTab(b);
    s().applyDocChange('history.paste', (d) => ({ ...d, layers: [{ ...RED, speed: 111 }] }));
    s().activateTab(s().tabs[0]!.id);
    s().sendObjectsToTab(['r1'], b);
    expect(s().doc.layers.filter((l) => l.color === '#ff0000')).toHaveLength(1);
    expect(s().doc.layers[0]!.speed).toBe(111);
  });

  it('los ids que chocan en el destino se renuevan', () => {
    const { b } = twoTabs();
    s().sendObjectsToTab(['r1'], b);
    s().activateTab(s().tabs[0]!.id);
    s().sendObjectsToTab(['r1'], b);
    const ids = s().doc.objects.map((o) => o.id);
    expect(new Set(ids).size).toBe(2);
  });

  it('mover: sale del origen (un paso aparte, deshacible) y llega al destino (otro, deshacible); los bloqueados se quedan', () => {
    const { a, b } = twoTabs();
    s().select(['r1', 'lock']);
    const made = s().sendObjectsToTab(['r1', 'lock'], b, { move: true });
    expect(made).toHaveLength(1);
    expect(s().activeTabId).toBe(b);
    expect(docIn(b).objects).toHaveLength(1);
    expect(docIn(a).objects.map((o) => o.id)).toEqual(['r2', 'lock']);
    expect(pastIn(a)).toBe(1);
    expect(pastIn(b)).toBe(1);
    // Deshacer en el destino quita la copia; en el origen devuelve el objeto.
    s().undo();
    expect(s().doc.objects).toHaveLength(0);
    s().activateTab(a);
    s().undo();
    expect(s().doc.objects.map((o) => o.id)).toEqual(['r1', 'r2', 'lock']);
  });

  it('mover solo bloqueados no hace nada; el destino activo o inexistente tampoco', () => {
    const { a, b } = twoTabs();
    expect(s().sendObjectsToTab(['lock'], b, { move: true })).toBeNull();
    expect(s().sendObjectsToTab(['r1'], a)).toBeNull();
    expect(s().sendObjectsToTab(['r1'], 'no-existe')).toBeNull();
    expect(s().sendObjectsToTab([], b)).toBeNull();
    expect(s().activeTabId).toBe(a);
    expect(pastIn(a)).toBe(0);
  });

  it('copiar un bloqueado lo deja desbloqueado en el destino; el portapapeles no se toca', () => {
    const { b } = twoTabs();
    s().copyObjects(['r2']);
    const clip = s().clipboard;
    s().sendObjectsToTab(['lock'], b);
    expect(s().doc.objects[0]!.locked).toBe(false);
    expect(s().clipboard).toBe(clip);
  });
});

describe('Copiar / Mover a la pestaña… (teclado y menú)', () => {
  it('los comandos se desactivan con una sola pestaña, sin selección o con solo bloqueados al mover', () => {
    expect(commands.availability('tabs.copyTo', s())).toBe('tabs.reason.onlyOne');
    twoTabs();
    expect(commands.availability('tabs.copyTo', s())).toBe('tabs.reason.noSelection');
    s().select(['lock']);
    expect(commands.availability('tabs.copyTo', s())).toBe(true);
    expect(commands.availability('tabs.moveTo', s())).toBe('reason.locked');
    s().select(['r1']);
    expect(commands.availability('tabs.moveTo', s())).toBe(true);
  });

  it('«Copiar la selección a la pestaña…» pregunta, copia y avisa; cancelar no hace nada', async () => {
    const { a, b } = twoTabs();
    s().select(['r1']);
    const done = pickTabAndSend(false);
    await vi.waitFor(() => expect(usePrompts.getState().current).not.toBeNull());
    const asked = usePrompts.getState().current!;
    expect(asked.title).toBe('Copiar la selección a la pestaña…');
    expect(asked.choices.map((c) => c.id)).toEqual([b, 'cancel']);
    usePrompts.getState().answer('cancel');
    expect(await done).toBe(false);
    expect(s().activeTabId).toBe(a);

    const again = pickTabAndSend(false);
    await vi.waitFor(() => expect(usePrompts.getState().current).not.toBeNull());
    usePrompts.getState().answer(b);
    expect(await again).toBe(true);
    expect(s().activeTabId).toBe(b);
    expect(s().doc.objects).toHaveLength(1);
    expect(s().notices.some((n) => n.text.includes('Copiado a'))).toBe(true);
  });

  it('«Mover la selección a la pestaña…» quita del origen', async () => {
    const { a, b } = twoTabs();
    s().select(['r2']);
    const done = pickTabAndSend(true);
    await vi.waitFor(() => expect(usePrompts.getState().current).not.toBeNull());
    usePrompts.getState().answer(b);
    expect(await done).toBe(true);
    expect(docIn(a).objects.map((o) => o.id)).toEqual(['r1', 'lock']);
    expect(s().notices.some((n) => n.text.includes('Movido a'))).toBe(true);
  });

  it('el menú de una pestaña ofrece copiar o mover aquí la selección (apagado en la pestaña activa)', async () => {
    const { a, b } = twoTabs();
    s().select(['r1']);
    await mount(<TabBar />);
    const tab = (id: string) => document.querySelector<HTMLElement>(`[data-tab-id="${id}"]`)!;
    const open = async (id: string) => {
      await act(async () => {
        tab(id).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
      });
    };
    const item = (label: string) => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((e) => e.textContent === label)!;

    await open(a);
    expect(item('Copiar aquí la selección').getAttribute('aria-disabled')).toBe('true');
    expect(item('Mover aquí la selección').getAttribute('aria-disabled')).toBe('true');
    await act(async () => {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });

    await open(b);
    expect(item('Copiar aquí la selección').getAttribute('aria-disabled')).toBeNull();
    await click(item('Copiar aquí la selección'));
    expect(s().activeTabId).toBe(b);
    expect(s().doc.objects).toHaveLength(1);
  });

  it('los textos salen en inglés', () => {
    setLanguage('en');
    expect(t('tabs.cmd.copyTo')).toBe('Copy selection to tab…');
    expect(t('tabs.drop.copy', { name: 'a' })).toBe('Release to copy to “a” (Shift: move)');
    expect(t('tabs.drop.copy', { name: 'a' })).not.toBe('Soltar para copiar a «a» (Mayús: mover)');
  });
});

describe('arrastrar la selección del lienzo hasta una pestaña', () => {
  /** Monta barra y lienzo; las coordenadas son las del lienzo (jsdom no maqueta: todo mide 0). */
  async function setup() {
    const ids = twoTabs();
    s().select(['r1']);
    useStore.setState({ zoom: 1, panX: 0, panY: 0, viewport: { width: 800, height: 600 }, activeTool: 'select', autoFit: false });
    await mount(
      <>
        <TabBar />
        <CanvasView />
      </>,
    );
    const area = document.querySelector<HTMLElement>('#canvas-main')!;
    const tabEl = (id: string) => document.querySelector<HTMLElement>(`[data-tab-id="${id}"]`)!;
    // Pestaña bajo el puntero: la que se haya fijado; el lienzo, nada.
    let under: HTMLElement | null = null;
    document.elementFromPoint = ((): Element | null => under) as typeof document.elementFromPoint;
    const fire = (type: string, x: number, y: number, init: Record<string, unknown> = {}) =>
      act(async () => {
        area.dispatchEvent(Object.assign(new Event(type, { bubbles: true, cancelable: true }), { pointerId: 1, pointerType: 'mouse', clientX: x, clientY: y, button: 0, buttons: 1, shiftKey: false, altKey: false, ctrlKey: false, metaKey: false, ...init }));
      });
    // Un punto dentro de r1 (5, 5 mm), en pantalla.
    const [gx, gy] = worldToScreen({ zoom: 1, panX: 0, panY: 0 }, [5, 5]);
    return { ...ids, area, gx, gy, tabEl, over: (el: HTMLElement | null) => (under = el), fire };
  }

  it('al pasar sobre otra pestaña se resalta; soltar copia la selección ahí y cambia a esa pestaña', async () => {
    const { a, b, gx, gy, tabEl, over, fire } = await setup();
    // r1 ocupa (0..10, 0..10) mm: se agarra en su interior (el lienzo mapea mm a px con Y hacia arriba).
    await fire('pointerdown', gx, gy);
    await fire('pointermove', gx + 60, gy);
    over(tabEl(b));
    await fire('pointermove', gx + 70, gy);
    expect(useTabDrop.getState().over).toBe(b);
    expect(tabEl(b).dataset.drop).toBe('copy');
    await fire('pointerup', gx + 70, gy);
    expect(s().activeTabId).toBe(b);
    expect(s().doc.objects).toHaveLength(1);
    expect(s().selectedIds).toHaveLength(1);
    expect(docIn(a).objects.map((o) => o.id)).toEqual(['r1', 'r2', 'lock']);
    expect(useTabDrop.getState().over).toBeNull();
  });

  it('con Mayús, soltar sobre la pestaña mueve; soltar fuera de la barra solo mueve el objeto', async () => {
    const { a, b, gx, gy, tabEl, over, fire } = await setup();
    // Soltar en el propio lienzo: es un movimiento normal dentro del documento.
    await fire('pointerdown', gx, gy);
    await fire('pointermove', gx + 60, gy);
    await fire('pointerup', gx + 60, gy);
    expect(s().activeTabId).toBe(a);
    expect(s().doc.objects.find((o) => o.id === 'r1')!.transform[4]).not.toBe(0);
    s().undo();
    // Ahora con Mayús sobre la pestaña.
    await fire('pointerdown', gx, gy);
    await fire('pointermove', gx + 60, gy);
    over(tabEl(b));
    await fire('pointermove', gx + 70, gy, { shiftKey: true });
    expect(tabEl(b).dataset.drop).toBe('move');
    await fire('pointerup', gx + 70, gy, { shiftKey: true });
    expect(s().activeTabId).toBe(b);
    expect(docIn(a).objects.map((o) => o.id)).toEqual(['r2', 'lock']);
  });

  it('soltar sobre la pestaña activa o cancelar no manda nada', async () => {
    const { a, b, gx, gy, tabEl, over, fire } = await setup();
    await fire('pointerdown', gx, gy);
    await fire('pointermove', gx + 60, gy);
    over(tabEl(a)); // la activa no cuenta
    await fire('pointermove', gx + 70, gy);
    expect(useTabDrop.getState().over).toBeNull();
    over(tabEl(b));
    await fire('pointermove', gx + 80, gy);
    expect(useTabDrop.getState().over).toBe(b);
    await fire('pointercancel', gx + 80, gy);
    expect(useTabDrop.getState().over).toBeNull();
    expect(s().activeTabId).toBe(a);
    expect(tabIdAt(0, 0)).toBe(b);
    expect(docIn(b).objects).toHaveLength(0);
  });
});
