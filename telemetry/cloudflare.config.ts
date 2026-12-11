// Configuración del Worker de telemetría para el CLI `cf` (no hay wrangler.jsonc: `cf` usa este archivo).
// Se despliega en https://tlaku-telemetria.xolotlworks.com (dominio propio del dueño; un solo nivel para que lo cubra el
// certificado gratis *.xolotlworks.com). También responde en workers.dev. Pasos exactos en telemetry/README.md.
import { bindings, defineConfig, triggers } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

export default defineConfig({
  // La cuenta tiene varias organizaciones: sin esto `cf` no puede elegir en modo no interactivo.
  // Es la cuenta donde vive el dominio xolotlworks.com. No es un secreto.
  accountId: "e33961b38b2f930c12ebd5d015cfdbec",
  worker: {
    name: "telemetria",
    compatibilityDate: "2026-11-27",
    entrypoint,
    workersDev: true,
    domains: ["tlaku-telemetria.xolotlworks.com"],
    env: {
      DB: bindings.d1({ name: "tlaku_errors" }),
      USAGE: bindings.analyticsEngineDataset({ name: "tlaku_usage" }),
      // Fracción de instalaciones que se guarda (por `did`). 1 = todas. Bájala si Analytics Engine se acerca
      // al límite gratis; las consultas multiplican por el peso (doubles[2]).
      SAMPLE_RATE: bindings.text("1"),
    },
    // Retención: cada día a las 03:17 UTC borra de D1 lo que tenga más de 180 días.
    triggers: [triggers.scheduled({ schedule: "17 3 * * *" })],
  },
});
