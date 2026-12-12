import { Boxes, Camera, Ellipsis, FileCode, Layers, QrCode, Redo2, Settings, Shapes, Undo2 } from 'lucide-react';
import { useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useCommand } from '@/commands/useCommand';
import { COMMAND_ICONS } from '@/features/shell/icons';
import { t, type I18nKey } from '@/i18n';
import { useStore } from '@/store';
import type { ToolId } from '@/store/selection';
import { CodeSheet } from './CodeSheet';
import { LayersSheet } from './LayersSheet';
import { PartsSheet } from './PartsSheet';
import { ScriptsSheet } from './ScriptsSheet';
import { SettingsSheet } from './SettingsSheet';
import { useTabletSettings } from './tabletSettings';

/** Herramientas básicas de la barra inferior: lo que se hace con el lápiz o el dedo sobre el lienzo. */
export const MAIN_TOOLS = ['select', 'freehand', 'text', 'pan'] as const satisfies readonly ToolId[];
/** Las formas van agrupadas en un solo botón que despliega la fila. */
export const SHAPE_TOOLS = ['rect', 'ellipse', 'polygon', 'star', 'line'] as const satisfies readonly ToolId[];

/** Botón de una herramienta (ícono y nombre del comando, estado marcado y «no disponible» salen del registro). */
function ToolButton({ tool, onPicked }: { tool: ToolId; onPicked?: () => void }) {
  const id = `tool.${tool}`;
  const cmd = useCommand(id);
  const Icon = COMMAND_ICONS[id];
  return (
    <button
      type="button"
      className="tablet-btn"
      aria-label={cmd.label}
      title={cmd.label}
      aria-pressed={cmd.checked ?? false}
      aria-disabled={!cmd.enabled || undefined}
      onClick={() => {
        if (!cmd.enabled) return;
        cmd.run();
        onPicked?.();
      }}
    >
      {Icon && <Icon size={22} aria-hidden="true" />}
      <span className="tablet-btn__text">{t(`tablet.tool.${tool}` as I18nKey)}</span>
    </button>
  );
}

type MoreSheet = 'layers' | 'parts' | 'code' | 'scripts' | 'settings';

/** Las hojas del botón «Más»: capas, piezas de los generadores, códigos QR y ajustes. */
const MORE_SHEETS: { id: MoreSheet; Icon: typeof Layers }[] = [
  { id: 'layers', Icon: Layers },
  { id: 'parts', Icon: Boxes },
  { id: 'code', Icon: QrCode },
  { id: 'scripts', Icon: FileCode },
  { id: 'settings', Icon: Settings },
];

function SheetFor({ which, onClose }: { which: MoreSheet; onClose: () => void }) {
  if (which === 'layers') return <LayersSheet onClose={onClose} />;
  if (which === 'parts') return <PartsSheet onClose={onClose} />;
  if (which === 'scripts') return <ScriptsSheet onClose={onClose} />;
  if (which === 'settings') return <SettingsSheet onClose={onClose} />;
  return <CodeSheet onClose={onClose} />;
}

/** Las hojas flotan sobre el lienzo (`.tablet-editor__main`); sin editor alrededor (pruebas sueltas) quedan donde están. */
function inMain(nav: HTMLElement | null, sheet: ReactNode): ReactNode {
  const main = nav?.closest('.tablet-editor')?.querySelector('.tablet-editor__main');
  return main ? createPortal(sheet, main) : sheet;
}

export interface TabletToolbarProps {
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  /** Abre el selector de fotos del calco. */
  onTrace: () => void;
}

/**
 * Barra inferior de la tablet, al alcance del pulgar: deshacer y rehacer (siempre a la vista), las
 * herramientas básicas, las formas y el calco con la cámara. Cada control mide al menos 44 px
 * (`tablet.css`). Solo hay herramientas de dibujo: nada de máquina, archivos ni preferencias.
 */
export function TabletToolbar({ canUndo, canRedo, onUndo, onRedo, onTrace }: TabletToolbarProps) {
  const [shapesOpen, setShapesOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const [sheet, setSheet] = useState<MoreSheet | null>(null);
  const navRef = useRef<HTMLElement>(null);
  const leftHanded = useTabletSettings((s) => s.leftHanded);
  const tool = useStore((s) => s.activeTool);
  const shapeActive = (SHAPE_TOOLS as readonly string[]).includes(tool);
  const ShapeIcon = (shapeActive ? COMMAND_ICONS[`tool.${tool}`] : null) ?? Shapes;
  return (
    <nav ref={navRef} className={leftHanded ? 'tablet-bar tablet-bar--left' : 'tablet-bar'} aria-label={t('tablet.bar.label')}>
      <div className="tablet-bar__group" role="group" aria-label={t('tablet.bar.history')}>
        <button type="button" className="tablet-btn" aria-label={t('tablet.editor.undo')} disabled={!canUndo} onClick={onUndo}>
          <Undo2 size={22} aria-hidden="true" />
          <span className="tablet-btn__text">{t('tablet.editor.undo')}</span>
        </button>
        <button type="button" className="tablet-btn" aria-label={t('tablet.editor.redo')} disabled={!canRedo} onClick={onRedo}>
          <Redo2 size={22} aria-hidden="true" />
          <span className="tablet-btn__text">{t('tablet.editor.redo')}</span>
        </button>
      </div>
      <span className="tablet-bar__sep" aria-hidden="true" />
      <div className="tablet-bar__group tablet-bar__tools">
        {MAIN_TOOLS.slice(0, 2).map((id) => (
          <ToolButton key={id} tool={id} onPicked={() => setShapesOpen(false)} />
        ))}
        <div className="tablet-bar__shapes">
          <button
            type="button"
            className="tablet-btn"
            aria-label={t('tablet.bar.shapes')}
            aria-haspopup="true"
            aria-expanded={shapesOpen}
            aria-pressed={shapeActive}
            onClick={() => setShapesOpen((o) => !o)}
          >
            <ShapeIcon size={22} aria-hidden="true" />
            <span className="tablet-btn__text">{t('tablet.bar.shapes')}</span>
          </button>
          {shapesOpen && (
            <div className="tablet-bar__pop" role="group" aria-label={t('tablet.bar.shapesGroup')}>
              {SHAPE_TOOLS.map((id) => (
                <ToolButton key={id} tool={id} onPicked={() => setShapesOpen(false)} />
              ))}
            </div>
          )}
        </div>
        {MAIN_TOOLS.slice(2).map((id) => (
          <ToolButton key={id} tool={id} onPicked={() => setShapesOpen(false)} />
        ))}
      </div>
      <span className="tablet-bar__sep" aria-hidden="true" />
      <button type="button" className="tablet-btn tablet-btn--accent" aria-label={t('tablet.bar.trace')} onClick={onTrace}>
        <Camera size={22} aria-hidden="true" />
        <span className="tablet-btn__text">{t('tablet.bar.traceShort')}</span>
      </button>
      <div className="tablet-bar__shapes">
        <button
          type="button"
          className="tablet-btn"
          aria-label={t('tablet.bar.more')}
          aria-haspopup="true"
          aria-expanded={moreOpen}
          aria-pressed={sheet !== null}
          onClick={() => {
            setShapesOpen(false);
            setMoreOpen((o) => !o);
          }}
        >
          <Ellipsis size={22} aria-hidden="true" />
          <span className="tablet-btn__text">{t('tablet.bar.more')}</span>
        </button>
        {moreOpen && (
          <div className="tablet-bar__pop tablet-bar__pop--end" role="group" aria-label={t('tablet.bar.moreGroup')}>
            <ToolButton tool="measure" onPicked={() => setMoreOpen(false)} />
            {MORE_SHEETS.map(({ id, Icon }) => (
              <button
                key={id}
                type="button"
                className="tablet-btn"
                aria-pressed={sheet === id}
                onClick={() => {
                  setSheet(sheet === id ? null : id);
                  setMoreOpen(false);
                }}
              >
                <Icon size={22} aria-hidden="true" />
                <span className="tablet-btn__text">{t(`tablet.more.${id}`)}</span>
              </button>
            ))}
          </div>
        )}
      </div>
      {sheet && inMain(navRef.current, <SheetFor which={sheet} onClose={() => setSheet(null)} />)}
    </nav>
  );
}
