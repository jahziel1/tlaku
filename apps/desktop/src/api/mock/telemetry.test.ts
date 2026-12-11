import { describe, expect, it } from 'vitest';
import { createMockApi } from '.';

describe('telemetría en el modo mock', () => {
  it('anotar y fijar el contexto no hacen nada ni fallan', async () => {
    const api = createMockApi();
    await expect(api.telemetryRecord({ event: { t: 'feature', id: 'shapes.rect', n: 1 } })).resolves.toBeUndefined();
    await expect(api.telemetrySetContext({ locale: 'en', ui: 'simple' })).resolves.toBeUndefined();
  });

  it('la vista previa es un lote de ejemplo con enabled: false', async () => {
    const preview = await createMockApi().telemetryPreview();
    expect(preview.enabled).toBe(false);
    expect(preview.batch.v).toBe(1);
    expect(preview.batch.events[0]).toEqual({ t: 'session_start' });
    expect(JSON.stringify(preview.batch)).not.toMatch(/[\\/]/);
  });
});
