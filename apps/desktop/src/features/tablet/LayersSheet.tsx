import { Eye, EyeOff, X } from 'lucide-react';
import { useId, useMemo, useState } from 'react';
import type { LayerMode, LayerSettings } from '@/api/types';
import { FIELD_SPECS } from '@/features/layers/fields';
import { mmMinToMmS } from '@/features/layers/GalvoLayer';
import { minPowerApplies } from '@/features/layers/rules';
import { t } from '@/i18n';
import { assignObjectsToLayer } from '@/lib/layers';
import { selectActiveDevice, useStore } from '@/store';
import { NumberField } from '@/ui/NumberField';

const MODES: LayerMode[] = ['line', 'fill', 'image'];

// Estables: `NumberField` vuelve a escribir el texto cuando cambia `format`.
const fmtSpeed = (v: number) => String(Math.round(v));
const fmtGalvoSpeed = (v: number) => String(Math.round(v * 10) / 10);
const fmtPower = (v: number) => String(Math.round(v * 10) / 10);
const fmtPasses = (v: number) => String(Math.round(v));

/** Capa que se edita al abrir la hoja: la de la selección (si es una sola), la activa o la primera. */
export function initialLayerColor(layers: readonly LayerSettings[], selectionLayers: readonly string[], active: string | null): string | null {
  const has = (c: string | null | undefined) => (c ? (layers.find((l) => l.color.toLowerCase() === c.toLowerCase())?.color ?? null) : null);
  const unique = [...new Set(selectionLayers.map((c) => c.toLowerCase()))];
  return (unique.length === 1 ? has(unique[0]) : null) ?? has(active) ?? layers[0]?.color ?? null;
}

/**
 * Hoja «Capas» de la tablet: elegir la capa (o pasar la selección a ella) y cambiar su modo, velocidad en
 * mm/min, potencia de 0 a 100 %, pasadas y visibilidad. Usa `updateLayer` del documento (cada campo es un
 * paso de historial y viaja a la computadora como cualquier otro gesto). Sin materiales de la biblioteca:
 * esos leen el disco de la computadora.
 */
export function LayersSheet({ onClose }: { onClose: () => void }) {
  const id = useId();
  const layers = useStore((s) => s.doc.layers);
  const objects = useStore((s) => s.doc.objects);
  const selectedIds = useStore((s) => s.selectedIds);
  const activeLayer = useStore((s) => s.activeLayer);
  const isGalvo = useStore((s) => selectActiveDevice(s).kind === 'galvo');
  const selectionLayers = useMemo(() => {
    const ids = new Set(selectedIds);
    return objects.filter((o) => ids.has(o.id)).map((o) => o.layer);
  }, [objects, selectedIds]);
  const [picked, setPicked] = useState<string | null>(null);
  const color = picked && layers.some((l) => l.color === picked) ? picked : initialLayerColor(layers, selectionLayers, activeLayer);
  const layer = layers.find((l) => l.color === color);
  const set = (patch: Partial<LayerSettings>) => {
    if (color) useStore.getState().updateLayer(color, patch);
  };
  const showMin = layer ? minPowerApplies(layer) : false;
  const canMove = !!layer && selectedIds.length > 0 && selectionLayers.some((c) => c.toLowerCase() !== layer.color.toLowerCase());
  const moveSelection = () => {
    if (!layer) return;
    const s = useStore.getState();
    s.applyDocChange('history.changeLayer', (doc) => assignObjectsToLayer(doc, s.selectedIds, layer.color));
  };
  const pick = (c: string) => {
    setPicked(c);
    useStore.getState().setActiveLayer(c);
  };

  return (
    <section className="tablet-sheet tablet-sheet--layers" role="dialog" aria-modal="false" aria-labelledby={`${id}-title`}>
      <header className="tablet-sheet__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.layers.title')}
        </h2>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.sheet.close')} title={t('tablet.sheet.close')} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      {layers.length === 0 || !layer ? (
        <p className="tablet-sheet__text">{t('tablet.layers.empty')}</p>
      ) : (
        <>
          <div className="tablet-chips" role="group" aria-label={t('tablet.layers.pick')}>
            {layers.map((l) => (
              <button key={l.color} type="button" className="tablet-chip" aria-pressed={l.color === layer.color} onClick={() => pick(l.color)}>
                <span className="tablet-chip__swatch" style={{ background: l.color }} aria-hidden="true" />
                {l.name || l.color}
              </button>
            ))}
          </div>
          {canMove && (
            <button type="button" className="tablet-btn tablet-btn--wide" onClick={moveSelection}>
              {t('tablet.layers.move', { name: layer.name || layer.color })}
            </button>
          )}
          <div className="tablet-segment" role="group" aria-label={t('layers.mode')}>
            {MODES.map((m) => (
              <button key={m} type="button" className="tablet-btn tablet-btn--wide" aria-pressed={layer.mode === m} onClick={() => layer.mode !== m && set({ mode: m })}>
                {t(`tablet.layers.mode.${m}`)}
              </button>
            ))}
          </div>
          <div className="tablet-sheet__grid">
            {isGalvo ? (
              <NumberField
                label={t('galvo.layer.speed')}
                unit="mm/s"
                value={mmMinToMmS(layer.speed)}
                min={FIELD_SPECS.galvo_speed.min}
                max={FIELD_SPECS.galvo_speed.max}
                format={fmtGalvoSpeed}
                onCommit={(v) => set({ speed: v * 60 })}
              />
            ) : (
              <NumberField
                label={t('layers.speed')}
                unit="mm/min"
                value={layer.speed}
                min={FIELD_SPECS.speed.min}
                max={FIELD_SPECS.speed.max}
                step={FIELD_SPECS.speed.step}
                format={fmtSpeed}
                onCommit={(v) => set({ speed: Math.round(v) })}
              />
            )}
            <NumberField
              label={t('layers.power')}
              unit="%"
              value={layer.power}
              min={showMin ? layer.min_power : FIELD_SPECS.power.min}
              max={FIELD_SPECS.power.max}
              step={FIELD_SPECS.power.step}
              format={fmtPower}
              onCommit={(v) => set({ power: v })}
            />
            <NumberField label={t('layers.passes')} value={layer.passes} min={FIELD_SPECS.passes.min} max={FIELD_SPECS.passes.max} step={1} format={fmtPasses} onCommit={(v) => set({ passes: Math.round(v) })} />
            <button type="button" className="tablet-btn tablet-btn--wide" aria-pressed={layer.visible} onClick={() => set({ visible: !layer.visible })}>
              {layer.visible ? <Eye size={20} aria-hidden="true" /> : <EyeOff size={20} aria-hidden="true" />}
              {t(layer.visible ? 'tablet.layers.visible' : 'tablet.layers.hidden')}
            </button>
          </div>
        </>
      )}
    </section>
  );
}
