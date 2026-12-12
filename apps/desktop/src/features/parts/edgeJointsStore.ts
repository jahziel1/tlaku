import { create } from 'zustand';
import type { EdgeJointParams } from '@/bindings/EdgeJointParams';
import type { EdgeRole } from '@/bindings/EdgeRole';
import type { GeneratorInfo } from '@/bindings/GeneratorInfo';

/** Parámetros de fábrica de la unión (los mismos de `EdgeJointParams::default()` en el motor). */
export const EDGE_JOINT_DEFAULTS: EdgeJointParams = {
  kind: 'fingers',
  depth_mm: 3,
  width_mm: 10,
  count: 3,
  angle_deg: 12,
  offset_mm: 10,
  fit_mm: 0,
};

/**
 * Ficha del formulario, con la misma forma que la de un generador para reutilizar `ParamForm`. El id `edge`
 * da los textos `parts.edge.<campo>` y `parts.edge.<campo>.<opción>`; las secciones son las de «Uniones».
 */
export const EDGE_JOINT_INFO: GeneratorInfo = {
  id: 'edge',
  params: [
    { key: 'kind', kind: { type: 'choice', options: ['fingers', 'dovetail', 'tab_slot'], default: 'fingers' }, section: 'joint' },
    { key: 'depth_mm', kind: { type: 'length', min: 0.5, max: 100, step: 0.5, default: EDGE_JOINT_DEFAULTS.depth_mm }, section: 'size' },
    { key: 'width_mm', kind: { type: 'length', min: 2, max: 200, step: 0.5, default: EDGE_JOINT_DEFAULTS.width_mm }, section: 'size' },
    { key: 'count', kind: { type: 'int', min: 1, max: 30, default: EDGE_JOINT_DEFAULTS.count }, section: 'size', when: { key: 'kind', any_of: ['dovetail', 'tab_slot'] } },
    { key: 'angle_deg', kind: { type: 'number', min: 1, max: 45, step: 0.5, default: EDGE_JOINT_DEFAULTS.angle_deg }, section: 'size', when: { key: 'kind', any_of: ['dovetail'] } },
    { key: 'offset_mm', kind: { type: 'length', min: 2, max: 500, step: 0.5, default: EDGE_JOINT_DEFAULTS.offset_mm }, section: 'size', when: { key: 'kind', any_of: ['tab_slot'] } },
    { key: 'fit_mm', kind: { type: 'length', min: -0.5, max: 1, step: 0.01, default: EDGE_JOINT_DEFAULTS.fit_mm }, section: 'joints' },
  ],
  defaults: { ...EDGE_JOINT_DEFAULTS },
};

interface EdgeJointsUi {
  open: boolean;
  /** Pestaña en la que se abrió el diálogo. */
  tabId: string | null;
  busy: boolean;
  /** Objetos con los que se abrió (la selección en ese momento). */
  objectIds: string[];
  /** Objeto y arista (`subpath:edge`) con la unión; si ya no valen, el diálogo usa los primeros. */
  aObject: string | null;
  aKey: string | null;
  role: EdgeRole;
  /** ¿Se pone también la contraparte? */
  withB: boolean;
  bObject: string | null;
  bKey: string | null;
  params: EdgeJointParams;

  openDialog: (tabId: string, objectIds: string[]) => void;
  closeDialog: () => void;
  setA: (object: string | null, key: string | null) => void;
  setB: (object: string | null, key: string | null) => void;
  setRole: (role: EdgeRole) => void;
  setWithB: (v: boolean) => void;
  setParam: (key: string, value: unknown) => void;
  resetParams: () => void;
  setBusy: (busy: boolean) => void;
}

export const useEdgeJointsUi = create<EdgeJointsUi>()((set) => ({
  open: false,
  tabId: null,
  busy: false,
  objectIds: [],
  aObject: null,
  aKey: null,
  role: 'male',
  withB: true,
  bObject: null,
  bKey: null,
  params: { ...EDGE_JOINT_DEFAULTS },

  openDialog: (tabId, objectIds) => set({ open: true, tabId, objectIds, busy: false, aObject: null, aKey: null, bObject: null, bKey: null }),
  closeDialog: () => set({ open: false, busy: false }),
  setA: (aObject, aKey) => set({ aObject, aKey }),
  setB: (bObject, bKey) => set({ bObject, bKey }),
  setRole: (role) => set({ role }),
  setWithB: (withB) => set({ withB }),
  setParam: (key, value) => set((s) => ({ params: { ...s.params, [key]: value } })),
  resetParams: () => set({ params: { ...EDGE_JOINT_DEFAULTS } }),
  setBusy: (busy) => set({ busy }),
}));

/** Vuelve el estado de la ventana al de fábrica (pruebas). */
export function resetEdgeJointsUi(): void {
  useEdgeJointsUi.setState({
    open: false,
    tabId: null,
    busy: false,
    objectIds: [],
    aObject: null,
    aKey: null,
    role: 'male',
    withB: true,
    bObject: null,
    bKey: null,
    params: { ...EDGE_JOINT_DEFAULTS },
  });
}
