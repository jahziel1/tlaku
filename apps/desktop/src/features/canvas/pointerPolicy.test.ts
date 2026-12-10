import { describe, expect, it } from 'vitest';
import { createPointerPolicy, type PointerPhase, type PolicyPointer } from './pointerPolicy';

function setup(fingerPans = false) {
  const calls = { pan: [] as [number, number][], zoom: [] as [number, number, number][], cancels: 0 };
  const policy = createPointerPolicy({
    fingerPans: () => fingerPans,
    panBy: (dx, dy) => calls.pan.push([dx, dy]),
    zoomAt: (f, x, y) => calls.zoom.push([f, x, y]),
    cancelGesture: () => void calls.cancels++,
  });
  const send = (phase: PointerPhase, id: number, type: string, x: number, y: number) => policy.handle(phase, { id, type, x, y } satisfies PolicyPointer);
  return { policy, calls, send };
}

describe('política de punteros', () => {
  it('el ratón y el lápiz pasan siempre a las herramientas', () => {
    const { send, calls } = setup(true);
    expect(send('down', 1, 'mouse', 10, 10)).toBe(false);
    expect(send('move', 1, 'mouse', 20, 20)).toBe(false);
    expect(send('up', 1, 'mouse', 20, 20)).toBe(false);
    expect(send('down', 2, 'pen', 10, 10)).toBe(false);
    expect(send('move', 2, 'pen', 30, 30)).toBe(false);
    expect(send('up', 2, 'pen', 30, 30)).toBe(false);
    expect(calls.pan).toEqual([]);
    expect(calls.zoom).toEqual([]);
  });

  it('un dedo actúa como el ratón salvo que la herramienta pida moverlo', () => {
    const plain = setup(false);
    expect(plain.send('down', 1, 'touch', 5, 5)).toBe(false);
    expect(plain.send('move', 1, 'touch', 9, 9)).toBe(false);
    expect(plain.send('up', 1, 'touch', 9, 9)).toBe(false);
    expect(plain.calls.pan).toEqual([]);

    const draw = setup(true);
    expect(draw.send('down', 1, 'touch', 5, 5)).toBe(true);
    expect(draw.send('move', 1, 'touch', 9, 12)).toBe(true);
    expect(draw.send('move', 1, 'touch', 10, 12)).toBe(true);
    expect(draw.send('up', 1, 'touch', 10, 12)).toBe(true);
    expect(draw.calls.pan).toEqual([[4, 7], [1, 0]]);
    expect(draw.calls.cancels).toBe(0);
  });

  it('dos dedos hacen zoom y paneo y cancelan lo que empezó el primero', () => {
    const { send, calls } = setup(false);
    expect(send('down', 1, 'touch', 100, 100)).toBe(false); // el primero actúa como ratón
    expect(send('down', 2, 'touch', 200, 100)).toBe(true);
    expect(calls.cancels).toBe(1);
    // Se separan al doble: centro de (100,100)-(200,100) a (50,100)-(250,100).
    expect(send('move', 1, 'touch', 50, 100)).toBe(true);
    expect(send('move', 2, 'touch', 250, 100)).toBe(true);
    const last = calls.zoom[calls.zoom.length - 1]!;
    expect(last[2]).toBe(100);
    const factor = calls.zoom.reduce((k, z) => k * z[0], 1);
    expect(factor).toBeCloseTo(2, 5);
    // Mover juntos los dos dedos solo panea.
    const before = calls.zoom.length;
    send('move', 1, 'touch', 60, 120);
    send('move', 2, 'touch', 260, 120);
    expect(calls.pan.some(([, dy]) => dy > 0)).toBe(true);
    expect(calls.zoom.slice(before).reduce((k, z) => k * z[0], 1)).toBeCloseTo(1, 5);
  });

  it('al levantar un dedo del zoom el otro queda ignorado hasta soltarse', () => {
    const { send, calls } = setup(false);
    send('down', 1, 'touch', 0, 0);
    send('down', 2, 'touch', 100, 0);
    expect(send('up', 1, 'touch', 0, 0)).toBe(true);
    const n = calls.pan.length;
    expect(send('move', 2, 'touch', 120, 30)).toBe(true);
    expect(calls.pan.length).toBe(n);
    expect(send('up', 2, 'touch', 120, 30)).toBe(true);
    // Un dedo nuevo vuelve a actuar como ratón.
    expect(send('down', 3, 'touch', 5, 5)).toBe(false);
  });

  it('se ignoran los toques mientras hay un lápiz apoyado', () => {
    const { send, policy, calls } = setup(false);
    send('down', 9, 'pen', 50, 50);
    expect(policy.penDown()).toBe(true);
    expect(send('down', 1, 'touch', 10, 10)).toBe(true);
    expect(send('move', 1, 'touch', 30, 30)).toBe(true);
    expect(send('up', 1, 'touch', 30, 30)).toBe(true);
    expect(calls.pan).toEqual([]);
    send('up', 9, 'pen', 50, 50);
    expect(policy.penDown()).toBe(false);
    expect(send('down', 2, 'touch', 1, 1)).toBe(false);
  });

  it('un lápiz que llega con un toque ya empezado lo cancela y lo ignora', () => {
    const { send, calls } = setup(false);
    expect(send('down', 1, 'touch', 10, 10)).toBe(false);
    expect(send('down', 9, 'pen', 50, 50)).toBe(false);
    expect(calls.cancels).toBe(1);
    expect(send('move', 1, 'touch', 20, 20)).toBe(true);
    expect(send('up', 1, 'touch', 20, 20)).toBe(true);
  });

  it('un tercer dedo no hace nada', () => {
    const { send, calls } = setup(false);
    send('down', 1, 'touch', 0, 0);
    send('down', 2, 'touch', 100, 0);
    expect(send('down', 3, 'touch', 50, 50)).toBe(true);
    const before = [calls.pan.length, calls.zoom.length];
    expect(send('move', 3, 'touch', 80, 80)).toBe(true);
    expect([calls.pan.length, calls.zoom.length]).toEqual(before);
  });

  it('pointercancel de un dedo libera su estado', () => {
    const { send } = setup(true);
    send('down', 1, 'touch', 5, 5);
    expect(send('cancel', 1, 'touch', 5, 5)).toBe(true);
    expect(send('down', 2, 'touch', 5, 5)).toBe(true); // vuelve a ser un solo dedo que mueve la vista
  });
});
