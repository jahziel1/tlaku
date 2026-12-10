import { useEffect, useId, useRef, useState } from 'react';
import { t } from '@/i18n';
import type { LengthUnit } from '@/lib/units';
import { useInteraction } from './interaction';
import { measuredLength, parseLength, scaleToMeasure } from './measureScale';

/**
 * «Escalar a…» del panel de medida: pide la longitud real de lo que se midió (teclado numérico en la
 * tablet) y escala la selección, o todo el diseño si no hay selección, por real / medida. Solo aparece
 * cuando hay una línea de medida.
 */
export function ScaleToMeasure({ unit = 'mm' }: { unit?: LengthUnit }) {
  const id = useId();
  const measure = useInteraction((s) => s.measure);
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const [bad, setBad] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  // Al abrir el campo se pone el foco (en la tablet, eso levanta el teclado numérico).
  useEffect(() => {
    if (open) input.current?.focus();
  }, [open]);
  // `measure` cambia con cada arrastre: el largo se vuelve a leer en cada pintado.
  if (!measure || measuredLength() === null) return null;
  const close = () => {
    setOpen(false);
    setText('');
    setBad(false);
  };
  if (!open) {
    return (
      <button type="button" className="btn measure-readout__scale" onClick={() => setOpen(true)}>
        {t('canvas.measure.scaleTo')}
      </button>
    );
  }
  const submit = () => {
    const mm = parseLength(text, unit);
    if (mm === null) return setBad(true);
    scaleToMeasure(mm);
    close();
  };
  return (
    <form
      className="measure-readout__scale-form"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <label htmlFor={id}>{t('canvas.measure.scaleReal', { unit })}</label>
      <input
        id={id}
        ref={input}
        className="measure-readout__scale-input num"
        type="text"
        inputMode="decimal"
        enterKeyHint="done"
        autoComplete="off"
        spellCheck={false}
        value={text}
        aria-invalid={bad || undefined}
        onChange={(e) => {
          setText(e.target.value);
          setBad(false);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.stopPropagation();
            close();
          }
        }}
      />
      {bad && (
        <span className="measure-readout__scale-error" role="alert">
          {t('canvas.measure.scaleBad')}
        </span>
      )}
      <button type="submit" className="btn btn--accent">
        {t('canvas.measure.scaleApply')}
      </button>
      <button type="button" className="btn" onClick={close}>
        {t('canvas.measure.scaleCancel')}
      </button>
    </form>
  );
}
