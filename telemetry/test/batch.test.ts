import { SELF } from "cloudflare:test";
import { beforeEach, describe, expect, it } from "vite-plus/test";
import worker, { handleBatch } from "../src/index.ts";
import { purgeOld } from "../src/store.ts";
import { allRows, DID, post, resetDb, spyUsage, testEnv, validBatch } from "./helpers.ts";

beforeEach(resetDb);

type Mut = (b: Record<string, unknown>) => void;
const events = (b: Record<string, unknown>) => b.events as Record<string, unknown>[];
const app = (b: Record<string, unknown>) => b.app as Record<string, unknown>;

async function send(mut: Mut | string | null, headers: Record<string, string> = {}) {
  let body: unknown = validBatch();
  if (typeof mut === "function") mut(body as Record<string, unknown>);
  else if (typeof mut === "string") body = mut;
  return SELF.fetch(post(body, headers));
}

async function sendBad(mut: Mut) {
  const res = await send(mut);
  expect(res.status).toBe(400);
  return (await res.json()) as { error: string; field: string; reason: string };
}

describe("lote válido", () => {
  it("el lote de ejemplo del diseño da 204 sin cuerpo", async () => {
    const res = await send(null);
    expect(res.status).toBe(204);
    expect(await res.text()).toBe("");
  });

  it("guarda un punto por evento y errores y cierres agrupados", async () => {
    const usage = spyUsage();
    const res = await handleBatch(post(validBatch()), { ...testEnv, USAGE: usage.binding }, new Date("2026-12-10T12:00:00Z"));
    expect(res.status).toBe(204);

    expect(usage.points).toHaveLength(7);
    const feature = usage.points.find((p) => p.indexes[0] === "feature")!;
    expect(feature.blobs.slice(0, 5)).toEqual(["feature", "shapes.rect", "0.1.5", "macos", "15"]);
    expect(feature.doubles).toEqual([4, 1]);
    // `did` solo viaja en session_start.
    expect(usage.points.filter((p) => p.blobs[17] === DID).map((p) => p.indexes[0])).toEqual(["session_start"]);

    const rows = await allRows();
    expect(rows.errors).toEqual([
      { day: "2026-12-10", code: "gcode_zero_power", place: "machine.start", version: "0.1.5", os: "macos", count: 1 },
    ]);
    expect(rows.crashes).toEqual([
      { day: "2026-12-10", src: "rust", at: "tlaku_raster::scan:196", version: "0.1.5", os: "macos", count: 1 },
    ]);
  });

  it("un error repetido es una fila con contador", async () => {
    const b = validBatch();
    events(b).push({ t: "error", code: "gcode_zero_power", where: "machine.start" });
    const now = new Date("2026-12-10T12:00:00Z");
    await handleBatch(post(b), testEnv, now);
    await handleBatch(post(b), testEnv, now);
    const rows = await allRows();
    expect(rows.errors).toHaveLength(1);
    expect((rows.errors[0] as { count: number }).count).toBe(4);
  });

  it("acepta el lote aunque venga con 200 eventos", async () => {
    const res = await send((b) => {
      b.events = Array.from({ length: 200 }, () => ({ t: "feature", id: "shapes.rect", n: 1 }));
    });
    expect(res.status).toBe(204);
  });
});

describe("rechazos", () => {
  it("un campo desconocido en el lote, en app o en un evento da 400 con el campo", async () => {
    expect((await sendBad((b) => (b.extra = 1))).field).toBe("extra");
    expect((await sendBad((b) => (app(b).hostname = "x"))).field).toBe("app.hostname");
    expect((await sendBad((b) => (events(b)[1]!.note = "x"))).field).toBe("events[1].note");
  });

  it("un evento desconocido, sin tipo o que no es objeto da 400", async () => {
    expect((await sendBad((b) => events(b).push({ t: "keylog" }))).field).toBe("events[7].t");
    expect((await sendBad((b) => events(b).push({ id: "x" }))).field).toBe("events[7].t");
    expect((await sendBad((b) => events(b).push("session_start" as never))).field).toBe("events[7]");
  });

  it("faltan campos, tipos erróneos y valores fuera de la lista dan 400", async () => {
    expect((await sendBad((b) => delete b.did)).reason).toBe("falta el campo");
    expect((await sendBad((b) => (b.v = 2))).field).toBe("v");
    expect((await sendBad((b) => (app(b).os = "beos"))).field).toBe("app.os");
    expect((await sendBad((b) => (events(b)[1]!.n = "4"))).field).toBe("events[1].n");
    expect((await sendBad((b) => (events(b)[1]!.n = 0))).field).toBe("events[1].n");
    expect((await sendBad((b) => (events(b)[2]!.kind = "plasma"))).field).toBe("events[2].kind");
    expect((await sendBad((b) => (events(b)[2]!.ok = "yes"))).field).toBe("events[2].ok");
    expect((await sendBad((b) => (b.sid = "XYZ"))).field).toBe("sid");
    expect((await sendBad((b) => (b.events = []))).field).toBe("events");
    expect((await sendBad((b) => (b.events = {}))).field).toBe("events");
    expect((await sendBad((b) => (b.app = null))).field).toBe("app");
  });

  it("más de 200 eventos da 400", async () => {
    const body = await sendBad((b) => {
      b.events = Array.from({ length: 201 }, () => ({ t: "session_start" }));
    });
    expect(body.field).toBe("events");
  });

  it("un cuerpo de más de 64 KiB da 413, con o sin Content-Length", async () => {
    const big = JSON.stringify({ ...validBatch(), pad: "a".repeat(70_000) });
    expect((await SELF.fetch(post(big))).status).toBe(413);
    const stream = new ReadableStream({
      start(c) {
        c.enqueue(new TextEncoder().encode(big));
        c.close();
      },
    });
    const res = await handleBatch(
      new Request("https://telemetria.test/v1/batch", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: stream,
        duplex: "half",
      } as RequestInit),
      testEnv,
    );
    expect(res.status).toBe(413);
  });

  it("un JSON roto o un cuerpo que no es UTF-8 da 400", async () => {
    expect((await send('{"v":1,')).status).toBe(400);
    expect((await send("")).status).toBe(400);
    expect((await send("null")).status).toBe(400);
    expect((await send("[]")).status).toBe(400);
    const res = await SELF.fetch(
      new Request("https://telemetria.test/v1/batch", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: new Uint8Array([0x7b, 0xff, 0xfe, 0x7d]),
      }),
    );
    expect(res.status).toBe(400);
  });

  it("otro método da 405 con Allow: POST", async () => {
    for (const method of ["GET", "PUT", "DELETE", "PATCH", "OPTIONS"]) {
      const res = await SELF.fetch(new Request("https://telemetria.test/v1/batch", { method }));
      expect(res.status, method).toBe(405);
      expect(res.headers.get("allow")).toBe("POST");
    }
  });

  it("otra ruta da 404 y un Content-Type que no es JSON da 415", async () => {
    expect((await SELF.fetch(new Request("https://telemetria.test/", { method: "POST", body: "{}" }))).status).toBe(404);
    expect((await SELF.fetch(new Request("https://telemetria.test/v2/batch", { method: "POST", body: "{}" }))).status).toBe(404);
    const res = await SELF.fetch(
      new Request("https://telemetria.test/v1/batch", { method: "POST", headers: { "content-type": "text/plain" }, body: "{}" }),
    );
    expect(res.status).toBe(415);
  });

  it("un rechazo no guarda nada", async () => {
    const usage = spyUsage();
    const b = validBatch();
    events(b).push({ t: "keylog" });
    const res = await handleBatch(post(b), { ...testEnv, USAGE: usage.binding });
    expect(res.status).toBe(400);
    expect(usage.points).toHaveLength(0);
    expect(await allRows()).toEqual({ errors: [], crashes: [] });
  });
});

describe("ninguna ruta cabe en un campo de texto", () => {
  const PATHS = ["/Users/ana/diseño.svg", "C:\\Users\\ana\\a.svg", "a/b", "a\\b", "a:b", "../etc/passwd", "~/x", "\\\\srv\\share"];

  const targets: [string, Mut][] = [
    ["machine.fw", (b) => (events(b)[2]!.fw = "PATH")],
    ["machine.err", (b) => (events(b)[3]!.err = "PATH")],
    ["machine.bed", (b) => (events(b)[2]!.bed = "PATH")],
    ["feature.id", (b) => (events(b)[1]!.id = "PATH")],
    ["error.code", (b) => (events(b)[5]!.code = "PATH")],
    ["error.where", (b) => (events(b)[5]!.where = "PATH")],
    ["crash.at", (b) => (events(b)[6]!.at = "PATH")],
    ["app.version", (b) => (app(b).version = "PATH")],
    ["app.os_major", (b) => (app(b).os_major = "PATH")],
  ];

  for (const [name, set] of targets) {
    it(`rechaza rutas en ${name}`, async () => {
      for (const path of PATHS) {
        const res = await send((b) => {
          set(b);
          // Sustituye el marcador por la ruta de prueba, en el campo que `set` tocó.
          const text = JSON.stringify(b).replace('"PATH"', JSON.stringify(path));
          Object.assign(b, JSON.parse(text));
        });
        expect(res.status, `${name} = ${path}`).toBe(400);
      }
    });
  }

  it("crash.at admite módulo y línea, pero no una ruta con barras", async () => {
    expect((await send((b) => (events(b)[6]!.at = "Panel.tsx:12"))).status).toBe(204);
    expect((await send((b) => (events(b)[6]!.at = "/Users/ana/src/lib.rs:12"))).status).toBe(400);
    expect((await send((b) => (events(b)[6]!.at = "C:\\src\\lib.rs:12"))).status).toBe(400);
    expect((await send((b) => (events(b)[6]!.at = "src/lib.rs:12"))).status).toBe(400);
  });

  it("un lote válido no lleva '/', '\\' ni ':' fuera de crash.at", () => {
    const b = validBatch();
    for (const ev of events(b)) {
      for (const [k, v] of Object.entries(ev)) {
        if (ev.t === "crash" && k === "at") continue;
        if (typeof v === "string") expect(v, `${ev.t}.${k}`).not.toMatch(/[/\\:]/);
      }
    }
    for (const v of Object.values(app(b))) expect(String(v)).not.toMatch(/[/\\:]/);
  });
});

describe("sin guardar IPs", () => {
  const IPS = ["203.0.113.7", "2001:db8::7f", "198.51.100.23"];
  const headers = {
    "cf-connecting-ip": IPS[0]!,
    "x-forwarded-for": `${IPS[2]}, ${IPS[0]}`,
    "x-real-ip": IPS[0]!,
    "true-client-ip": IPS[0]!,
    "cf-connecting-ipv6": IPS[1]!,
    forwarded: `for=${IPS[0]}`,
  };

  it("ni los puntos de Analytics Engine ni las filas de D1 llevan la IP", async () => {
    const usage = spyUsage();
    const res = await handleBatch(post(validBatch(), headers), { ...testEnv, USAGE: usage.binding });
    expect(res.status).toBe(204);
    const stored = JSON.stringify({ points: usage.points, rows: await allRows() });
    for (const ip of IPS) expect(stored).not.toContain(ip);
  });

  it("la respuesta tampoco repite la IP, ni siquiera en un rechazo", async () => {
    const res = await SELF.fetch(post('{"v":', headers));
    expect(res.status).toBe(400);
    const text = await res.text();
    for (const ip of IPS) expect(text).not.toContain(ip);
  });

  it("las tablas de D1 no tienen ninguna columna que pueda llevarla", async () => {
    const cols: string[] = [];
    for (const table of ["errors", "crashes"]) {
      const info = await testEnv.DB.prepare(`PRAGMA table_info(${table})`).all<{ name: string }>();
      cols.push(...info.results.map((r) => r.name));
    }
    expect(cols.sort()).toEqual(
      ["at", "code", "count", "count", "day", "day", "os", "os", "place", "src", "version", "version"].sort(),
    );
  });
});

describe("muestreo por did", () => {
  const withRate = (rate: string) => ({ ...testEnv, SAMPLE_RATE: rate });
  const low = "00000000000000000000000000000001";
  const high = "ffffffff000000000000000000000001";

  it("con SAMPLE_RATE 0.5 una instalación entra entera o no entra, y el peso es 2", async () => {
    const kept = spyUsage();
    const a = { ...validBatch(), did: low };
    expect((await handleBatch(post(a), { ...withRate("0.5"), USAGE: kept.binding })).status).toBe(204);
    expect(kept.points).toHaveLength(7);
    expect(kept.points.every((p) => p.doubles[1] === 2)).toBe(true);

    const dropped = spyUsage();
    const b = { ...validBatch(), did: high };
    expect((await handleBatch(post(b), { ...withRate("0.5"), USAGE: dropped.binding })).status).toBe(204);
    expect(dropped.points).toHaveLength(0);
  });

  it("un valor ausente, vacío o absurdo cuenta como 1 (se guarda todo)", async () => {
    for (const rate of [undefined, "", "abc", "0", "-1", "7"]) {
      const usage = spyUsage();
      const b = { ...validBatch(), did: high };
      const res = await handleBatch(post(b), { ...testEnv, SAMPLE_RATE: rate, USAGE: usage.binding });
      expect(res.status).toBe(204);
      expect(usage.points, String(rate)).toHaveLength(7);
    }
  });
});

describe("retención (cron)", () => {
  it("borra errores y cierres de más de 180 días y deja el resto", async () => {
    const db = testEnv.DB;
    await db.batch([
      db.prepare("INSERT INTO errors VALUES ('2026-01-01','a','b','0.1.5','macos',1)"),
      db.prepare("INSERT INTO errors VALUES ('2026-12-01','a','b','0.1.5','macos',1)"),
      db.prepare("INSERT INTO crashes VALUES ('2026-01-01','rust','m:1','0.1.5','macos',1)"),
      db.prepare("INSERT INTO crashes VALUES ('2026-12-01','rust','m:1','0.1.5','macos',1)"),
    ]);
    await purgeOld(db, new Date("2026-12-10T03:17:00Z"));
    const rows = await allRows();
    expect(rows.errors).toHaveLength(1);
    expect(rows.crashes).toHaveLength(1);
    expect((rows.errors[0] as { day: string }).day).toBe("2026-12-01");
  });

  it("el Worker expone el manejador scheduled", () => {
    expect(typeof worker.scheduled).toBe("function");
  });
});
