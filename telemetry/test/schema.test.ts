// El esquema v1 lo comparte la app (Rust): estas pruebas cuidan que el JSON sea coherente y portable.
import { describe, expect, it } from "vite-plus/test";
import schema from "../schema/v1.json";

const types = schema.types as Record<string, Record<string, unknown>>;

function refs(set: { required?: Record<string, string>; optional?: Record<string, string> }): string[] {
  return [...Object.values(set.required ?? {}), ...Object.values(set.optional ?? {})];
}

describe("esquema v1", () => {
  it("todo tipo que se usa existe", () => {
    const used = [
      ...refs(schema.batch),
      ...refs(schema.app),
      ...Object.values(schema.events).flatMap((e) => refs(e as { required: Record<string, string> })),
    ];
    for (const t of used) expect(types[t], t).toBeDefined();
  });

  it("todo tipo se usa (no queda lista muerta)", () => {
    const used = new Set([
      ...refs(schema.batch),
      ...refs(schema.app),
      ...Object.values(schema.events).flatMap((e) => refs(e as { required: Record<string, string> })),
    ]);
    for (const name of Object.keys(types)) expect(used.has(name), name).toBe(true);
  });

  it("los patrones compilan, llevan ^ y $ y usan solo sintaxis común con Rust", () => {
    for (const [name, def] of Object.entries(types)) {
      if (typeof def.pattern !== "string") continue;
      expect(() => new RegExp(def.pattern as string), name).not.toThrow();
      expect(def.pattern, name).toMatch(/^\^.*\$$/);
      expect(def.pattern, name).not.toMatch(/\(\?[=!<]|\\[1-9]|\\k</);
    }
  });

  it("solo crash_at admite ':' en un patrón y ninguno admite '/' ni '\\'", () => {
    for (const [name, def] of Object.entries(types)) {
      if (typeof def.pattern !== "string") continue;
      const re = new RegExp(def.pattern);
      for (const bad of ["/", "\\", "a/b", "a\\b", " /"]) {
        expect(re.test(bad), `${name} acepta ${JSON.stringify(bad)}`).toBe(false);
      }
      if (name !== "crash_at") expect(re.test("a:b"), `${name} acepta ':'`).toBe(false);
    }
  });

  it("los límites son los del diseño", () => {
    expect(schema.limits).toEqual({ max_bytes: 65536, max_events: 200 });
  });

  it("los tipos de evento son la lista cerrada del diseño", () => {
    expect(Object.keys(schema.events).sort()).toEqual(["crash", "error", "feature", "job", "machine", "session_start"]);
  });
});
