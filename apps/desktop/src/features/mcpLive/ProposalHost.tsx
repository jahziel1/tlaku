import { useId, useMemo } from 'react';
import { t, tn } from '@/i18n';
import { normalizeLayers } from '@/lib/layers';
import { diffDocuments } from '@/features/versions/diff';
import { tabDoc, tabLabel, tabViews, useStore } from '@/store';
import { Modal } from '@/ui/Modal';
import { requestAdjust } from '@/features/scripts/scriptsStore';
import { decideProposal, isJobOrigin } from './handlers';
import { ProposalPreview } from './ProposalPreview';
import { useProposals, type Proposal } from './proposalStore';
import './mcpLive.css';

/** Frase con lo que cambia la propuesta respecto del diseño actual. */
export function summarizeDiff(added: number, changed: number, removed: number): string {
  const parts: string[] = [];
  if (added > 0) parts.push(tn('help.mcp.proposal.added', added));
  if (changed > 0) parts.push(tn('help.mcp.proposal.changed', changed));
  if (removed > 0) parts.push(tn('help.mcp.proposal.removed', removed));
  return parts.length > 0 ? parts.join(', ') : t('help.mcp.proposal.noObjectChanges');
}

function ProposalDialog({ proposal }: { proposal: Proposal }) {
  const titleId = useId();
  const current = useStore((s) => tabDoc(s, proposal.tabId));
  const name = useStore((s) => {
    const v = tabViews(s).find((e) => e.id === proposal.tabId);
    return v ? tabLabel(v, s.tabs.length > 1) : proposal.tabId;
  });
  const blocked = useStore((s) => isJobOrigin(s, proposal.tabId));
  const compare = useMemo(() => {
    if (!current) return null;
    const now = normalizeLayers(current);
    const next = normalizeLayers(proposal.document);
    const diff = diffDocuments(now, next);
    return {
      now,
      next,
      diff,
      // En «Propuesta» se resalta lo nuevo y lo modificado; en «Ahora», lo que la propuesta quita.
      add: new Set([...diff.added, ...diff.changed].map((o) => o.id)),
      gone: new Set(diff.removed.map((o) => o.id)),
    };
  }, [current, proposal.document]);

  const script = proposal.source === 'script';
  const discard = () => decideProposal(proposal.id, 'discarded');
  return (
    <Modal labelId={titleId} onClose={discard} backdropClassName="modal" cardClassName="modal__card mcp-prop" initialFocus="[data-autofocus]" guardOutside>
      <div className="modal__head">
        <div className="mcp-prop__head">
          <h2 id={titleId} className="modal__title">
            {t(script ? 'scripts.proposal.title' : 'help.mcp.proposal.title')}
          </h2>
          <span className="hint mcp-prop__from">{t(script ? 'scripts.proposal.from' : 'help.mcp.proposal.from', { name, label: proposal.label })}</span>
        </div>
      </div>
      <div className="modal__body mcp-prop__body">
        <p className="hint">{t(script ? 'scripts.proposal.intro' : 'help.mcp.proposal.intro')}</p>
        {compare && (
          <div className="mcp-prop__panes">
            <figure className="mcp-prop__pane">
              <figcaption>{t('help.mcp.proposal.now')}</figcaption>
              <ProposalPreview doc={compare.now} highlight={compare.gone} alt={t('help.mcp.proposal.nowAlt')} />
            </figure>
            <figure className="mcp-prop__pane">
              <figcaption>{t('help.mcp.proposal.proposed')}</figcaption>
              <ProposalPreview doc={compare.next} highlight={compare.add} alt={t(script ? 'scripts.proposal.proposedAlt' : 'help.mcp.proposal.proposedAlt')} />
            </figure>
          </div>
        )}
        <p className="mcp-prop__summary" role="status">
          {compare ? summarizeDiff(compare.diff.added.length, compare.diff.changed.length, compare.diff.removed.length) : ''}
        </p>
        {!script && <p className="hint">{t('help.mcp.proposal.expires', { min: Math.max(1, Math.ceil(proposal.timeoutS / 60)) })}</p>}
        {blocked && (
          <p className="hint hint--danger" role="alert">
            {t('help.mcp.proposal.jobBlocked')}
          </p>
        )}
      </div>
      <div className="modal__foot mcp-prop__foot">
        <button type="button" className="btn mcp-prop__btn" data-autofocus="" onClick={discard}>
          {t('help.mcp.proposal.discard')}
        </button>
        {script && (
          <button
            type="button"
            className="btn mcp-prop__btn"
            onClick={() => {
              // Descarta y vuelve al diálogo con los valores del formulario conservados y el foco en él.
              requestAdjust();
              discard();
            }}
          >
            {t('scripts.proposal.adjust')}
          </button>
        )}
        <button type="button" className="btn btn--accent mcp-prop__btn" disabled={blocked} onClick={() => decideProposal(proposal.id, 'applied')}>
          {t('help.mcp.proposal.apply')}
        </button>
      </div>
    </Modal>
  );
}

/**
 * Ventana de una propuesta del agente (modo propuesta del MCP en vivo) o de un script (diálogo «Scripts»): muestra el diseño actual y el
 * propuesto lado a lado, con Aplicar y Descartar. Va una a la vez (la más antigua primero). Nada de
 * esto toca la máquina.
 */
export function ProposalHost() {
  const first = useProposals((s) => s.open[0]);
  return first ? <ProposalDialog key={first.id} proposal={first} /> : null;
}
