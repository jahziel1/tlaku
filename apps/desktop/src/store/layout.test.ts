import { beforeEach, describe, expect, it } from 'vitest';
import type { Document } from '@/api/types';
import { createMockApi } from '@/api/mock';
import { setApi } from '@/api';
import { sampleLayers, sampleObjects } from '@/api/mock/sample';
import { createAppStore } from './index';
import { emptyDocument } from './document';

let store: ReturnType<typeof createAppStore>;
const s = () => store.getState();

beforeEach(() => {
  setApi(createMockApi({ latencyMs: 0 }));
  store = createAppStore();
});

// La cama y las hojas que guarda el servidor MCP (`Document.layout`) no se pierden al editar
// ni al cambiar de pestaña: la app no las usa, pero el documento que guarda las conserva.
describe('Document.layout (cama y hojas del MCP)', () => {
  const layout = { bed_mm: [400, 300] as [number, number], sheets: { size_mm: [400, 300] as [number, number], count: 2 } };
  const withLayout = (): Document => ({ ...emptyDocument(), objects: sampleObjects().slice(0, 1), layers: sampleLayers(), layout });

  it('sigue en el documento tras editar las notas', () => {
    s().openInTab(withLayout(), '/p/hojas.tlaku');
    s().setNotes('listo');
    expect(s().doc.notes).toBe('listo');
    expect(s().doc.layout).toEqual(layout);
  });

  it('sigue en su pestaña al cambiar a otra y volver', () => {
    const a = s().openInTab(withLayout(), '/p/hojas.tlaku');
    s().openInTab({ ...emptyDocument(), objects: sampleObjects().slice(1, 2), layers: sampleLayers() }, '/p/otra.tlaku');
    expect(s().doc.layout).toBeUndefined();
    s().activateTab(a);
    expect(s().doc.layout).toEqual(layout);
  });
});
