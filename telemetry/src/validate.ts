// Validación estricta de un lote contra el esquema v1 (telemetry/schema/v1.json, compartido con la app).
// Lista cerrada: un campo o evento desconocido, un valor fuera de la enumeración o un texto que no cumpla su
// patrón se rechazan. Los patrones no dejan pasar '/', '\' ni ':' (salvo `crash.at`, que lleva ':' y nunca '/'),
// así que una ruta no cabe en ningún campo de texto.

import schemaJson from "../schema/v1.json";

export type Scalar = string | number | boolean;
export type TelemetryEvent = { t: string } & Record<string, Scalar>;

export interface Batch {
  sid: string;
  did: string;
  app: Record<string, Scalar>;
  events: TelemetryEvent[];
}

export type Validation = { ok: true; batch: Batch } | { ok: false; field: string; reason: string };

type TypeDef = { enum: string[] } | { pattern: string } | { int: { min: number; max: number } } | { bool: true };
type FieldSet = { required: Record<string, string>; optional?: Record<string, string> };

interface Schema {
  v: number;
  limits: { max_bytes: number; max_events: number };
  types: Record<string, TypeDef>;
  batch: FieldSet & { app: string; events: string };
  app: FieldSet;
  events: Record<string, FieldSet>;
}

const schema = schemaJson as unknown as Schema;

export const LIMITS = schema.limits;

// Los patrones se compilan una sola vez.
const patterns = new Map<string, RegExp>();
for (const [name, def] of Object.entries(schema.types)) {
  if ("pattern" in def) patterns.set(name, new RegExp(def.pattern));
}

const fail = (field: string, reason: string): Validation => ({ ok: false, field, reason });

function isObject(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

/** Comprueba un valor contra un tipo del esquema. Devuelve el motivo del rechazo, o `null` si cumple. */
function checkType(name: string, value: unknown): string | null {
  const def = schema.types[name];
  if (!def) return `tipo desconocido ${name}`;
  if ("enum" in def) {
    return typeof value === "string" && def.enum.includes(value) ? null : "valor fuera de la lista";
  }
  if ("pattern" in def) {
    if (typeof value !== "string" || value.length > 128) return "debe ser un texto corto";
    return patterns.get(name)!.test(value) ? null : "formato no permitido";
  }
  if ("int" in def) {
    if (typeof value !== "number" || !Number.isInteger(value)) return "debe ser un entero";
    return value >= def.int.min && value <= def.int.max ? null : "fuera de rango";
  }
  return typeof value === "boolean" ? null : "debe ser verdadero o falso";
}

/** Valida un objeto contra un conjunto de campos cerrado. Devuelve el primer problema o `null`. */
function checkFields(obj: Record<string, unknown>, set: FieldSet, path: string, skip: string[] = []): Validation | null {
  const optional = set.optional ?? {};
  for (const key of Object.keys(obj)) {
    if (skip.includes(key)) continue;
    if (!Object.hasOwn(set.required, key) && !Object.hasOwn(optional, key)) {
      return fail(`${path}${key}`, "campo desconocido");
    }
  }
  for (const [key, type] of Object.entries(set.required)) {
    if (!Object.hasOwn(obj, key)) return fail(`${path}${key}`, "falta el campo");
    const reason = checkType(type, obj[key]);
    if (reason) return fail(`${path}${key}`, reason);
  }
  for (const [key, type] of Object.entries(optional)) {
    if (!Object.hasOwn(obj, key)) continue;
    const reason = checkType(type, obj[key]);
    if (reason) return fail(`${path}${key}`, reason);
  }
  return null;
}

/** Valida un lote ya leído como JSON. No guarda nada ni lee cabeceras: solo el cuerpo. */
export function validateBatch(input: unknown): Validation {
  if (!isObject(input)) return fail("", "el lote debe ser un objeto");

  // `app` y `events` se validan aparte; el resto de campos del lote, aquí.
  const top = checkFields(input, schema.batch, "", ["app", "events"]);
  if (top) return top;

  if (!isObject(input.app)) return fail("app", "debe ser un objeto");
  const appErr = checkFields(input.app, schema.app, "app.");
  if (appErr) return appErr;

  const events = input.events;
  if (!Array.isArray(events)) return fail("events", "debe ser una lista");
  if (events.length === 0) return fail("events", "lista vacía");
  if (events.length > LIMITS.max_events) return fail("events", `más de ${LIMITS.max_events} eventos`);

  for (let i = 0; i < events.length; i++) {
    const ev: unknown = events[i];
    const path = `events[${i}].`;
    if (!isObject(ev)) return fail(`events[${i}]`, "debe ser un objeto");
    const t = ev.t;
    if (typeof t !== "string" || !Object.hasOwn(schema.events, t)) return fail(`${path}t`, "evento desconocido");
    const err = checkFields(ev, schema.events[t]!, path, ["t"]);
    if (err) return err;
  }

  return {
    ok: true,
    batch: {
      sid: input.sid as string,
      did: input.did as string,
      app: input.app as Record<string, Scalar>,
      events: events as TelemetryEvent[],
    },
  };
}
