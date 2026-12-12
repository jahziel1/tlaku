import { useId, useState } from 'react';
import type { TextDirection, TextObject } from '@/api/types';
import { t } from '@/i18n';
import { NumberField } from '@/ui/NumberField';
import { kernSlots, kernValue, kerningCount, withKerning } from './kerning';

type Change = (patch: Partial<TextObject>, field: string) => void;

interface Props {
  kind: TextObject;
  onChange: Change;
}

const DIRECTIONS: { value: TextDirection; key: 'text.dir.auto' | 'text.dir.ltr' | 'text.dir.rtl' }[] = [
  { value: 'auto', key: 'text.dir.auto' },
  { value: 'ltr', key: 'text.dir.ltr' },
  { value: 'rtl', key: 'text.dir.rtl' },
];

/**
 * Dirección del texto (árabe y hebreo se escriben de derecha a izquierda) y kerning manual:
 * un ajuste por hueco entre dos letras, o uno por par que vale para todas sus apariciones.
 * Los valores son milésimas de em, así que escalan con el tamaño del texto.
 */
export function KerningSection({ kind, onChange }: Props) {
  const [open, setOpen] = useState(false);
  const [byPair, setByPair] = useState(false);
  const dirId = useId();
  const count = kerningCount(kind.kerning) + (kind.direction && kind.direction !== 'auto' ? 1 : 0);
  const { slots, truncated } = kernSlots(kind);

  return (
    <details className="ot" open={open}>
      <summary
        className="ot__summary"
        onClick={(e) => {
          e.preventDefault();
          setOpen((o) => !o);
        }}
      >
        {t('text.kern.section')}
        {count > 0 && <span className="ot__count">{t('text.ot.changed', { n: count })}</span>}
      </summary>
      {open && (
        <div className="ot__body">
          <div className="field">
            <label className="field__label" htmlFor={dirId}>{t('text.dir.label')}</label>
            <select
              id={dirId}
              className="select"
              value={kind.direction ?? 'auto'}
              onChange={(e) => onChange({ direction: e.target.value === 'auto' ? undefined : (e.target.value as TextDirection) }, 'direction')}
            >
              {DIRECTIONS.map(({ value, key }) => (
                <option key={value} value={value}>{t(key)}</option>
              ))}
            </select>
          </div>
          <p className="hint ot__hint">{t('text.dir.hint')}</p>

          <fieldset className="ot__group">
            <legend className="ot__legend">{t('text.kern.title')}</legend>
            <label className="text-panel__check" title={t('text.kern.byPairTitle')}>
              <input type="checkbox" checked={byPair} onChange={(e) => setByPair(e.target.checked)} />
              {t('text.kern.byPair')}
            </label>
            {slots.length === 0 ? (
              <p className="hint">{t('text.kern.empty')}</p>
            ) : (
              <ul className="kern__list">
                {slots.map((slot) => (
                  <li key={slot.index} className="kern-row">
                    <NumberField
                      label={`${slot.before} ${slot.after}`}
                      unit="‰"
                      value={kernValue(kind.kerning, slot)}
                      min={-1000}
                      max={1000}
                      step={5}
                      onCommit={(v) => onChange({ kerning: withKerning(kind.kerning, slot, v, byPair) }, `kern-${slot.index}`)}
                    />
                  </li>
                ))}
              </ul>
            )}
            {truncated && <p className="hint">{t('text.kern.truncated')}</p>}
            {kerningCount(kind.kerning) > 0 && (
              <button type="button" className="btn" onClick={() => onChange({ kerning: undefined }, 'kern-reset')}>
                {t('text.kern.reset')}
              </button>
            )}
          </fieldset>
          <p className="hint ot__hint">{t('text.kern.hint')}</p>
        </div>
      )}
    </details>
  );
}
