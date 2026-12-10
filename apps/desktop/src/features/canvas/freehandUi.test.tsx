// @vitest-environment jsdom
import { useEffect, useRef } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ALL_COMMANDS, CommandRegistry } from '@/commands';
import { setLanguage } from '@/i18n';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { FreehandBar } from './FreehandBar';
import { FREEHAND_DEFAULTS, useFreehandTool } from './freehandTool';
import { clearGesture, registerGestureHooks } from './interaction';
import { usePointerPolicy } from './pointerPolicy';

/** Un área con su lienzo y la política de punteros, y un espía de lo que llega a las herramientas. */
function Harness({ onPointer }: { onPointer: (e: Event) => void }) {
  const area = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  usePointerPolicy(area, canvas);
  useEffect(() => {
    const el = area.current!;
    const types = ['pointerdown', 'pointermove', 'pointerup', 'pointercancel'];
    types.forEach((t) => el.addEventListener(t, onPointer));
    return () => types.forEach((t) => el.removeEventListener(t, onPointer));
  }, [onPointer]);
  return (
    <div ref={area} data-testid="area">
      <canvas ref={canvas} data-testid="canvas" />
    </div>
  );
}

function fire(el: Element, type: string, id: number, pointerType: string, x: number, y: number) {
  const e = Object.assign(new Event(type, { bubbles: true, cancelable: true }), { pointerId: id, pointerType, clientX: x, clientY: y, button: 0, buttons: 1 });
  el.dispatchEvent(e);
  return e;
}

let reached: string[];
const onPointer = (e: Event) => {
  const p = e as unknown as { pointerType: string; pointerId: number };
  reached.push(`${e.type}:${p.pointerType}:${p.pointerId}`);
};

beforeEach(() => {
  setLanguage('es');
  reached = [];
  useFreehandTool.setState({ ...FREEHAND_DEFAULTS });
  useStore.setState({ activeTool: 'select', zoom: 2, panX: 0, panY: 0, viewport: { width: 800, height: 600 } });
  clearGesture();
});

afterEach(cleanup);

describe('Punteros en el lienzo (lápiz, dedos, ratón)', () => {
  it('el ratón y el lápiz llegan a las herramientas', async () => {
    const m = await mount(<Harness onPointer={onPointer} />);
    const canvas = m.host.querySelector('canvas')!;
    fire(canvas, 'pointerdown', 1, 'mouse', 10, 10);
    fire(canvas, 'pointerup', 1, 'mouse', 10, 10);
    fire(canvas, 'pointerdown', 2, 'pen', 10, 10);
    fire(canvas, 'pointermove', 2, 'pen', 20, 20);
    fire(canvas, 'pointerup', 2, 'pen', 20, 20);
    expect(reached).toEqual(['pointerdown:mouse:1', 'pointerup:mouse:1', 'pointerdown:pen:2', 'pointermove:pen:2', 'pointerup:pen:2']);
  });

  it('con Dibujo a mano el dedo no dibuja: mueve la vista y no llega a la herramienta', async () => {
    useStore.setState({ activeTool: 'freehand' });
    const m = await mount(<Harness onPointer={onPointer} />);
    const canvas = m.host.querySelector('canvas')!;
    fire(canvas, 'pointerdown', 1, 'touch', 100, 100);
    fire(canvas, 'pointermove', 1, 'touch', 130, 90);
    fire(canvas, 'pointerup', 1, 'touch', 130, 90);
    expect(reached).toEqual([]);
    expect(useStore.getState().panX).toBe(30);
    expect(useStore.getState().panY).toBe(-10);
    // «Dibujar con el dedo» lo deja pasar.
    useFreehandTool.getState().patch({ fingerDraws: true });
    fire(canvas, 'pointerdown', 2, 'touch', 100, 100);
    expect(reached).toEqual(['pointerdown:touch:2']);
  });

  it('dos dedos hacen zoom y cancelan lo que empezó el primero', async () => {
    const cancel = vi.fn();
    const unhook = registerGestureHooks({ cancel });
    const m = await mount(<Harness onPointer={onPointer} />);
    const canvas = m.host.querySelector('canvas')!;
    fire(canvas, 'pointerdown', 1, 'touch', 300, 300); // llega como ratón
    fire(canvas, 'pointerdown', 2, 'touch', 400, 300);
    expect(reached).toEqual(['pointerdown:touch:1']);
    expect(cancel).toHaveBeenCalledTimes(1);
    const zoom0 = useStore.getState().zoom;
    fire(canvas, 'pointermove', 1, 'touch', 250, 300);
    fire(canvas, 'pointermove', 2, 'touch', 450, 300);
    expect(useStore.getState().zoom).toBeCloseTo(zoom0 * 2, 5);
    fire(canvas, 'pointerup', 1, 'touch', 250, 300);
    fire(canvas, 'pointerup', 2, 'touch', 450, 300);
    expect(reached).toEqual(['pointerdown:touch:1']); // nada más llegó a las herramientas
    unhook();
  });

  it('se ignoran los toques mientras hay un trazo de lápiz y se retoman al terminar', async () => {
    const m = await mount(<Harness onPointer={onPointer} />);
    const canvas = m.host.querySelector('canvas')!;
    fire(canvas, 'pointerdown', 9, 'pen', 50, 50);
    fire(canvas, 'pointerdown', 1, 'touch', 10, 10); // la palma
    fire(canvas, 'pointermove', 1, 'touch', 30, 30);
    fire(canvas, 'pointermove', 9, 'pen', 60, 60);
    fire(canvas, 'pointerup', 1, 'touch', 30, 30);
    fire(canvas, 'pointerup', 9, 'pen', 60, 60);
    expect(reached).toEqual(['pointerdown:pen:9', 'pointermove:pen:9', 'pointerup:pen:9']);
    fire(canvas, 'pointerdown', 2, 'touch', 10, 10);
    expect(reached[reached.length - 1]).toBe('pointerdown:touch:2');
  });

  it('un pointercancel de lápiz llega a las herramientas y libera el lápiz', async () => {
    const m = await mount(<Harness onPointer={onPointer} />);
    const canvas = m.host.querySelector('canvas')!;
    fire(canvas, 'pointerdown', 9, 'pen', 50, 50);
    fire(canvas, 'pointercancel', 9, 'pen', 50, 50);
    fire(canvas, 'pointerdown', 1, 'touch', 10, 10);
    expect(reached).toEqual(['pointerdown:pen:9', 'pointercancel:pen:9', 'pointerdown:touch:1']);
  });

  it('un toque sobre algo que no es el lienzo (una barra flotante) no se toca', async () => {
    const m = await mount(<Harness onPointer={onPointer} />);
    const area = m.host.querySelector('[data-testid="area"]')!;
    fire(area, 'pointerdown', 1, 'touch', 10, 10);
    expect(reached).toEqual(['pointerdown:touch:1']);
  });
});

describe('Barra del Dibujo a mano y atajo', () => {
  it('la barra solo aparece con la herramienta y no tiene problemas de accesibilidad', async () => {
    const m = await mount(<FreehandBar />);
    expect(m.host.querySelector('[data-testid="freehand-bar"]')).toBeNull();
    useStore.setState({ activeTool: 'freehand' });
    await m.rerender(<FreehandBar />);
    const bar = m.host.querySelector('[data-testid="freehand-bar"]')!;
    expect(bar).not.toBeNull();
    expect(bar.getAttribute('aria-label')).toBe('Opciones del dibujo a mano');
    expect(describeViolations(await audit(m.host))).toEqual([]);
  });

  it('cada opción es un botón de dos estados que cambia los ajustes', async () => {
    useStore.setState({ activeTool: 'freehand' });
    const m = await mount(<FreehandBar />);
    const buttons = [...m.host.querySelectorAll('button')];
    expect(buttons.map((b) => b.textContent)).toEqual(['Cerrar solo', 'Unir a extremos cercanos', 'Ángulos de 0, 45 y 90°', 'Dibujar con el dedo', 'Reconocer formas al sostener']);
    expect(buttons.map((b) => b.getAttribute('aria-pressed'))).toEqual(['true', 'false', 'false', 'false', 'true']);
    await click(buttons[1]!);
    await click(buttons[3]!);
    await click(buttons[0]!);
    await click(buttons[4]!);
    const st = useFreehandTool.getState();
    expect([st.autoClose, st.joinNear, st.snapAngles, st.fingerDraws, st.recognizeShapes]).toEqual([false, true, false, true, false]);
    expect([...m.host.querySelectorAll('button')].map((b) => b.getAttribute('aria-pressed'))).toEqual(['false', 'true', 'false', 'true', 'false']);
  });

  it('la tecla D activa la herramienta y no choca con ningún otro comando', () => {
    const registry = new CommandRegistry(ALL_COMMANDS, () => useStore.getState());
    expect(registry.match('D')?.id).toBe('tool.freehand');
    const owners = ALL_COMMANDS.filter((c) => c.shortcuts?.includes('D'));
    expect(owners.map((c) => c.id)).toEqual(['tool.freehand']);
    void registry.run('tool.freehand');
    expect(useStore.getState().activeTool).toBe('freehand');
  });
});
