import { Lock, LockOpen } from 'lucide-react';
import { useId, useMemo, useRef, useState } from 'react';
import { useInteraction } from '@/features/canvas/interaction';
import { boundsOf, frameValues, numericEdit, selectionRotation, type NumericField } from '@/features/canvas/transform';
import { t } from '@/i18n';
import { useStore } from '@/store';
import { objectsByIds } from '@/store/objectIndex';

/** Esquina de abajo a la izquierda: el origen del documento (X, Y apuntan a ella). */
const ANCHOR = 6;

/** Número como se escribe en un campo: hasta 2 decimales sin ceros de sobra. */
export function formatMm(v: number): string {
  const r = Math.round(v * 100) / 100;
  return String(Object.is(r, -0) ? 0 : r);
}

/** Lee lo que el teclado decimal de la tablet entrega (acepta coma o punto); `null` si no es un número. */
export function parseMm(text: string): number | null {
  const clean = text.trim().replace(',', '.');
  if (clean === '' || !/^[+-]?(\d+\.?\d*|\.\d+)$/.test(clean)) return null;
  const n = Number(clean);
  return Number.isFinite(n) ? n : null;
}

interface FieldProps {
  label: string;
  value: number;
  disabled?: boolean;
  onApply: (mm: number) => void;
}

/**
 * Campo numérico grande en mm con el teclado decimal de la tablet (`inputmode="decimal"`). Confirma al
 * salir del campo o con «Intro»/«Listo»; Escape descarta; un valor que no es número se descarta.
 */
export function MmField({ label, value, disabled, onApply }: FieldProps) {
  const id = useId();
  const [text, setText] = useState<string | null>(null);
  // Copia síncrona: Escape descarta y suelta el foco, y el `onBlur` de esa misma pulsación no debe confirmar.
  const pending = useRef<string | null>(null);
  const edit = (v: string | null) => {
    pending.current = v;
    setText(v);
  };
  const commit = () => {
    const raw = pending.current;
    if (raw === null) return;
    const n = parseMm(raw);
    edit(null);
    if (n !== null && formatMm(n) !== formatMm(value)) onApply(n);
  };
  return (
    <div className="tablet-field">
      <label className="tablet-field__label" htmlFor={id}>
        {label}
      </label>
      <input
        id={id}
        className="tablet-field__input num"
        type="text"
        inputMode="decimal"
        enterKeyHint="done"
        autoComplete="off"
        spellCheck={false}
        disabled={disabled}
        value={text ?? (disabled ? '' : formatMm(value))}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => edit(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') e.currentTarget.blur();
          else if (e.key === 'Escape') {
            edit(null);
            e.currentTarget.blur();
          }
        }}
      />
    </div>
  );
}

/**
 * Posición (X, Y) y tamaño (ancho, alto) de la selección en mm, con el candado de proporción. Aparece
 * encima de la barra inferior solo cuando hay algo seleccionado y sigue en vivo los arrastres del dedo.
 */
export function TabletFields() {
  const ids = useStore((s) => s.selectedIds);
  const objects = useStore((s) => s.doc.objects);
  const lockRatio = useStore((s) => s.lockRatio);
  const live = useInteraction((s) => s.live);
  const selected = useMemo(() => {
    const all = objectsByIds(objects, ids);
    return all.some((o) => o.locked) ? all.filter((o) => !o.locked) : all;
  }, [ids, objects]);
  const frame = useMemo(() => boundsOf(selected), [selected]);
  if (selected.length === 0 || !frame) return null;
  const shown = live ? (boundsOf(selected, live) ?? frame) : frame;
  const v = frameValues(shown, ANCHOR);
  const baseRot = selectionRotation(selected);
  const apply = (field: NumericField, value: number) => {
    const s = useStore.getState();
    const m = numericEdit(field, value, { bounds: frame, anchor: ANCHOR, lockRatio: s.lockRatio, rotation: baseRot });
    if (m) s.transformObjects(selected.map((o) => o.id), m, `numeric:${field}`);
  };
  return (
    <div className="tablet-fields" role="group" aria-label={t('tablet.fields.label')}>
      <MmField label={t('tablet.fields.x')} value={v.x} onApply={(x) => apply('x', x)} />
      <MmField label={t('tablet.fields.y')} value={v.y} onApply={(y) => apply('y', y)} />
      <MmField label={t('tablet.fields.w')} value={v.w} onApply={(w) => apply('w', w)} />
      <button
        type="button"
        className="tablet-btn tablet-btn--icon"
        aria-pressed={lockRatio}
        aria-label={t(lockRatio ? 'tablet.fields.lock' : 'tablet.fields.unlock')}
        title={t(lockRatio ? 'tablet.fields.lock' : 'tablet.fields.unlock')}
        onClick={() => useStore.getState().setLockRatio(!lockRatio)}
      >
        {lockRatio ? <Lock size={20} aria-hidden="true" /> : <LockOpen size={20} aria-hidden="true" />}
      </button>
      <MmField label={t('tablet.fields.h')} value={v.h} onApply={(h) => apply('h', h)} />
    </div>
  );
}
