import { X } from 'lucide-react';
import { useId } from 'react';
import { type FreehandSettings, useFreehandTool } from '@/features/canvas/freehandTool';
import { t, type I18nKey } from '@/i18n';
import { useStore } from '@/store';
import { useTabletSettings } from './tabletSettings';

interface SwitchProps {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}

/** Un ajuste de sí o no: casilla grande con su explicación debajo. */
function Switch({ label, hint, checked, onChange }: SwitchProps) {
  const id = useId();
  return (
    <div className="tablet-switch">
      <label className="tablet-switch__row" htmlFor={id}>
        <input id={id} type="checkbox" className="tablet-switch__box" checked={checked} aria-describedby={hint ? `${id}-hint` : undefined} onChange={(e) => onChange(e.target.checked)} />
        <span className="tablet-switch__label">{label}</span>
      </label>
      {hint && (
        <p id={`${id}-hint`} className="tablet-sheet__text">
          {hint}
        </p>
      )}
    </div>
  );
}

const FREEHAND_SWITCHES: { key: keyof FreehandSettings; label: I18nKey; hint: I18nKey }[] = [
  { key: 'fingerDraws', label: 'tablet.settings.fingerDraws', hint: 'tablet.settings.fingerDraws.hint' },
  { key: 'recognizeShapes', label: 'tablet.settings.recognize', hint: 'tablet.settings.recognize.hint' },
  { key: 'snapAngles', label: 'tablet.settings.snapAngles', hint: 'tablet.settings.snapAngles.hint' },
];

/**
 * Hoja «Ajustes» de la tablet (se abre desde «Más»): el dedo también dibuja, reconocer formas al
 * sostener, enderezar los trazos, ajustes magnéticos y barra para zurdos. Todo se guarda en el navegador de
 * la tablet; nada viaja a la computadora.
 */
export function SettingsSheet({ onClose }: { onClose: () => void }) {
  const id = useId();
  const freehand = useFreehandTool();
  const snapEnabled = useStore((s) => s.snapEnabled);
  const snapGrid = useStore((s) => s.snapGrid);
  const leftHanded = useTabletSettings((s) => s.leftHanded);
  return (
    <section className="tablet-sheet tablet-sheet--settings" role="dialog" aria-modal="false" aria-labelledby={`${id}-title`}>
      <header className="tablet-sheet__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.settings.title')}
        </h2>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.sheet.close')} title={t('tablet.sheet.close')} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      <div className="tablet-settings">
        {FREEHAND_SWITCHES.map(({ key, label, hint }) => (
          <Switch key={key} label={t(label)} hint={t(hint)} checked={freehand[key]} onChange={(v) => freehand.patch({ [key]: v })} />
        ))}
        <Switch label={t('tablet.settings.snap')} hint={t('tablet.settings.snap.hint')} checked={snapEnabled} onChange={() => useStore.getState().toggleSnap()} />
        <Switch label={t('tablet.settings.snapGrid')} checked={snapGrid} onChange={() => useStore.getState().toggleSnapGrid()} />
        <Switch label={t('tablet.settings.leftHanded')} hint={t('tablet.settings.leftHanded.hint')} checked={leftHanded} onChange={(v) => useTabletSettings.getState().setLeftHanded(v)} />
      </div>
    </section>
  );
}
