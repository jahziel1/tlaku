import { useRef } from 'react';
import { t } from '@/i18n';

interface Props {
  value: string;
  onChange: (value: string) => void;
  /** Línea (desde 1) donde falló el script, para marcarla. */
  errorLine: number | null;
  describedBy?: string;
}

/** Alto de línea en px: la columna de números, el resalte del error y el texto usan el mismo. */
const LINE_PX = 20;
const PAD_PX = 8;

/**
 * Editor de código: un `textarea` nativo (accesible, sin dependencias) con columna de números de línea y la
 * línea del error marcada. Sin resaltado de sintaxis en esta fase.
 */
export function ScriptEditor({ value, onChange, errorLine, describedBy }: Props) {
  const gutter = useRef<HTMLDivElement>(null);
  const band = useRef<HTMLDivElement>(null);
  const count = value.split('\n').length;
  const sync = (top: number) => {
    if (gutter.current) gutter.current.style.transform = `translateY(${-top}px)`;
    if (band.current && errorLine !== null) band.current.style.transform = `translateY(${-top}px)`;
  };
  return (
    <div className="script-editor">
      <div className="script-editor__gutter" aria-hidden="true" data-testid="script-gutter">
        <div ref={gutter} className="script-editor__numbers" aria-label={t('scripts.editor.lines')}>
          {Array.from({ length: count }, (_, i) => (
            <div key={i} className={i + 1 === errorLine ? 'script-editor__no script-editor__no--error' : 'script-editor__no'} data-line={i + 1}>
              {i + 1}
            </div>
          ))}
        </div>
      </div>
      <div className="script-editor__body">
        {errorLine !== null && (
          <div className="script-editor__bandclip" aria-hidden="true">
            <div ref={band} className="script-editor__band" style={{ top: PAD_PX + (errorLine - 1) * LINE_PX, height: LINE_PX }} data-testid="script-error-band" />
          </div>
        )}
        <textarea
          className="script-editor__text"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onScroll={(e) => sync(e.currentTarget.scrollTop)}
          aria-label={t('scripts.editor.label')}
          aria-describedby={describedBy}
          aria-invalid={errorLine !== null}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          wrap="off"
          style={{ lineHeight: `${LINE_PX}px`, paddingTop: PAD_PX, paddingBottom: PAD_PX }}
        />
      </div>
    </div>
  );
}
