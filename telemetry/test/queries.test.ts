// Las consultas de D1 de telemetry/queries/ (08 a 11) corren contra el esquema de las migraciones.
// Las de Analytics Engine (01 a 07) no se pueden probar en local: usan la API SQL de Cloudflare.
import { beforeEach, describe, expect, it } from "vite-plus/test";
import q08 from "../queries/08-errores-por-dia.sql?raw";
import q09 from "../queries/09-errores-mas-frecuentes.sql?raw";
import q10 from "../queries/10-cierres-inesperados.sql?raw";
import q11 from "../queries/11-errores-sin-codigo.sql?raw";
import { resetDb, testEnv } from "./helpers.ts";

beforeEach(resetDb);

describe("consultas de D1", () => {
  it("devuelven lo guardado hoy y agrupan por código", async () => {
    const db = testEnv.DB;
    const today = new Date().toISOString().slice(0, 10);
    await db.batch([
      db.prepare("INSERT INTO errors VALUES (?, 'uncoded', 'machine.start', '0.1.5', 'macos', 3)").bind(today),
      db.prepare("INSERT INTO errors VALUES (?, 'gcode_zero_power', 'machine.start', '0.1.5', 'linux', 2)").bind(today),
      db.prepare("INSERT INTO crashes VALUES (?, 'rust', 'tlaku_raster::scan:196', '0.1.5', 'macos', 1)").bind(today),
    ]);
    expect((await db.prepare(q08).all()).results).toHaveLength(2);
    const top = (await db.prepare(q09).all<{ code: string; veces: number }>()).results;
    expect(top.map((r) => [r.code, r.veces])).toEqual([
      ["uncoded", 3],
      ["gcode_zero_power", 2],
    ]);
    expect((await db.prepare(q10).all()).results).toHaveLength(1);
    expect((await db.prepare(q11).all<{ place: string }>()).results.map((r) => r.place)).toEqual(["machine.start"]);
  });
});
