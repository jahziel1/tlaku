// Qué se guarda de un lote ya validado. Nada de aquí lee la IP ni ninguna cabecera: la entrada es solo el lote.
//
// Analytics Engine (conteos): un punto por evento. Posición de los blobs (la consulta usa blob1..blob18):
//   1 tipo | 2 id (feature.id, error.code, crash.at, machine.err) | 3 versión | 4 os | 5 os_major | 6 arch
//   7 locale | 8 install | 9 ui | 10 kind | 11 fw | 12 result (job.result; machine: ok|fail) | 13 mode
//   14 where (error.where) | 15 bed | 16 min | 17 layers | 18 did (solo en session_start)
// doubles: 1 = conteo (feature.n, 1 en los demás), 2 = peso de muestreo (1 / SAMPLE_RATE).
// index: el tipo.
//
// D1 (errores agrupados): errors y crashes, con upsert de contador.

import type { Batch, Scalar, TelemetryEvent } from "./validate.ts";

export interface Point {
  indexes: [string];
  blobs: string[];
  doubles: [number, number];
}

export interface CountRow {
  day: string;
  a: string; // code | src
  b: string; // place | at
  version: string;
  os: string;
  count: number;
}

const s = (v: Scalar | undefined): string => (v === undefined ? "" : String(v));

function point(batch: Batch, ev: TelemetryEvent, weight: number): Point {
  const app = batch.app;
  const blobs = new Array<string>(18).fill("");
  blobs[0] = ev.t;
  blobs[2] = s(app.version);
  blobs[3] = s(app.os);
  blobs[4] = s(app.os_major);
  blobs[5] = s(app.arch);
  blobs[6] = s(app.locale);
  blobs[7] = s(app.install);
  blobs[8] = s(app.ui);
  let count = 1;
  switch (ev.t) {
    case "session_start":
      blobs[17] = batch.did;
      break;
    case "feature":
      blobs[1] = s(ev.id);
      count = ev.n as number;
      break;
    case "machine":
      blobs[1] = s(ev.err);
      blobs[9] = s(ev.kind);
      blobs[10] = s(ev.fw);
      blobs[11] = ev.ok === true ? "ok" : "fail";
      blobs[14] = s(ev.bed);
      break;
    case "job":
      blobs[9] = s(ev.kind);
      blobs[11] = s(ev.result);
      blobs[12] = s(ev.mode);
      blobs[15] = s(ev.min);
      blobs[16] = s(ev.layers);
      break;
    case "error":
      blobs[1] = s(ev.code);
      blobs[13] = s(ev.where);
      break;
    case "crash":
      blobs[1] = s(ev.at);
      blobs[9] = s(ev.src);
      break;
  }
  return { indexes: [ev.t], blobs, doubles: [count, weight] };
}

/** Un punto de Analytics Engine por evento (máx. 200 por lote, bajo el límite de 250 por petición). */
export function buildPoints(batch: Batch, weight = 1): Point[] {
  return batch.events.map((ev) => point(batch, ev, weight));
}

/** Errores y cierres del lote, sumados por clave (un error repetido es una fila). */
export function buildCountRows(batch: Batch, day: string): { errors: CountRow[]; crashes: CountRow[] } {
  const errors = new Map<string, CountRow>();
  const crashes = new Map<string, CountRow>();
  const add = (map: Map<string, CountRow>, a: string, b: string) => {
    const version = s(batch.app.version);
    const os = s(batch.app.os);
    const key = [a, b, version, os].join("\u0000");
    const row = map.get(key);
    if (row) row.count += 1;
    else map.set(key, { day, a, b, version, os, count: 1 });
  };
  for (const ev of batch.events) {
    if (ev.t === "error") add(errors, s(ev.code), s(ev.where));
    else if (ev.t === "crash") add(crashes, s(ev.src), s(ev.at));
  }
  return { errors: [...errors.values()], crashes: [...crashes.values()] };
}

/** Día en UTC (AAAA-MM-DD) para agrupar. El servidor fecha el lote; la app no manda la hora. */
export function utcDay(now: Date): string {
  return now.toISOString().slice(0, 10);
}

const UPSERT_ERROR =
  "INSERT INTO errors (day, code, place, version, os, count) VALUES (?, ?, ?, ?, ?, ?) " +
  "ON CONFLICT (day, code, place, version, os) DO UPDATE SET count = count + excluded.count";
const UPSERT_CRASH =
  "INSERT INTO crashes (day, src, at, version, os, count) VALUES (?, ?, ?, ?, ?, ?) " +
  "ON CONFLICT (day, src, at, version, os) DO UPDATE SET count = count + excluded.count";

/** Escribe errores y cierres en D1 en un solo lote atómico. No hace nada si no hay filas. */
export async function writeCounts(db: D1Database, rows: { errors: CountRow[]; crashes: CountRow[] }): Promise<void> {
  const stmts: D1PreparedStatement[] = [];
  for (const r of rows.errors) stmts.push(db.prepare(UPSERT_ERROR).bind(r.day, r.a, r.b, r.version, r.os, r.count));
  for (const r of rows.crashes) stmts.push(db.prepare(UPSERT_CRASH).bind(r.day, r.a, r.b, r.version, r.os, r.count));
  if (stmts.length > 0) await db.batch(stmts);
}

/** Retención: borra errores y cierres con más de `days` días. */
export async function purgeOld(db: D1Database, now: Date, days = 180): Promise<void> {
  const cutoff = utcDay(new Date(now.getTime() - days * 86_400_000));
  await db.batch([
    db.prepare("DELETE FROM errors WHERE day < ?").bind(cutoff),
    db.prepare("DELETE FROM crashes WHERE day < ?").bind(cutoff),
  ]);
}
