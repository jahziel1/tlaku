// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { attachLongPress, LONG_PRESS_MS } from './longPress';

function ptr(type: string, init: { id?: number; kind?: string; x?: number; y?: number } = {}): Event {
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: init.x ?? 100, clientY: init.y ?? 80 });
  Object.defineProperty(e, 'pointerId', { value: init.id ?? 1 });
  Object.defineProperty(e, 'pointerType', { value: init.kind ?? 'touch' });
  return e;
}

let el: HTMLElement;
let off: () => void;
let menu: ReturnType<typeof vi.fn>;
beforeEach(() => {
  vi.useFakeTimers();
  el = document.createElement('div');
  document.body.append(el);
  menu = vi.fn();
  el.addEventListener('contextmenu', menu as unknown as EventListener);
  off = attachLongPress(el);
});
afterEach(() => {
  off();
  el.remove();
  vi.useRealTimers();
});

describe('pulsación larga = menú contextual', () => {
  it('un dedo quieto abre el menú en su posición', () => {
    el.dispatchEvent(ptr('pointerdown', { x: 120, y: 90 }));
    vi.advanceTimersByTime(LONG_PRESS_MS - 10);
    expect(menu).not.toHaveBeenCalled();
    vi.advanceTimersByTime(20);
    expect(menu).toHaveBeenCalledOnce();
    const ev = menu.mock.calls[0]![0] as MouseEvent;
    expect([ev.clientX, ev.clientY]).toEqual([120, 90]);
  });

  it('si el dedo se mueve, se levanta o llega un segundo dedo, no abre nada', () => {
    el.dispatchEvent(ptr('pointerdown'));
    el.dispatchEvent(ptr('pointermove', { x: 140 }));
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menu).not.toHaveBeenCalled();

    el.dispatchEvent(ptr('pointerdown'));
    el.dispatchEvent(ptr('pointerup'));
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menu).not.toHaveBeenCalled();

    el.dispatchEvent(ptr('pointerdown', { id: 1 }));
    el.dispatchEvent(ptr('pointerdown', { id: 2, x: 300 }));
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menu).not.toHaveBeenCalled();
  });

  it('un temblor pequeño no la cancela; el lápiz y el ratón no la usan', () => {
    el.dispatchEvent(ptr('pointerdown'));
    el.dispatchEvent(ptr('pointermove', { x: 104, y: 83 }));
    vi.advanceTimersByTime(LONG_PRESS_MS + 1);
    expect(menu).toHaveBeenCalledOnce();

    menu.mockClear();
    el.dispatchEvent(ptr('pointerup'));
    el.dispatchEvent(ptr('pointerdown', { kind: 'pen' }));
    el.dispatchEvent(ptr('pointerdown', { kind: 'mouse', id: 9 }));
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menu).not.toHaveBeenCalled();
  });

  it('si el navegador manda su propio menú, no se abre otro', () => {
    el.dispatchEvent(ptr('pointerdown'));
    vi.advanceTimersByTime(LONG_PRESS_MS - 50);
    el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }));
    expect(menu).toHaveBeenCalledOnce();
    vi.advanceTimersByTime(200);
    expect(menu).toHaveBeenCalledOnce();
  });

  it('al quitarla deja de escuchar', () => {
    off();
    el.dispatchEvent(ptr('pointerdown'));
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menu).not.toHaveBeenCalled();
  });
});
