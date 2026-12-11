import { env } from "cloudflare:test";
import migration from "../migrations/0001_init.sql?raw";
import type { Env } from "../src/index.ts";
import type { Point } from "../src/store.ts";

export const testEnv = env as unknown as Env;

/** Aplica las migraciones de `telemetry/migrations/` a la D1 local de la prueba (limpia las tablas). */
export async function resetDb(): Promise<void> {
  const db = testEnv.DB;
  await db.batch([db.prepare("DROP TABLE IF EXISTS errors"), db.prepare("DROP TABLE IF EXISTS crashes")]);
  // `exec` de D1 parte por líneas; aquí se parte por `;` y se quitan los comentarios.
  const statements = migration
    .split("\n")
    .filter((l) => !l.trim().startsWith("--"))
    .join("\n")
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean);
  await db.batch(statements.map((s) => db.prepare(s)));
}

export const DID = "2b77c0de2b77c0de2b77c0de2b77c0de";
export const SID = "8f1c0a1b8f1c0a1b8f1c0a1b8f1c0a1b";

/** El lote de ejemplo del diseño (sección 2.1), con ids hexadecimales completos. */
export function validBatch(): Record<string, unknown> {
  return {
    v: 1,
    sid: SID,
    did: DID,
    app: { version: "0.1.5", os: "macos", os_major: "15", arch: "aarch64", locale: "es", install: "dmg", ui: "simple" },
    events: [
      { t: "session_start" },
      { t: "feature", id: "shapes.rect", n: 4 },
      { t: "machine", kind: "grbl", fw: "grbl 1.1h", bed: "400x400", ok: true },
      { t: "machine", kind: "ruida", fw: "", bed: "", ok: false, err: "ruida_no_ack" },
      { t: "job", kind: "grbl", mode: "mixed", result: "finished", min: "5-15", layers: "2-3" },
      { t: "error", code: "gcode_zero_power", where: "machine.start" },
      { t: "crash", src: "rust", at: "tlaku_raster::scan:196" },
    ],
  };
}

export function post(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("https://telemetria.test/v1/batch", {
    method: "POST",
    headers: { "content-type": "application/json", "user-agent": "Tlaku/0.1.5", ...headers },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
}

/** Un `USAGE` falso que recuerda lo que se le escribió. */
export function spyUsage(): { points: Point[]; binding: AnalyticsEngineDataset } {
  const points: Point[] = [];
  return {
    points,
    binding: { writeDataPoint: (p: unknown) => void points.push(p as Point) } as unknown as AnalyticsEngineDataset,
  };
}

export async function allRows(): Promise<{ errors: unknown[]; crashes: unknown[] }> {
  const errors = (await testEnv.DB.prepare("SELECT * FROM errors").all()).results;
  const crashes = (await testEnv.DB.prepare("SELECT * FROM crashes").all()).results;
  return { errors, crashes };
}
