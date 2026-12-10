import { describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { useStore } from '@/store';
import { loadMaterials } from './actions';

describe('biblioteca de materiales en la tablet', () => {
  it('no pide nada al disco de la computadora ni avisa de un error', async () => {
    const api = createMockApi({ latencyMs: 0 });
    const factory = vi.spyOn(api, 'loadFactoryMaterials');
    const library = vi.spyOn(api, 'loadMaterialLibrary');
    setApi(api, 'remote');
    const before = useStore.getState().notices.length;
    await loadMaterials(true);
    expect(factory).not.toHaveBeenCalled();
    expect(library).not.toHaveBeenCalled();
    expect(useStore.getState().notices).toHaveLength(before);
    setApi(api, 'mock');
  });
});
