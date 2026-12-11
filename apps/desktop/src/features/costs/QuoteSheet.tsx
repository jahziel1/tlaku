import { t } from '@/i18n';
import type { QuoteData } from './quote';

/**
 * La hoja de la cotización: lo que ve el cliente. La misma pieza se muestra en la vista previa del
 * diálogo y se imprime. Sin desglose interno salvo que `data.breakdown` venga con filas.
 */
export function QuoteSheet({ data }: { data: QuoteData }) {
  const { shop } = data;
  return (
    <article className="quote-sheet" data-testid="quote-sheet">
      <header className="quote-sheet__head">
        <div>
          {shop.name && <p className="quote-sheet__shop">{shop.name}</p>}
          {shop.contact && <p className="quote-sheet__contact">{shop.contact}</p>}
        </div>
        <div className="quote-sheet__meta">
          <h1 className="quote-sheet__title">{t('costs.quote.sheet.title')}</h1>
          <p>{t('costs.quote.sheet.date', { date: data.date })}</p>
          {data.validUntil && <p>{t('costs.quote.sheet.valid', { date: data.validUntil })}</p>}
        </div>
      </header>

      <div className="quote-sheet__piece">
        {data.thumb && <div className="quote-sheet__thumb" role="img" aria-label={t('costs.quote.sheet.thumb')} dangerouslySetInnerHTML={{ __html: data.thumb }} />}
        {data.piece && <p className="quote-sheet__name">{data.piece}</p>}
      </div>

      <table className="quote-sheet__table">
        <thead>
          <tr>
            <th scope="col">{t('costs.quote.sheet.col.piece')}</th>
            <th scope="col" className="num">{t('costs.quote.sheet.col.qty')}</th>
            <th scope="col" className="num">{t('costs.quote.sheet.col.unit')}</th>
            <th scope="col" className="num">{t('costs.quote.sheet.col.total')}</th>
          </tr>
        </thead>
        <tbody>
          <tr>
            <td>{data.piece || t('costs.quote.sheet.unnamed')}</td>
            <td className="num">{data.quantity}</td>
            <td className="num">{data.unitPrice}</td>
            <td className="num">{data.total}</td>
          </tr>
        </tbody>
        <tfoot>
          <tr>
            <th scope="row" colSpan={3}>{t('costs.quote.sheet.grand')}</th>
            <td className="num" data-testid="quote-total">{data.total}</td>
          </tr>
        </tfoot>
      </table>

      {data.notes && (
        <section className="quote-sheet__notes">
          <h2>{t('costs.quote.sheet.notes')}</h2>
          <p>{data.notes}</p>
        </section>
      )}

      {data.breakdown && (
        <section className="quote-sheet__breakdown" data-testid="quote-breakdown">
          <h2>{t('costs.quote.sheet.breakdown')}</h2>
          <table>
            <tbody>
              {data.breakdown.map((r) => (
                <tr key={r.label}>
                  <th scope="row">{r.label}</th>
                  <td className="num">{r.value}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}
    </article>
  );
}
