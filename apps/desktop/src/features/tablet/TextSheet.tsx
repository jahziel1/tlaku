import { useEffect, useRef } from 'react';
import { editText } from '@/features/text/convert';
import { isTextObject } from '@/features/text/signature';
import { t } from '@/i18n';
import { useStore } from '@/store';
import { MmField } from './TabletFields';

/**
 * Hoja de texto de la tablet: cuando la selección es un solo texto, deja escribirlo (con el teclado de
 * la tablet) y cambiar su tamaño en mm. Lo demás del panel de escritorio (variables, CSV, fuentes SHX,
 * códigos) lee o escribe archivos de la computadora y no sale aquí. Los contornos los calcula
 * `useOutlineSync()` (montado por `TabletEditor`) con `text_outline`, que sí está en la lista blanca.
 */
export function TextSheet() {
  const obj = useStore((s) => (s.selectedIds.length === 1 ? s.doc.objects.find((o) => o.id === s.selectedIds[0]) : undefined));
  const focusToken = useStore((s) => s.textFocusToken);
  const area = useRef<HTMLTextAreaElement>(null);
  const shown = obj !== undefined && isTextObject(obj);
  // Un texto recién creado (o un doble toque sobre uno) pide el foco: el teclado de la tablet sube solo.
  useEffect(() => {
    if (!shown || focusToken === 0) return;
    const el = area.current;
    if (!el) return;
    const take = () => {
      el.focus({ preventScroll: true });
      el.select();
    };
    take();
    // El toque que crea el texto termina de mover el foco al lienzo después de este efecto: se vuelve a pedir.
    const raf = requestAnimationFrame(() => {
      if (document.activeElement !== el) take();
    });
    return () => cancelAnimationFrame(raf);
  }, [focusToken, shown]);
  if (!obj || !isTextObject(obj)) return null;
  const text = obj.kind;
  const id = obj.id;
  const areaId = `tablet-text-${id}`;
  return (
    <section className="tablet-sheet tablet-sheet--text" aria-label={t('tablet.text.label')}>
      <div className="tablet-sheet__main">
        <label className="tablet-field__label" htmlFor={areaId}>
          {t('text.field.text')}
        </label>
        <textarea
          id={areaId}
          ref={area}
          className="tablet-textarea"
          rows={2}
          value={text.text}
          placeholder={t('text.field.textPlaceholder')}
          spellCheck={false}
          onChange={(e) => editText(id, { text: e.target.value }, 'text')}
        />
      </div>
      <MmField label={t('tablet.text.size')} value={text.size_mm} onApply={(mm) => mm > 0 && editText(id, { size_mm: mm }, 'size')} />
    </section>
  );
}
