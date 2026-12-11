import { Modal } from '@/features/machine/Modal';
import { t } from '@/i18n';
import { resolveResume } from './queue';
import { describeOffer } from './queueResume';
import { useQueue } from './queueStore';

/** Lista corta de nombres de archivo (el resto se resume con «y N más»). */
const SHOWN = 6;
function names(list: readonly { name: string }[]): string {
  const shown = list.slice(0, SHOWN).map((c) => `«${c.name}»`);
  return list.length > SHOWN ? `${shown.join(', ')} ${t('queue.resume.more', { n: list.length - SHOWN })}` : shown.join(', ');
}

/**
 * «Retomar la cola»: al abrir la app, si la cola quedó a medias, se ofrece retomarla en el paso donde iba. Retomar
 * NO envía nada: la cola vuelve a pedir la confirmación del paso (material, área, lista de comprobación) y el
 * diálogo de inicio de siempre. Cerrar el aviso (Esc) la deja pausada con su avance, sin perder nada.
 */
export function QueueResumeDialog() {
  const offer = useQueue((s) => s.offer);
  if (!offer) return null;
  const d = describeOffer(offer);
  const later = () => resolveResume('later');
  return (
    <Modal
      title={t('queue.resume.title')}
      subtitle={t('queue.resume.subtitle', { done: d.done, total: d.total })}
      tone="warn"
      size="md"
      onClose={later}
      footer={
        <>
          <button type="button" className="btn btn--danger" onClick={() => resolveResume('discard')}>{t('queue.resume.discard')}</button>
          <button type="button" className="btn" onClick={() => resolveResume('restart')}>{t('queue.resume.restart')}</button>
          <button type="button" className="btn" onClick={later}>{t('queue.resume.later')}</button>
          <button type="button" className="btn btn--accent" data-autofocus onClick={() => resolveResume('resume')}>{t('queue.resume.resume')}</button>
        </>
      }
    >
      {d.next && <p>{t('queue.resume.next', { name: d.next.name, copy: d.nextCopy, copies: d.next.copies })}</p>}
      {d.interrupted && (
        <p className="queue__stepnote" role="note" data-testid="queue-resume-interrupted">
          {t('queue.resume.interrupted')}
        </p>
      )}
      {d.missing.length > 0 && (
        <p className="hint hint--danger" role="alert" data-testid="queue-resume-missing">
          {t('queue.resume.missing', { names: names(d.missing) })}
        </p>
      )}
      {d.changed.length > 0 && (
        <p className="hint hint--warn" role="status" data-testid="queue-resume-changed">
          {t('queue.resume.changed', { names: names(d.changed) })}
        </p>
      )}
      {d.dropped > 0 && <p className="hint">{t('queue.resume.dropped', { n: d.dropped })}</p>}
      <p className="hint">{t('queue.resume.safety')}</p>
    </Modal>
  );
}
