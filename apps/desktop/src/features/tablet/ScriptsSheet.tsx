import { FileUp, Trash2, X } from 'lucide-react';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { ProposalPreview } from '@/features/mcpLive/ProposalPreview';
import { summarizeDiff } from '@/features/mcpLive/ProposalHost';
import { describeFailure, inspectScript, loadExample } from '@/features/scripts/scriptActions';
import { SCRIPT_EXAMPLES } from '@/features/scripts/scriptExamples';
import { initialScripts, loadScriptText, useScripts } from '@/features/scripts/scriptsStore';
import { ScriptParams } from '@/features/scripts/ScriptParams';
import { diffDocuments } from '@/features/versions/diff';
import { t, tn, type I18nKey } from '@/i18n';
import { normalizeLayers } from '@/lib/layers';
import { useStore } from '@/store';
import '@/features/scripts/scripts.css';
import '@/features/mcpLive/mcpLive.css';
import {
  applyProposal,
  deleteSaved,
  loadSaved,
  MAX_SAVED,
  nameFromFile,
  readScriptFile,
  runOnTablet,
  saveSource,
  type RunOutcome,
  type SavedScript,
  type TabletProposal,
} from './tabletScripts';

/** Lo que deja un aviso de la hoja: texto y si es un error. */
interface Notice {
  text: string;
  error: boolean;
}

/** Propuesta del script: el diseño de ahora y el propuesto lado a lado, con «Aplicar» y «Descartar». */
function Proposal({ proposal, onApply, onDiscard }: { proposal: TabletProposal; onApply: () => void; onDiscard: () => void }) {
  const current = useStore((s) => s.doc);
  const compare = useMemo(() => {
    const now = normalizeLayers(current);
    const next = normalizeLayers(proposal.document);
    const diff = diffDocuments(now, next);
    return {
      now,
      next,
      diff,
      add: new Set([...diff.added, ...diff.changed].map((o) => o.id)),
      gone: new Set(diff.removed.map((o) => o.id)),
    };
  }, [current, proposal.document]);
  return (
    <div className="tablet-scripts__proposal" role="group" aria-label={t('scripts.proposal.title')}>
      <p className="tablet-sheet__text">{t('tablet.scripts.proposalIntro', { name: proposal.name })}</p>
      <div className="mcp-prop__panes">
        <figure className="mcp-prop__pane">
          <figcaption>{t('help.mcp.proposal.now')}</figcaption>
          <ProposalPreview doc={compare.now} highlight={compare.gone} alt={t('help.mcp.proposal.nowAlt')} />
        </figure>
        <figure className="mcp-prop__pane">
          <figcaption>{t('help.mcp.proposal.proposed')}</figcaption>
          <ProposalPreview doc={compare.next} highlight={compare.add} alt={t('scripts.proposal.proposedAlt')} />
        </figure>
      </div>
      <p className="mcp-prop__summary" role="status">
        {summarizeDiff(compare.diff.added.length, compare.diff.changed.length, compare.diff.removed.length)}
      </p>
      {proposal.notes.length > 0 && (
        <ul className="tablet-sheet__text">
          {proposal.notes.map((n, i) => (
            <li key={i}>{n}</li>
          ))}
        </ul>
      )}
      <div className="tablet-sheet__actions">
        <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" onClick={onApply}>
          {t('help.mcp.proposal.apply')}
        </button>
        <button type="button" className="tablet-btn tablet-btn--wide" onClick={onDiscard}>
          {t('help.mcp.proposal.discard')}
        </button>
      </div>
    </div>
  );
}

/**
 * Hoja «Scripts» de la tablet (S3-B): ejemplos, scripts guardados en esta tablet y archivos `.tlakuscript`.
 * **El código se lee, no se edita** (se escribe en la computadora); aquí solo se ajustan los parámetros.
 * Abrir un archivo solo carga su texto: leer los parámetros y la «Vista previa» son pasos aparte, igual que
 * en la computadora. La vista previa corre el script en la computadora por el canal de la tablet; «Aplicar» es
 * una sola entrada de historial y «Descartar» no toca nada.
 */
export function ScriptsSheet({ onClose }: { onClose: () => void }) {
  const id = useId();
  const fileRef = useRef<HTMLInputElement>(null);
  const source = useScripts((s) => s.source);
  const error = useScripts((s) => s.error);
  const selected = useStore((s) => s.selectedIds.length);
  const [name, setName] = useState('');
  const [saved, setSaved] = useState<SavedScript[]>(() => loadSaved());
  const [notice, setNotice] = useState<Notice | null>(null);
  const [proposal, setProposal] = useState<TabletProposal | null>(null);
  const [outcome, setOutcome] = useState<RunOutcome | null>(null);
  const [running, setRunning] = useState(false);
  const [pendingDelete, setPendingDelete] = useState<string | null>(null);
  const alive = useRef(true);

  // Cada vez que se abre la hoja empieza vacía (lo recordado por script en la sesión se conserva).
  useEffect(() => {
    alive.current = true;
    useScripts.setState({ ...initialScripts(), remembered: useScripts.getState().remembered });
    return () => {
      alive.current = false;
    };
  }, []);

  const loaded = source.trim() !== '';
  const fresh = () => {
    setProposal(null);
    setOutcome(null);
    setPendingDelete(null);
  };

  const pickExample = (exampleId: string, title: string) => {
    fresh();
    useScripts.setState({ source: '', savedSource: '' });
    if (loadExample(exampleId)) {
      setName(title);
      setNotice(null);
      // Un ejemplo viene con la app: se lee su formulario enseguida.
      void inspectScript();
    }
  };

  const pickSaved = (s: SavedScript) => {
    fresh();
    loadScriptText(s.source, s.name);
    useScripts.setState({ open: false });
    setName(s.name);
    setNotice({ text: t('scripts.notice.opened', { name: s.name }), error: false });
  };

  const onFile = async (file: File) => {
    fresh();
    const read = await readScriptFile(file);
    if (!alive.current) return;
    if (!read.ok) {
      setNotice({ text: read.message, error: true });
      return;
    }
    // Solo se carga el texto: ni se lee la declaración ni se ejecuta nada.
    const label = nameFromFile(file.name);
    loadScriptText(read.text, label);
    useScripts.setState({ open: false });
    setName(label);
    setNotice({ text: t('scripts.notice.opened', { name: label }), error: false });
  };

  const save = () => {
    const out = saveSource(name, useScripts.getState().source);
    if (!out.ok) {
      setNotice({ text: t(`tablet.scripts.save.${out.reason}` as I18nKey, { max: MAX_SAVED, kib: 64 }), error: true });
      return;
    }
    setSaved(out.saved);
    setNotice({ text: t('tablet.scripts.save.done', { name: name.trim() || t('tablet.scripts.untitled') }), error: false });
  };

  const remove = (s: SavedScript) => {
    if (pendingDelete !== s.id) {
      setPendingDelete(s.id);
      return;
    }
    setSaved(deleteSaved(s.id));
    setPendingDelete(null);
    setNotice({ text: t('tablet.scripts.deleted', { name: s.name }), error: false });
  };

  const preview = async () => {
    if (running || !loaded) return;
    setRunning(true);
    setNotice(null);
    setOutcome(null);
    useScripts.setState({ error: null });
    const out = await runOnTablet();
    if (!alive.current) return;
    setRunning(false);
    if (out.kind === 'proposal') setProposal(out.proposal);
    else setOutcome(out);
  };

  const apply = () => {
    if (!proposal) return;
    if (applyProposal(proposal)) onClose();
    else {
      setProposal(null);
      setOutcome(null);
      setNotice({ text: t('scripts.proposal.expiredChange'), error: true });
    }
  };

  const failure = outcome?.kind === 'error' ? outcome.failure : error;
  return (
    <section className="tablet-sheet tablet-sheet--scripts" role="dialog" aria-modal="false" aria-labelledby={`${id}-title`}>
      <header className="tablet-sheet__head">
        <h2 id={`${id}-title`} className="tablet-sheet__title">
          {t('tablet.scripts.title')}
        </h2>
        <button type="button" className="tablet-btn tablet-btn--icon" aria-label={t('tablet.sheet.close')} title={t('tablet.sheet.close')} disabled={running} onClick={onClose}>
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      {proposal ? (
        <Proposal proposal={proposal} onApply={apply} onDiscard={() => setProposal(null)} />
      ) : (
        <>
          <p className="tablet-sheet__text">{t('tablet.scripts.intro')}</p>
          <div className="tablet-chips" role="group" aria-label={t('scripts.examples.label')}>
            {SCRIPT_EXAMPLES.map((e) => (
              <button key={e.id} type="button" className="tablet-chip" disabled={running} onClick={() => pickExample(e.id, t(e.title))}>
                {t(e.title)}
              </button>
            ))}
            <button type="button" className="tablet-chip" disabled={running} onClick={() => fileRef.current?.click()}>
              <FileUp size={18} aria-hidden="true" />
              {t('tablet.scripts.open')}
            </button>
          </div>
          <input
            ref={fileRef}
            type="file"
            accept=".tlakuscript,.js,.txt,text/plain,text/javascript"
            hidden
            aria-label={t('tablet.scripts.open')}
            onChange={(e) => {
              const f = e.target.files?.[0] ?? null;
              e.target.value = '';
              if (f) void onFile(f);
            }}
          />
          <div className="tablet-scripts__saved" role="group" aria-label={t('tablet.scripts.saved')}>
            <h3 className="tablet-scripts__sub">{t('tablet.scripts.saved')}</h3>
            {saved.length === 0 ? (
              <p className="tablet-sheet__text">{t('tablet.scripts.savedEmpty')}</p>
            ) : (
              <ul className="tablet-scripts__list">
                {saved.map((s) => (
                  <li key={s.id} className="tablet-scripts__item">
                    <button type="button" className="tablet-btn tablet-scripts__name" disabled={running} onClick={() => pickSaved(s)}>
                      {s.name}
                    </button>
                    <button
                      type="button"
                      className="tablet-btn"
                      data-danger={pendingDelete === s.id ? 'true' : undefined}
                      aria-label={t(pendingDelete === s.id ? 'tablet.scripts.deleteConfirm' : 'tablet.scripts.delete', { name: s.name })}
                      disabled={running}
                      onClick={() => remove(s)}
                    >
                      <Trash2 size={18} aria-hidden="true" />
                      {t(pendingDelete === s.id ? 'tablet.scripts.deleteSure' : 'tablet.scripts.delete', { name: s.name })}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
          {loaded && (
            <>
              <div className="tablet-scripts__code">
                <label htmlFor={`${id}-code`}>{t('tablet.scripts.code', { name })}</label>
                <textarea id={`${id}-code`} readOnly rows={8} spellCheck={false} value={source} aria-describedby={`${id}-codehint`} />
                <span id={`${id}-codehint`} className="hint">
                  {t('tablet.scripts.codeHint')}
                </span>
              </div>
              <ScriptParams />
              <div className="tablet-sheet__actions">
                <button type="button" className="tablet-btn tablet-btn--accent tablet-btn--wide" disabled={running} onClick={() => void preview()}>
                  {running ? t('tablet.scripts.computing') : t('scripts.preview')}
                </button>
                <button type="button" className="tablet-btn tablet-btn--wide" disabled={running} onClick={save}>
                  {t('tablet.scripts.save')}
                </button>
              </div>
            </>
          )}
        </>
      )}
      <p className="tablet-sheet__status" role={failure || notice?.error ? 'alert' : 'status'} data-kind={failure || notice?.error ? 'error' : 'info'}>
        {failure
          ? `${t('scripts.error.title')}: ${describeFailure(failure)}`
          : outcome?.kind === 'empty'
            ? t('scripts.result.empty')
            : running
              ? t('tablet.scripts.computing')
              : (notice?.text ?? '')}
      </p>
      {outcome?.kind === 'empty' && outcome.notes.length > 0 && (
        <ul className="tablet-sheet__text">
          {outcome.notes.map((n, i) => (
            <li key={i}>{n}</li>
          ))}
        </ul>
      )}
      {!proposal && loaded && <p className="tablet-sheet__text">{selected > 0 ? tn('scripts.selection', selected) : t('scripts.selection.none')}</p>}
    </section>
  );
}
