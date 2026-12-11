/**
 * Imprime la cotización con el diálogo de impresión del sistema (de ahí también se guarda en PDF).
 * Es la misma vía que el tablero de calibración de la cámara: una clase en `<html>` esconde todo menos
 * `#quote-print-root` (que el llamador monta en `document.body`) y se llama a `window.print()`.
 *
 * Devuelve la función que deshace todo (por si el componente se desmonta antes de que termine).
 * `onDone` se llama una sola vez cuando el diálogo del sistema se cierra.
 */
export const QUOTE_PRINT_CLASS = 'quote-printing';

export function printQuote(onDone: () => void): () => void {
  const root = document.documentElement;
  let finished = false;
  const finish = () => {
    if (finished) return;
    finished = true;
    root.classList.remove(QUOTE_PRINT_CLASS);
    window.removeEventListener('afterprint', finish);
    onDone();
  };
  root.classList.add(QUOTE_PRINT_CLASS);
  window.addEventListener('afterprint', finish);
  // La hoja se pinta en un tick; después, el diálogo de impresión del sistema.
  const timer = setTimeout(() => {
    try {
      window.print();
    } catch {
      finish();
    }
  }, 50);
  return () => {
    clearTimeout(timer);
    finished = true;
    root.classList.remove(QUOTE_PRINT_CLASS);
    window.removeEventListener('afterprint', finish);
  };
}
