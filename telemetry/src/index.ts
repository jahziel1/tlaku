// Worker de telemetría de Tlaku. Diseño: docs/diseno-telemetria.md.
//
//   POST /v1/batch  → valida el lote contra el esquema v1 y guarda conteos (Analytics Engine) y errores (D1).
//
// Privacidad: este código NUNCA lee la IP (`CF-Connecting-IP`, `X-Forwarded-For`) ni ninguna otra cabecera
// salvo `Content-Type` y `Content-Length` para decidir si acepta el cuerpo, y no escribe nada en los registros.
// Lo único que se guarda sale del lote validado (lista cerrada, sin texto libre) y del día en UTC.

import { LIMITS, validateBatch } from "./validate.ts";
import { buildCountRows, buildPoints, purgeOld, utcDay, writeCounts } from "./store.ts";

export interface Env {
  /** D1 `tlaku_errors`: errores y cierres agrupados por día. */
  DB: D1Database;
  /** Analytics Engine `tlaku_usage`: un punto por evento. */
  USAGE: AnalyticsEngineDataset;
  /** Fracción de instalaciones que se guarda, de 0 a 1 (por `did`). Vacío o ausente = 1. */
  SAMPLE_RATE?: string;
}

const JSON_HEADERS = { "content-type": "application/json", "cache-control": "no-store" };

function reject(status: number, error: string, extra: Record<string, string> = {}, headers: HeadersInit = {}): Response {
  return new Response(JSON.stringify({ error, ...extra }), { status, headers: { ...JSON_HEADERS, ...headers } });
}

/** Lee el cuerpo sin pasar de `max` bytes. Devuelve `null` si se pasa (se corta la lectura). */
async function readLimited(request: Request, max: number): Promise<Uint8Array | null> {
  const declared = request.headers.get("content-length");
  if (declared !== null && Number(declared) > max) return null;
  if (!request.body) return new Uint8Array(0);
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > max) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.byteLength;
  }
  return out;
}

/** Fracción de muestreo válida (0 < r <= 1); cualquier otra cosa cuenta como 1. */
function sampleRate(raw: string | undefined): number {
  const r = Number(raw);
  return raw && Number.isFinite(r) && r > 0 && r < 1 ? r : 1;
}

/** Una instalación entra o no entra entera ese día: se decide con el `did`, que ya es aleatorio. */
function sampled(did: string, rate: number): boolean {
  return rate >= 1 || parseInt(did.slice(0, 8), 16) / 0x1_0000_0000 < rate;
}

export async function handleBatch(request: Request, env: Env, now = new Date()): Promise<Response> {
  if (request.method !== "POST") return reject(405, "method_not_allowed", {}, { allow: "POST" });

  if (!(request.headers.get("content-type") ?? "").toLowerCase().includes("json")) {
    return reject(415, "content_type");
  }
  const body = await readLimited(request, LIMITS.max_bytes);
  if (body === null) return reject(413, "too_large");

  let input: unknown;
  try {
    input = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(body));
  } catch {
    return reject(400, "bad_json");
  }

  const checked = validateBatch(input);
  if (!checked.ok) return reject(400, "invalid", { field: checked.field, reason: checked.reason });

  const rate = sampleRate(env.SAMPLE_RATE);
  if (!sampled(checked.batch.did, rate)) return new Response(null, { status: 204 });

  try {
    await writeCounts(env.DB, buildCountRows(checked.batch, utcDay(now)));
    for (const p of buildPoints(checked.batch, 1 / rate)) env.USAGE.writeDataPoint(p);
  } catch {
    // Sin detalles: el error de la base podría llevar datos del lote. La app reintenta al siguiente arranque.
    return reject(500, "storage");
  }
  return new Response(null, { status: 204 });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/v1/batch") return handleBatch(request, env);
    return reject(404, "not_found");
  },

  // Cron diario: retención de 180 días en D1 (Analytics Engine borra solo a los 3 meses).
  async scheduled(controller, env) {
    await purgeOld(env.DB, new Date(controller.scheduledTime));
  },
} satisfies ExportedHandler<Env>;
