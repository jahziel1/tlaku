import { TriangleAlert } from 'lucide-react';
import { useId, useMemo } from 'react';
import type { LayerSettings } from '@/api/types';
import { t } from '@/i18n';
import { useStore } from '@/store';
import { ColumnPicker } from './ColumnPicker';
import { displayContext, useVariablesUi } from './context';
import { variableTextOf } from './defaults';
import { evalLayerField, LAYER_FIELDS, layerVarOf, withLayerVar, type LayerField } from './layerVars';
import { issueMessage } from './messages';
import { editVariableText } from './settings';

/**
 * «Ajustes de capa desde el CSV»: la potencia y la velocidad de una capa pueden salir de una columna
 * (`{csv:Potencia}`). Cada valor se revisa con los mismos límites que los campos de la capa: una celda
 * vacía, que no es un número o fuera de rango bloquea el envío (no se recorta), y aquí se ve de antemano.
 */
export function LayerVarsPanel() {
  const doc = useStore((s) => s.doc);
  const csv = useVariablesUi((s) => s.csv);
  const extra = useVariablesUi((s) => s.extra);
  const clock = useVariablesUi((s) => s.clock);
  // Los valores de la fila actual: se recalculan con los CSV y el reloj de la interfaz.
  const ctx = useMemo(
    () => displayContext(doc),
    // `csv`, `extra` y `clock` no se leen aquí, pero `displayContext` los toma del estado de la interfaz.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [doc, csv, extra, clock],
  );
  return (
    <section className="vt-layervars" aria-label={t('variables.layers.title')}>
      <h3 className="vt-sub">{t('variables.layers.title')}</h3>
      <p className="hint">{t('variables.layers.hint')}</p>
      {doc.layers.length === 0 ? (
        <p className="hint">{t('variables.layers.none')}</p>
      ) : (
        <ul className="vt-list">
          {doc.layers.map((layer) => (
            <LayerRow key={layer.color} layer={layer} ctx={ctx} />
          ))}
        </ul>
      )}
    </section>
  );
}

function LayerRow({ layer, ctx }: { layer: LayerSettings; ctx: ReturnType<typeof displayContext> }) {
  const doc = useStore((s) => s.doc);
  const vars = layerVarOf(variableTextOf(doc), layer.color);
  return (
    <li className="vt-layer">
      <div className="vt-layer__head">
        <span className="mc-swatch" style={{ background: layer.color }} aria-hidden="true" />
        <strong>{layer.name}</strong>
      </div>
      <div className="vt-layer__fields">
        {LAYER_FIELDS.map((field) => (
          <LayerField key={field} layer={layer} field={field} value={vars[field]} ctx={ctx} />
        ))}
      </div>
    </li>
  );
}

function LayerField({ layer, field, value, ctx }: { layer: LayerSettings; field: LayerField; value: string; ctx: ReturnType<typeof displayContext> }) {
  const id = useId();
  const set = (next: string) =>
    editVariableText({ layer_vars: withLayerVar(variableTextOf(useStore.getState().doc).layer_vars, layer.color, { [field]: next }) }, `layer:${layer.color}:${field}`);
  const label = t(field === 'power' ? 'variables.layers.power' : 'variables.layers.speed');
  const fixed = field === 'power' ? `${layer.power} %` : `${layer.speed} mm/min`;
  const shown = useMemo(() => (value.trim() === '' ? null : evalLayerField(value, field, layer, ctx)), [value, field, layer, ctx]);
  return (
    <div className="vt-layer__field">
      <div className="field">
        <label className="field__label" htmlFor={id}>{label}</label>
        <input
          id={id}
          className="input"
          value={value}
          placeholder={t('variables.layers.placeholder', { fixed })}
          spellCheck={false}
          onChange={(e) => set(e.target.value)}
        />
      </div>
      <ColumnPicker label={t('variables.layers.column')} onPick={set} />
      {shown && 'value' in shown && (
        <p className="hint num" role="status">
          {t(field === 'power' ? 'variables.layers.nowPower' : 'variables.layers.nowSpeed', { value: shown.value })}
        </p>
      )}
      {shown && 'issue' in shown && (
        <p className="warn-line" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{issueMessage(shown.issue)}</span>
        </p>
      )}
    </div>
  );
}
