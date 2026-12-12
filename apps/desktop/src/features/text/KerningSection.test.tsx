// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { TextObject } from '@/api/types';
import { setLanguage } from '@/i18n';
import { audit, cleanup, click, describeViolations, mount, press } from '@/test/dom';
import { KerningSection } from './KerningSection';

const kind = (patch: Partial<TextObject> = {}): TextObject => ({
  text: 'AVA', font_family: 'Helvetica Neue', bold: false, italic: false, size_mm: 10, letter_spacing_mm: 0,
  line_spacing: 1.2, align: 'left', on_path: null, outline: [], ...patch,
});

type Patch = [Partial<TextObject>, string];

async function open(k: TextObject) {
  const changes: Patch[] = [];
  const view = await mount(<KerningSection kind={k} onChange={(p, f) => void changes.push([p, f])} />);
  await click(view.host.querySelector('summary')!);
  return { view, changes };
}

const fields = (host: HTMLElement) => [...host.querySelectorAll('.kern-row input')] as HTMLInputElement[];

async function typeValue(input: HTMLInputElement, value: string) {
  await act(async () => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    setter.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await press('Enter', {}, input);
}

beforeEach(() => setLanguage('es'));
afterEach(cleanup);

describe('KerningSection', () => {
  it('cerrada no muestra nada; abierta lista un campo por hueco entre letras', async () => {
    const closed = await mount(<KerningSection kind={kind()} onChange={() => {}} />);
    expect(closed.host.querySelectorAll('.kern-row')).toHaveLength(0);
    await cleanup();
    const { view } = await open(kind());
    expect(fields(view.host)).toHaveLength(2);
    const labels = [...view.host.querySelectorAll('.kern-row label')].map((l) => l.textContent);
    expect(labels).toEqual(['A V', 'V A']);
    expect(view.host.textContent).toContain('Kerning manual');
  });

  it('escribir un valor guarda el ajuste de ese hueco', async () => {
    const { view, changes } = await open(kind());
    await typeValue(fields(view.host)[1]!, '-60');
    expect(changes.at(-1)).toEqual([{ kerning: { pairs: [], gaps: [{ index: 2, value: -60 }] } }, 'kern-2']);
  });

  it('con «todas las parejas iguales» guarda una regla por par', async () => {
    const { view, changes } = await open(kind());
    await click(view.host.querySelector('.ot__group input[type=checkbox]')!);
    await typeValue(fields(view.host)[0]!, '40');
    expect(changes.at(-1)).toEqual([{ kerning: { pairs: [{ pair: 'AV', value: 40 }], gaps: [] } }, 'kern-1']);
  });

  it('muestra los ajustes que ya hay y permite quitarlos todos', async () => {
    const { view, changes } = await open(kind({ kerning: { pairs: [{ pair: 'VA', value: 25 }], gaps: [] } }));
    expect(fields(view.host).map((f) => f.value)).toEqual(['0', '25']);
    expect(view.host.querySelector('.ot__count')?.textContent).toContain('1');
    const reset = [...view.host.querySelectorAll('button')].find((b) => b.textContent?.includes('Quitar'))!;
    await click(reset);
    expect(changes.at(-1)).toEqual([{ kerning: undefined }, 'kern-reset']);
  });

  it('la dirección «automática» no deja rastro y las otras sí', async () => {
    const { view, changes } = await open(kind());
    const select = view.host.querySelector('select') as HTMLSelectElement;
    expect([...select.options].map((o) => o.value)).toEqual(['auto', 'ltr', 'rtl']);
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!;
      setter.call(select, 'rtl');
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    expect(changes.at(-1)).toEqual([{ direction: 'rtl' }, 'direction']);
  });

  it('sin dos letras seguidas explica qué falta y no tiene fallos de accesibilidad', async () => {
    const { view } = await open(kind({ text: 'a' }));
    expect(fields(view.host)).toHaveLength(0);
    expect(view.host.textContent).toContain('al menos dos letras');
    const full = await open(kind());
    const result = await audit(full.view.host);
    expect(describeViolations(result)).toEqual([]);
  });
});
