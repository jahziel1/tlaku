// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type LinkState } from '@/api/remote';
import { setLanguage } from '@/i18n';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { runBoot } from './boot';
import { showsEditor, TabletAppView } from './TabletApp';
import { syncText, TabletEditorView } from './TabletEditor';
import type { SyncView } from './sync';

beforeEach(() => setLanguage('es'));
afterEach(cleanup);

const text = () => document.body.textContent ?? '';
const open: LinkState = { kind: 'open', hello: { protocol: 1, app_version: '0.1.4', session: 'ab12cd34' } };

describe('página de la tablet', () => {
  it('muestra cada estado del enlace con su mensaje', async () => {
    const cases: [LinkState, string][] = [
      [{ kind: 'connecting' }, 'Conectando con la computadora'],
      [open, 'Conectada con Tlaku 0.1.4'],
      [{ kind: 'closed', reason: 'unauthorized' }, 'no está emparejada'],
      [{ kind: 'closed', reason: 'busy', holder: 'iPad · Safari' }, 'Otra tablet está editando ahora (iPad · Safari)'],
      [{ kind: 'closed', reason: 'revoked' }, 'cerró esta sesión'],
      [{ kind: 'closed', reason: 'lost' }, 'Se perdió la conexión'],
    ];
    for (const [link, expected] of cases) {
      const m = await mount(<TabletAppView link={link} pairError={null} onRetry={() => undefined} />);
      expect(text(), JSON.stringify(link)).toContain(expected);
      await m.unmount();
    }
  });

  it('con el enlace caído ofrece reintentar', async () => {
    const onRetry = vi.fn();
    await mount(<TabletAppView link={{ kind: 'closed', reason: 'lost' }} pairError={null} onRetry={onRetry} />);
    await click(document.querySelector('button')!);
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it('un código que no sirvió explica por qué', async () => {
    await mount(<TabletAppView link={{ kind: 'idle' }} pairError="El código caducó." onRetry={() => undefined} />);
    expect(text()).toContain('No se pudo emparejar: El código caducó.');
  });

  it('en inglés', async () => {
    setLanguage('en');
    await mount(<TabletAppView link={open} pairError={null} onRetry={() => undefined} />);
    expect(text()).toContain('Connected to Tlaku 0.1.4');
  });

  it('pasa la auditoría de accesibilidad', async () => {
    for (const link of [open, { kind: 'closed', reason: 'busy', holder: 'x' } as LinkState, { kind: 'connecting' } as LinkState]) {
      const m = await mount(<TabletAppView link={link} pairError={null} onRetry={() => undefined} />);
      const results = await audit(m.host);
      expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
      await m.unmount();
    }
  });
});

describe('arranque', () => {
  const location = (hash: string) => ({ hash, pathname: '/', search: '' });
  const code = 'ab'.repeat(16);

  it('con código: canjea, borra el código de la barra y conecta', async () => {
    const calls: string[] = [];
    const transport = { connect: vi.fn(() => (calls.push('connect'), Promise.resolve({}))) };
    const result = await runBoot({
      transport: transport as never,
      pair: (c) => (calls.push(`pair:${c}`), Promise.resolve()),
      location: location(`#pair=${code}`),
      forget: (url) => void calls.push(`forget:${url}`),
    });
    expect(calls).toEqual([`pair:${code}`, 'forget:/', 'connect']);
    expect(result).toEqual({ pairError: null });
  });

  it('sin código: solo conecta (la sesión ya está en la cookie)', async () => {
    const pair = vi.fn();
    const forget = vi.fn();
    const transport = { connect: vi.fn().mockResolvedValue({}) };
    await runBoot({ transport: transport as never, pair, location: location(''), forget });
    expect(pair).not.toHaveBeenCalled();
    expect(forget).not.toHaveBeenCalled();
    expect(transport.connect).toHaveBeenCalledOnce();
  });

  it('un código que falla no conecta, avisa y también se borra de la barra', async () => {
    const forget = vi.fn();
    const transport = { connect: vi.fn() };
    const result = await runBoot({
      transport: transport as never,
      pair: () => Promise.reject(new Error('caducó')),
      location: location(`#pair=${code}`),
      forget,
    });
    expect(result.pairError).toContain('caducó');
    expect(transport.connect).not.toHaveBeenCalled();
    expect(forget).toHaveBeenCalledWith('/');
  });

  it('si conectar falla no lanza: el estado del enlace lo cuenta', async () => {
    const transport = { connect: vi.fn().mockRejectedValue(new Error('busy')) };
    await expect(runBoot({ transport: transport as never, pair: vi.fn(), location: location(''), forget: vi.fn() })).resolves.toEqual({ pairError: null });
  });
});

describe('cuándo se ve el editor', () => {
  const lost: LinkState = { kind: 'closed', reason: 'lost' };
  it('con el canal abierto; y, si ya había un documento, también mientras reconecta', () => {
    expect(showsEditor(open, false)).toBe(true);
    expect(showsEditor({ kind: 'connecting' }, false)).toBe(false);
    expect(showsEditor({ kind: 'connecting' }, true)).toBe(true);
    expect(showsEditor(lost, false)).toBe(false);
    expect(showsEditor(lost, true)).toBe(true);
  });

  it('un cierre que no es de red (no emparejada, otra tablet, expulsada) vuelve a la página de estado', () => {
    for (const reason of ['unauthorized', 'busy', 'revoked', 'local'] as const) {
      expect(showsEditor({ kind: 'closed', reason }, true), reason).toBe(false);
    }
    expect(showsEditor({ kind: 'idle' }, true)).toBe(false);
  });
});

describe('editor de la tablet', () => {
  const base: SyncView = { status: 'ready', name: 'plano.tlaku', tabId: 't1', revision: 7, unsent: false, error: null, gaveUp: false };
  const props = { canUndo: true, canRedo: false, onUndo: () => undefined, onRedo: () => undefined, onRetry: () => undefined };

  it('dice cómo va la sincronización en cada estado y en los dos idiomas', () => {
    const cases: [Partial<SyncView>, string, string][] = [
      [{ status: 'loading' }, 'Cargando el diseño', 'Loading the design'],
      [{ status: 'saving' }, 'Enviando a la computadora', 'Sending to the computer'],
      [{ status: 'ready' }, 'Al día con la computadora', 'Up to date with the computer'],
      [{ status: 'ready', unsent: true }, 'Cambios por enviar', 'Changes waiting'],
      [{ status: 'offline' }, 'reconectando', 'reconnecting'],
      [{ status: 'offline', unsent: true }, 'Tus cambios se enviarán al volver', 'will be sent when it is back'],
      [{ status: 'offline', gaveUp: true }, 'No se pudo reconectar', 'Could not reconnect'],
      [{ status: 'error', error: 'algo' }, 'No se pudo sincronizar: algo', 'Could not sync: algo'],
    ];
    for (const [patch, es, en] of cases) {
      setLanguage('es');
      expect(syncText({ ...base, ...patch }), JSON.stringify(patch)).toContain(es);
      setLanguage('en');
      expect(syncText({ ...base, ...patch }), JSON.stringify(patch)).toContain(en);
    }
  });

  it('mientras no hay documento solo muestra que está cargando', async () => {
    await mount(<TabletEditorView {...props} view={{ ...base, status: 'loading', tabId: null, name: '' }} />);
    expect(text()).toContain('Cargando el diseño');
    expect(document.querySelector('.tablet-editor__body')).toBeNull();
  });

  it('con documento muestra el nombre, el estado, deshacer/rehacer y el lienzo que le pasen', async () => {
    const onUndo = vi.fn();
    await mount(
      <TabletEditorView {...props} onUndo={onUndo} view={base}>
        <p>el lienzo</p>
      </TabletEditorView>,
    );
    expect(text()).toContain('plano.tlaku');
    expect(text()).toContain('Al día con la computadora');
    expect(text()).toContain('el lienzo');
    const undo = document.querySelector<HTMLButtonElement>('button[aria-label="Deshacer"]')!;
    const redo = document.querySelector<HTMLButtonElement>('button[aria-label="Rehacer"]')!;
    expect(undo.disabled).toBe(false);
    expect(redo.disabled).toBe(true);
    await click(undo);
    expect(onUndo).toHaveBeenCalledOnce();
  });

  it('al rendirse la reconexión ofrece reintentar', async () => {
    const onRetry = vi.fn();
    await mount(<TabletEditorView {...props} onRetry={onRetry} view={{ ...base, status: 'offline', gaveUp: true }} />);
    const retry = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Reintentar')!;
    await click(retry);
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it('pasa la auditoría de accesibilidad', async () => {
    for (const view of [base, { ...base, status: 'offline', unsent: true } as SyncView, { ...base, status: 'loading', tabId: null } as SyncView]) {
      const m = await mount(<TabletEditorView {...props} view={view} />);
      const results = await audit(m.host);
      expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
      await m.unmount();
    }
  });
});
