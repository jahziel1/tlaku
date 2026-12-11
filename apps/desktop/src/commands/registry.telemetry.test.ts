import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setApi, type TelemetryEvent } from '@/api';
import { createMockApi } from '@/api/mock';
import { resetTelemetryThrottle } from '@/lib/telemetryEvents';
import { createAppStore } from '@/store';
import { CommandRegistry } from './registry';
import type { CommandDef } from './types';

let sent: TelemetryEvent[];
const label = 'shapes.cmd.trim' as CommandDef['label'];

function setup(defs: CommandDef[], kind: 'tauri' | 'remote' = 'tauri') {
  sent = [];
  setApi({ ...createMockApi(), telemetryRecord: ({ event }) => (sent.push(event), Promise.resolve()) }, kind);
  const store = createAppStore();
  return new CommandRegistry(defs, () => store.getState());
}

beforeEach(() => resetTelemetryThrottle());
afterEach(() => setApi(createMockApi(), 'mock'));

describe('telemetría en el registro de comandos', () => {
  it('run anota el id (en snake_case) una vez por ejecución y nada más', async () => {
    let ran = 0;
    const reg = setup([{ id: 'arrange.alignDialog', label, category: 'arrange', run: () => void ran++ }]);
    await reg.run('arrange.alignDialog');
    await reg.run('arrange.alignDialog');
    expect(ran).toBe(2);
    expect(sent).toEqual([
      { t: 'feature', id: 'arrange.align_dialog', n: 1 },
      { t: 'feature', id: 'arrange.align_dialog', n: 1 },
    ]);
  });

  it('un comando no disponible no se anota', async () => {
    const reg = setup([{ id: 'file.save', label, category: 'file', enabled: () => 'reason.needMachine', run: () => undefined }]);
    expect(await reg.run('file.save')).toBe(false);
    expect(sent).toEqual([]);
  });

  it('una excepción de JavaScript anota error con código y lugar, sin el mensaje', async () => {
    const reg = setup([
      {
        id: 'file.open',
        label,
        category: 'file',
        run: () => {
          throw new Error('[file_unreadable] No se pudo leer /Users/ana/proyecto secreto.tlaku');
        },
      },
      {
        id: 'file.save',
        label,
        category: 'file',
        run: () => {
          throw new Error('Algo salió mal en C:\\Users\\ana\\a.svg');
        },
      },
    ]);
    await reg.run('file.open');
    await reg.run('file.save');
    expect(sent).toEqual([
      { t: 'feature', id: 'file.open', n: 1 },
      { t: 'error', code: 'file_unreadable', where: 'file.open' },
      { t: 'feature', id: 'file.save', n: 1 },
      { t: 'error', code: 'uncoded', where: 'file.save' },
    ]);
    expect(JSON.stringify(sent)).not.toMatch(/Users|secreto|proyecto/);
  });

  it('un rechazo de Tauri (texto) no se anota aquí: ya lo anotó api/tauri.ts', async () => {
    const reg = setup([{ id: 'file.open', label, category: 'file', run: () => Promise.reject('[file_unreadable] no se pudo') }]);
    await reg.run('file.open');
    expect(sent).toEqual([{ t: 'feature', id: 'file.open', n: 1 }]);
  });

  it('la tablet no anota nada', async () => {
    const reg = setup([{ id: 'file.open', label, category: 'file', run: () => Promise.reject(new Error('x')) }], 'remote');
    await reg.run('file.open');
    expect(sent).toEqual([]);
  });
});
