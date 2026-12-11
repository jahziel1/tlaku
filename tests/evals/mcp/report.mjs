#!/usr/bin/env node
// Resumen de una o varias corridas de las evaluaciones MCP.
//   node tests/evals/mcp/report.mjs <carpeta-de-resultados> [<otra> ...]
// Con varias carpetas imprime un resumen por cada una y una tabla comparada por tarea.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../..");

export function loadRuns(dir) {
  const runs = [];
  for (const f of readdirSync(dir).filter((f) => f.endsWith(".jsonl"))) {
    for (const line of readFileSync(join(dir, f), "utf8").split("\n")) {
      if (!line.includes('"eval_summary"')) continue;
      try {
        const s = JSON.parse(line);
        if (s.type === "eval_summary") runs.push(s);
      } catch {
        // línea truncada
      }
    }
  }
  return runs;
}

const median = (xs) => {
  if (!xs.length) return 0;
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};
const pct = (a, b) => (b ? `${Math.round((100 * a) / b)}% (${a}/${b})` : "-");
const tokens = (r) => {
  const u = r.usage ?? {};
  return (u.input_tokens ?? 0) + (u.cache_creation_input_tokens ?? 0) + (u.cache_read_input_tokens ?? 0) + (u.output_tokens ?? 0);
};
const pad = (s, n) => String(s).padEnd(n);

function allTools() {
  const p = join(ROOT, "crates/tlaku-mcp/tests/golden/tools.json");
  return existsSync(p) ? JSON.parse(readFileSync(p, "utf8")).map((t) => t.name) : [];
}

function groupBy(xs, f) {
  const m = new Map();
  for (const x of xs) {
    const k = f(x);
    if (!m.has(k)) m.set(k, []);
    m.get(k).push(x);
  }
  return m;
}

export function summarize(dir) {
  const runs = loadRuns(dir);
  console.log(`\n=== ${dir} (${runs.length} corridas, modelo ${[...new Set(runs.map((r) => r.model))].join(",")}) ===`);
  const byTask = groupBy(runs, (r) => r.task);
  console.log(`\n${pad("tarea", 18)}${pad("split", 9)}${pad("acierto", 14)}${pad("llamadas(med)", 15)}${pad("errores", 9)}${pad("tokens(med)", 13)}costo`);
  for (const [id, rs] of [...byTask].sort()) {
    const cost = rs.reduce((a, r) => a + r.total_cost_usd, 0);
    console.log(
      pad(id, 18) + pad(rs[0].split, 9) + pad(pct(rs.filter((r) => r.pass).length, rs.length), 14) +
        pad(median(rs.map((r) => r.calls)), 15) + pad(rs.reduce((a, r) => a + r.errors, 0), 9) +
        pad(Math.round(median(rs.map(tokens))), 13) + cost.toFixed(3),
    );
  }
  console.log("\nPor split:");
  for (const [sp, rs] of [...groupBy(runs, (r) => r.split)].sort()) {
    console.log(`  ${pad(sp, 8)} acierto ${pct(rs.filter((r) => r.pass).length, rs.length)}, llamadas (mediana) ${median(rs.map((r) => r.calls))}, costo ${rs.reduce((a, r) => a + r.total_cost_usd, 0).toFixed(3)} USD`);
  }
  const total = runs.reduce((a, r) => a + r.total_cost_usd, 0);
  console.log(`  total    acierto ${pct(runs.filter((r) => r.pass).length, runs.length)}, tokens totales ${runs.reduce((a, r) => a + tokens(r), 0)}, costo ${total.toFixed(3)} USD`);

  const calls = new Map();
  const errs = new Map();
  const invalid = new Map();
  for (const r of runs) {
    for (const t of r.tool_uses) {
      calls.set(t.name, (calls.get(t.name) ?? 0) + 1);
      if (t.isError) errs.set(t.name, (errs.get(t.name) ?? 0) + 1);
      if (t.invalidArgs) invalid.set(t.name, (invalid.get(t.name) ?? 0) + 1);
    }
  }
  console.log("\nErrores por herramienta (errores/llamadas, de ellos con argumentos inválidos):");
  for (const [n, c] of [...calls].sort()) {
    if (errs.get(n)) console.log(`  ${pad(n, 30)} ${errs.get(n)}/${c}  (inválidos: ${invalid.get(n) ?? 0})`);
  }
  console.log(`Llamadas con argumentos inválidos: ${[...invalid.values()].reduce((a, b) => a + b, 0)} de ${[...calls.values()].reduce((a, b) => a + b, 0)}`);
  const never = allTools().filter((n) => !calls.has(n.replace(/^mcp__tlaku__/, "")));
  console.log(`Herramientas nunca usadas: ${never.join(", ") || "ninguna"}`);
  const fails = runs.filter((r) => !r.pass);
  if (fails.length) {
    console.log("\nFallos:");
    for (const r of fails) console.log(`  ${r.task}#${r.run}: ${r.checks.filter((c) => !c.ok).map((c) => c.msg).join(" | ").slice(0, 300)}`);
  }
  return { runs, byTask };
}

function main() {
  const dirs = process.argv.slice(2).map((d) => resolve(d));
  if (!dirs.length) {
    console.error("uso: node report.mjs <carpeta de resultados> [<otra>...]");
    process.exit(2);
  }
  const all = dirs.map((d) => ({ d, ...summarize(d) }));
  if (all.length > 1) {
    console.log("\n=== Comparación por tarea (aciertos) ===");
    const ids = [...new Set(all.flatMap((a) => [...a.byTask.keys()]))].sort();
    for (const id of ids) {
      console.log(pad(id, 18) + all.map((a) => pad(a.byTask.has(id) ? pct(a.byTask.get(id).filter((r) => r.pass).length, a.byTask.get(id).length) : "-", 16)).join(""));
    }
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
