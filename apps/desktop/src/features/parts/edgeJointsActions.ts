import { getApi } from '@/api';
import type { EdgeJointArgs } from '@/api/types';
import { t, tn, type I18nKey } from '@/i18n';
import { errorMessage } from '@/lib/errors';
import { edgeChoices } from '@/lib/edges';
import { pinTab, useStore, type AppState } from '@/store';
import { replaceObjects } from './edgeJointsModel';
import { useEdgeJointsUi } from './edgeJointsStore';

const state = () => useStore.getState();

/** ¿Hay en la selección un objeto con una arista recta que admita unión? Si no, la clave del motivo. */
export function edgeJointsReason(s: Pick<AppState, 'doc' | 'selectedIds'>): true | I18nKey {
  const wanted = new Set(s.selectedIds);
  const ok = s.doc.objects.some((o) => wanted.has(o.id) && edgeChoices(o).length > 0);
  return ok ? true : 'parts.reason.edgeJoints';
}

/** Abre «Uniones en arista…» con la selección actual. */
export function openEdgeJointsDialog(): void {
  useEdgeJointsUi.getState().openDialog(state().activeTabId, state().selectedIds);
}

/**
 * Aplica la unión: pide el cálculo al motor y reemplaza los objetos en la pestaña donde se abrió el diálogo,
 * en un solo paso de deshacer.
 */
export async function commitEdgeJoint(args: EdgeJointArgs): Promise<boolean> {
  const inTab = pinTab(state());
  useEdgeJointsUi.getState().setBusy(true);
  try {
    const result = await getApi().applyEdgeJoint(args);
    if (result.error) {
      state().notify('error', t('parts.edgeJoint.failed', { error: result.error.message }));
      return false;
    }
    const done = inTab(() => {
      const s = state();
      s.applyDocChange('parts.history.edgeJoint', (d) => replaceObjects(d, result.objects));
      s.select(result.objects.map((o) => o.id));
      return result.objects.length;
    });
    if (done === undefined) return false;
    state().notify('success', tn('parts.edgeJoint.applied', done));
    void state().computePreview();
    return true;
  } catch (e) {
    state().notify('error', t('parts.edgeJoint.failed', { error: errorMessage(e) }));
    return false;
  } finally {
    useEdgeJointsUi.getState().setBusy(false);
  }
}
