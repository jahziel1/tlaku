import { AlignCenter, AlignLeft, AlignRight, Bold, Italic, LoaderCircle, TriangleAlert } from 'lucide-react';
import { useEffect, useMemo, useRef } from 'react';
import { useShallow } from 'zustand/react/shallow';
import type { TextAlign, TextVAlign } from '@/api/types';
import { CodesDialogHost } from '@/features/codes';
import { InsertVariable, VariablesHost, useVariablesUi } from '@/features/variables';
import { variableExamples } from '@/features/variables/insert';
import { isTemplate } from '@/features/variables/syntax';
import { getLanguage, t } from '@/i18n';
import { objectBounds } from '@/lib/geometry';
import { useStore } from '@/store';
import { NumberField } from '@/ui/NumberField';
import { convertTextToPaths, editText, guideCandidates } from './convert';
import { FontPicker } from './FontPicker';
import { effectiveFont, isLineFamily, pickDefaultFont, useFonts } from './fonts';
import { KerningSection } from './KerningSection';
import { OpenTypeSection } from './OpenTypeSection';
import { useOutlineSync } from './outlineSync';
import { choosePanelSide, PANEL_WIDTH, screenBox } from './placement';
import { isTextObject, type TextDesignObject } from './signature';
import { importShxFonts } from './shx';
import { selectStatus, useTextStatus } from './status';
import './text.css';

const ALIGNS: { value: TextAlign; icon: typeof AlignLeft; key: 'text.align.left' | 'text.align.center' | 'text.align.right' }[] = [
  { value: 'left', icon: AlignLeft, key: 'text.align.left' },
  { value: 'center', icon: AlignCenter, key: 'text.align.center' },
  { value: 'right', icon: AlignRight, key: 'text.align.right' },
];

const VALIGNS: { value: TextVAlign; key: 'text.valign.baseline' | 'text.valign.top' | 'text.valign.middle' | 'text.valign.bottom' }[] = [
  { value: 'baseline', key: 'text.valign.baseline' },
  { value: 'top', key: 'text.valign.top' },
  { value: 'middle', key: 'text.valign.middle' },
  { value: 'bottom', key: 'text.valign.bottom' },
];

/**
 * Panel que flota sobre el lienzo cuando la selección es un solo texto. Además mantiene al día
 * el contorno de todos los textos del documento (aunque no estén seleccionados).
 */
export function TextPanel() {
  useOutlineSync();
  const id = useStore((s) => (s.selectedIds.length === 1 ? s.selectedIds[0]! : null));
  const obj = useStore((s) => (id ? s.doc.objects.find((o) => o.id === id) : undefined));
  return (
    <>
      {/* El diálogo "Insertar código" (portal) lo monta este panel, que el shell ya incluye siempre. */}
      <CodesDialogHost />
      {/* Diálogo "Texto variable" y la carga del CSV y del reloj para los textos con variables. */}
      <VariablesHost />
      {obj && isTextObject(obj) ? <TextEditor key={obj.id} obj={obj} /> : null}
    </>
  );
}

/** Contenido del panel para un texto (exportado para pruebas). */
export function TextEditor({ obj }: { obj: TextDesignObject }) {
  const text = obj.kind;
  const id = obj.id;
  const { fonts, loading } = useFonts();
  const status = useTextStatus(selectStatus(id));
  const areaRef = useRef<HTMLTextAreaElement>(null);
  const view = useStore(useShallow((s) => ({ zoom: s.zoom, panX: s.panX, panY: s.panY, w: s.viewport.width, h: s.viewport.height })));
  const showTemplate = useVariablesUi((s) => s.showTemplate);
  const setShowTemplate = useVariablesUi((s) => s.setShowTemplate);
  const candidates = useStore(useShallow((s) => guideCandidates(s.doc, id).map((o) => o.id)));

  // El foco va al contenido en cuanto aparece el panel y cada vez que el lienzo lo pide
  // (`textFocusToken`: doble clic sobre un texto ya seleccionado), con el cursor al final.
  const focusToken = useStore((s) => s.textFocusToken);
  useEffect(() => {
    const el = areaRef.current;
    if (!el) return;
    el.focus({ preventScroll: true });
    el.setSelectionRange(el.value.length, el.value.length);
  }, [focusToken]);

  const side = useMemo(() => {
    const b = objectBounds(obj);
    return choosePanelSide(b ? screenBox(view, b) : null, view.w);
  }, [obj, view]);

  const fallbackFont = useMemo(() => pickDefaultFont(fonts), [fonts]);
  // Una fuente de un trazo da líneas abiertas: no tiene negrita, cursiva ni contornos que soldar.
  const lineFont = isLineFamily(fonts, text.font_family.trim() || fallbackFont);
  const onPath = text.on_path;
  const target = onPath?.object_id ?? '';
  const hasOutline = text.outline.length > 0;
  const convertReason = status.busy ? t('text.convert.reasonBusy') : !hasOutline ? t('text.convert.reasonEmpty') : null;

  const set = (patch: Parameters<typeof editText>[1], field: string) => editText(id, patch, field);

  return (
    <div className="text-host" style={{ width: view.w, height: view.h, marginTop: -view.h }}>
      <section
        className={`text-panel text-panel--${side}`}
        style={{ width: Math.min(PANEL_WIDTH, Math.max(0, view.w - 16)) }}
        aria-label={t('text.panel.label')}
      >
        <header className="text-panel__head">
          <h2 className="panel-title">{t('text.panel.title')}</h2>
          {status.busy && (
            <span className="text-panel__busy" role="status">
              <LoaderCircle size={13} className="text-panel__spin" aria-hidden="true" />
              {t('text.status.busy')}
            </span>
          )}
        </header>

        <div className="field">
          <label className="field__label" htmlFor={`text-content-${id}`}>{t('text.field.text')}</label>
          <textarea
            id={`text-content-${id}`}
            ref={areaRef}
            className="input text-panel__area"
            rows={3}
            value={text.text}
            placeholder={t('text.field.textPlaceholder')}
            spellCheck={false}
            onChange={(e) => set({ text: e.target.value }, 'text')}
            onKeyDown={(e) => {
              if (e.key === 'Escape') e.currentTarget.blur();
            }}
          />
        </div>

        <InsertVariable value={text.text} areaRef={areaRef} onChange={(v) => set({ text: v }, 'text')} />
        {isTemplate(text.text) && (
          <div className="text-panel__row">
            <label className="text-panel__check" title={t('variables.canvas.templateHint')}>
              <input type="checkbox" checked={showTemplate} onChange={(e) => setShowTemplate(e.target.checked)} />
              {t('variables.canvas.templateShort')}
            </label>
            <button type="button" className="btn" onClick={() => useVariablesUi.getState().show()}>
              {t('variables.panel.open')}
            </button>
          </div>
        )}
        {!isTemplate(text.text) && (
          <p className="hint text-panel__hint">
            {t('variables.panel.syntaxHint', { examples: variableExamples(getLanguage()) })}{' '}
            <button type="button" className="btn" onClick={() => useVariablesUi.getState().show()}>{t('variables.panel.open')}</button>
          </p>
        )}

        <div className="field text-panel__fontrow">
          <span className="field__label">{t('text.field.font')}</span>
          <FontPicker
            value={text.font_family}
            fallback={fallbackFont}
            families={fonts}
            loading={loading}
            onPick={(family) => set({ font_family: family }, 'font')}
          />
          {lineFont && <p className="hint text-panel__linehint">{t('text.line.hint')}</p>}
          {/^hershey\b/i.test(text.font_family.trim() || fallbackFont) && (
            <p className="hint text-panel__linehint">{t('text.line.credit')}</p>
          )}
          <button type="button" className="btn" title={t('text.shx.importTitle')} onClick={() => void importShxFonts()}>
            {t('text.shx.import')}
          </button>
        </div>

        <div className="text-panel__row">
          <button type="button" className="icon-btn icon-btn--boxed" aria-pressed={text.bold} disabled={lineFont} title={t('text.style.bold')} aria-label={t('text.style.bold')} onClick={() => set({ bold: !text.bold }, 'bold')}>
            <Bold size={15} aria-hidden="true" />
          </button>
          <button type="button" className="icon-btn icon-btn--boxed" aria-pressed={text.italic} disabled={lineFont} title={t('text.style.italic')} aria-label={t('text.style.italic')} onClick={() => set({ italic: !text.italic }, 'italic')}>
            <Italic size={15} aria-hidden="true" />
          </button>
          <span className="text-panel__sep" aria-hidden="true" />
          <div role="group" aria-label={t('text.align.label')} className="text-panel__aligns">
            {ALIGNS.map(({ value, icon: Icon, key }) => (
              <button key={value} type="button" className="icon-btn icon-btn--boxed" aria-pressed={text.align === value} title={t(key)} aria-label={t(key)} onClick={() => set({ align: value }, 'align')}>
                <Icon size={15} aria-hidden="true" />
              </button>
            ))}
          </div>
        </div>

        <div className="text-panel__grid">
          <NumberField label={t('text.field.size')} unit="mm" value={text.size_mm} min={0.1} max={2000} step={1} onCommit={(v) => set({ size_mm: v }, 'size')} />
          <NumberField label={t('text.field.letterSpacing')} unit="mm" value={text.letter_spacing_mm} min={-100} max={500} step={0.1} onCommit={(v) => set({ letter_spacing_mm: v }, 'spacing')} />
          <NumberField label={t('text.field.lineSpacing')} unit="×" value={text.line_spacing} min={0.1} max={10} step={0.1} onCommit={(v) => set({ line_spacing: v }, 'lines')} />
        </div>
        <p className="hint text-panel__hint">{t('text.field.sizeHint')} {t('text.field.lineSpacingHint')}</p>

        <div className="text-panel__grid text-panel__grid--2">
          <NumberField label={t('text.field.wordSpacing')} unit="mm" value={text.word_spacing_mm ?? 0} min={-100} max={500} step={0.5} onCommit={(v) => set({ word_spacing_mm: v === 0 ? undefined : v }, 'wordspacing')} />
          <div className="field">
            <label className="field__label" htmlFor={`text-valign-${id}`}>{t('text.field.valign')}</label>
            <select id={`text-valign-${id}`} className="select" value={text.valign ?? 'baseline'} onChange={(e) => set({ valign: e.target.value === 'baseline' ? undefined : (e.target.value as TextVAlign) }, 'valign')}>
              {VALIGNS.map(({ value, key }) => (
                <option key={value} value={value}>{t(key)}</option>
              ))}
            </select>
          </div>
        </div>
        <p className="hint text-panel__hint">{t('text.field.wordSpacingHint')} {t('text.field.valignHint')}</p>
        <label className="text-panel__check" title={t('text.field.uppercaseTitle')}>
          <input type="checkbox" checked={text.uppercase === true} onChange={(e) => set({ uppercase: e.target.checked ? true : undefined }, 'uppercase')} />
          {t('text.field.uppercase')}
        </label>

        <div className="text-panel__grid text-panel__grid--2">
          <NumberField
            label={t('text.field.bend')}
            unit="°"
            value={text.bend_deg ?? 0}
            min={-360}
            max={360}
            step={5}
            disabled={onPath !== null}
            onCommit={(v) => set({ bend_deg: v === 0 ? undefined : v }, 'bend')}
          />
          <label className="text-panel__check text-panel__check--end" title={lineFont ? t('text.field.weldedLine') : t('text.field.weldedTitle')}>
            <input
              type="checkbox"
              checked={text.welded === true}
              disabled={lineFont}
              onChange={(e) => set({ welded: e.target.checked ? true : undefined }, 'welded')}
            />
            {t('text.field.welded')}
          </label>
        </div>
        <p className="hint text-panel__hint">{onPath !== null ? t('text.field.bendIgnored') : t('text.field.bendHint')}</p>

        <OpenTypeSection kind={text} family={effectiveFont(fonts, text.font_family.trim() || fallbackFont).family} lineFont={lineFont} onChange={set} />
        <KerningSection kind={text} onChange={set} />

        <fieldset className="text-panel__path">
          <label className="text-panel__check">
            <input
              type="checkbox"
              checked={onPath !== null}
              disabled={onPath === null && candidates.length === 0}
              onChange={(e) =>
                set({ on_path: e.target.checked ? { object_id: candidates[0] ?? '', offset_mm: 0, flip: false } : null }, 'onpath')
              }
            />
            {t('text.onPath.enable')}
          </label>
          {onPath === null && candidates.length === 0 && <p className="hint">{t('text.onPath.none')}</p>}
          {onPath && (
            <>
              <div className="field">
                <label className="field__label" htmlFor={`text-guide-${id}`}>{t('text.onPath.target')}</label>
                <select
                  id={`text-guide-${id}`}
                  className="select"
                  value={target}
                  onChange={(e) => set({ on_path: { ...onPath, object_id: e.target.value } }, 'onpath')}
                >
                  {!candidates.includes(target) && <option value={target}>{target || '—'}</option>}
                  {candidates.map((cid) => (
                    <option key={cid} value={cid}>{cid}</option>
                  ))}
                </select>
              </div>
              <div className="text-panel__grid text-panel__grid--2">
                <NumberField label={t('text.onPath.offset')} unit="mm" value={onPath.offset_mm} step={1} onCommit={(v) => set({ on_path: { ...onPath, offset_mm: v } }, 'offset')} />
                <label className="text-panel__check text-panel__check--end">
                  <input type="checkbox" checked={onPath.flip} onChange={(e) => set({ on_path: { ...onPath, flip: e.target.checked } }, 'flip')} />
                  {t('text.onPath.flip')}
                </label>
              </div>
            </>
          )}
        </fieldset>

        {status.error && (
          <p className="warn-line text-panel__error" role="alert">
            <TriangleAlert size={14} aria-hidden="true" />
            <span>{status.error === t('text.onPath.missing') ? status.error : t('text.status.error', { message: status.error })}</span>
          </p>
        )}
        {status.warnings.length > 0 && (
          <ul className="text-panel__warns" aria-label={t('text.warn.title')}>
            {status.warnings.map((w) => (
              <li key={w} className="warn-line">
                <TriangleAlert size={14} aria-hidden="true" />
                <span>{w}</span>
              </li>
            ))}
          </ul>
        )}

        <div className="text-panel__foot">
          <button
            type="button"
            className="btn"
            aria-disabled={convertReason !== null}
            title={convertReason ?? t('text.convert.title')}
            onClick={() => convertReason === null && convertTextToPaths(id)}
          >
            {t('text.convert')}
          </button>
          {convertReason && <p className="hint">{convertReason}</p>}
        </div>
      </section>
    </div>
  );
}
