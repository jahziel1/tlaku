import type { CsvTable } from '@/api/types';

/** Posición de la columna por nombre (exacto o sin mayúsculas) o por número desde 1. */
export function csvColumnIndex(csv: CsvTable, arg: string): number {
  const name = arg.trim();
  const exact = csv.headers.indexOf(name);
  if (exact >= 0) return exact;
  const lower = name.toLowerCase();
  const loose = csv.headers.findIndex((h) => h.toLowerCase() === lower);
  if (loose >= 0) return loose;
  if (/^\d+$/.test(name)) {
    const n = Number(name);
    if (n >= 1 && n <= csv.headers.length) return n - 1;
  }
  return -1;
}
