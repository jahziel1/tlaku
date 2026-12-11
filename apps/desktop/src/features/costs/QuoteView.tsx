import { useEffect, useId, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import { ArrowLeft, Printer } from 'lucide-react';
import { t } from '@/i18n';
import { usePref, useStore } from '@/store';
import { buildQuote, NOTES_MAX, PIECE_MAX, quoteThumbnail, sanitizeValidDays, VALID_DAYS_DEFAULT, VALID_DAYS_MAX } from './quote';
import { MAX_SHOP_CONTACT, MAX_SHOP_NAME, sanitizeQuoteShop } from './quoteShop';
import { QuoteSheet } from './QuoteSheet';
import { printQuote } from './quotePrint';
import type { CostCalc } from './useCostCalc';
import { useCostStore } from './costStore';
import './quote.css';

/** Nombre de la pieza que se propone: el del archivo sin su extensión. */
export function defaultPieceName(project: string | null): string {
  if (!project) return '';
  const dot = project.lastIndexOf('.');
  return dot > 0 ? project.slice(0, dot) : project;
}

/**
 * Vista «Cotización» del diálogo de costos: datos del taller (se recuerdan), pieza, validez y notas,
 * con la hoja a la derecha tal como saldrá en el papel. Imprime con el diálogo del sistema (de ahí
 * también se guarda en PDF).
 */
export function QuoteView({ calc, isoDate, onBack }: { calc: CostCalc; isoDate: string; onBack: () => void }) {
  const ids = { shop: useId(), contact: useId(), piece: useId(), days: useId(), notes: useId() };
  const shop = usePref('quoteShop');
  const setPref = useStore((s) => s.setPref);
  const preview = useStore((s) => s.preview);
  const currency = useCostStore((s) => s.sales.currency);

  // Los textos se editan en local y se guardan al salir del campo: una preferencia por tecla escribiría el disco sin parar.
  const [name, setName] = useState(shop.name);
  const [contact, setContact] = useState(shop.contact);
  const [piece, setPiece] = useState(() => defaultPieceName(calc.report.project));
  const [days, setDays] = useState(String(VALID_DAYS_DEFAULT));
  const [notes, setNotes] = useState('');
  const [showBreakdown, setShowBreakdown] = useState(false);
  const [printing, setPrinting] = useState(false);

  const saveShop = () => {
    const next = sanitizeQuoteShop({ name, contact });
    if (next.name !== shop.name || next.contact !== shop.contact) setPref('quoteShop', next);
  };

  const thumb = useMemo(() => quoteThumbnail(preview), [preview]);
  const data = useMemo(
    () =>
      buildQuote(
        calc.result,
        {
          shop: sanitizeQuoteShop({ name, contact }),
          piece,
          isoDate,
          validDays: sanitizeValidDays(days.trim() === '' ? 0 : Number(days)),
          notes,
          thumb,
          showBreakdown,
          quantity: calc.inputs.quantity,
          tag: calc.tag,
          currency,
        },
        (id) => t(`costs.line.${id}`),
      ),
    [calc.result, calc.inputs.quantity, calc.tag, name, contact, piece, isoDate, days, notes, thumb, showBreakdown, currency],
  );

  // Termina la impresión (diálogo del sistema cerrado, con o sin papel): se desmonta la hoja de impresión.
  useEffect(() => {
    if (!printing) return;
    return printQuote(() => setPrinting(false));
  }, [printing]);

  return (
    <>
      <div className="mc-modal__body quote__body">
        <section className="quote__form" aria-label={t('costs.quote.form')}>
          <p className="hint">{t('costs.quote.hint')}</p>
          <fieldset className="cost__group">
            <legend className="mc-sub">{t('costs.quote.shop')}</legend>
            <div className="field">
              <label htmlFor={ids.shop} className="field__label">{t('costs.quote.shopName')}</label>
              <input id={ids.shop} className="input" type="text" maxLength={MAX_SHOP_NAME} value={name} onChange={(e) => setName(e.target.value)} onBlur={saveShop} data-autofocus />
            </div>
            <div className="field">
              <label htmlFor={ids.contact} className="field__label">{t('costs.quote.shopContact')}</label>
              <textarea id={ids.contact} className="input" rows={3} maxLength={MAX_SHOP_CONTACT} value={contact} onChange={(e) => setContact(e.target.value)} onBlur={saveShop} />
            </div>
            <p className="hint">{t('costs.quote.shopHint')}</p>
          </fieldset>
          <fieldset className="cost__group">
            <legend className="mc-sub">{t('costs.quote.offer')}</legend>
            <div className="field">
              <label htmlFor={ids.piece} className="field__label">{t('costs.quote.piece')}</label>
              <input id={ids.piece} className="input" type="text" maxLength={PIECE_MAX} value={piece} onChange={(e) => setPiece(e.target.value)} />
            </div>
            <div className="field">
              <label htmlFor={ids.days} className="field__label">{t('costs.quote.validDays')}</label>
              <input id={ids.days} className="input" type="number" inputMode="numeric" min={0} max={VALID_DAYS_MAX} step={1} value={days} onChange={(e) => setDays(e.target.value)} />
            </div>
            <div className="field">
              <label htmlFor={ids.notes} className="field__label">{t('costs.quote.notes')}</label>
              <textarea id={ids.notes} className="input" rows={3} maxLength={NOTES_MAX} value={notes} onChange={(e) => setNotes(e.target.value)} />
            </div>
            <p className="hint">{t('costs.quote.fromCalc', { n: calc.inputs.quantity })}</p>
            <label className="mc-check">
              <input type="checkbox" checked={showBreakdown} onChange={(e) => setShowBreakdown(e.target.checked)} />
              {t('costs.quote.showBreakdown')}
            </label>
            {showBreakdown && <p className="hint hint--warn">{t('costs.quote.breakdownWarn')}</p>}
          </fieldset>
        </section>

        <section className="quote__preview" aria-label={t('costs.quote.preview')}>
          {data ? <QuoteSheet data={data} /> : <p className="hint" role="status">{t('costs.quote.noPrice')}</p>}
        </section>
      </div>
      <footer className="mc-modal__foot cost__foot">
        <button type="button" className="btn" onClick={onBack}>
          <ArrowLeft size={14} aria-hidden="true" />{t('costs.quote.back')}
        </button>
        <span className="hint cost__private">{t('costs.quote.printHint')}</span>
        <button type="button" className="btn btn--accent" disabled={!data || printing} onClick={() => setPrinting(true)}>
          <Printer size={14} aria-hidden="true" />{t('costs.quote.print')}
        </button>
      </footer>
      {printing && data && createPortal(<div id="quote-print-root"><QuoteSheet data={data} /></div>, document.body)}
    </>
  );
}
