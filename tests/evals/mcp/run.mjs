#!/usr/bin/env node
// Ejecutor de las evaluaciones del servidor MCP de Tlaku con un agente real (`claude -p`).
// Sin dependencias. Uso: node tests/evals/mcp/run.mjs --help
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync, appendFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { McpClient } from "./mcp_client.mjs";
import { verify } from "./verify.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../..");
const BIN = join(ROOT, "target/release/tlaku");

const HELP = `Evaluaciones del servidor MCP con un agente real (claude -p).

  node tests/evals/mcp/run.mjs [opciones]

  --split tune|holdout|all   qué tareas (por omisión tune)
  --only <id>[,<id>]         solo esas tareas
  --repeat K                 repeticiones por tarea (1; la corrida oficial usa 3)
  --model <modelo>           por omisión claude-haiku-5-5 (o la variable EVAL_MODEL)
  --max-usd <n>              tope de gasto de toda la corrida (3); al alcanzarlo se detiene
  --jobs <n>                 tareas en paralelo (3)
  --out <carpeta>            resultados (por omisión tests/evals/mcp/results/<fecha-hora>)
  --skip-build               no compilar antes (usa target/release/tlaku)
  --context                  mide cuántos tokens cuesta conectar el servidor (tools/list) y sale
`;

function parseArgs(argv) {
  const o = { split: "tune", repeat: 1, model: process.env.EVAL_MODEL || "claude-haiku-5-5", maxUsd: 3, jobs: 3, skipBuild: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const v = () => argv[++i];
    if (a === "--split") o.split = v();
    else if (a === "--only") o.only = v().split(",");
    else if (a === "--repeat") o.repeat = Number(v());
    else if (a === "--model") o.model = v();
    else if (a === "--max-usd") o.maxUsd = Number(v());
    else if (a === "--jobs") o.jobs = Number(v());
    else if (a === "--out") o.out = resolve(v());
    else if (a === "--skip-build") o.skipBuild = true;
    else if (a === "--context") o.context = true;
    else if (a === "--help" || a === "-h") {
      console.log(HELP);
      process.exit(0);
    } else {
      console.error(`opción desconocida: ${a}\n${HELP}`);
      process.exit(2);
    }
  }
  if (!["tune", "holdout", "all"].includes(o.split)) {
    console.error("--split debe ser tune, holdout o all");
    process.exit(2);
  }
  return o;
}

function loadTasks(o) {
  const dir = join(HERE, "tasks");
  let tasks = readdirSync(dir).filter((f) => f.endsWith(".json")).sort().map((f) => JSON.parse(readFileSync(join(dir, f), "utf8")));
  if (o.only) tasks = tasks.filter((t) => o.only.includes(t.id));
  else if (o.split !== "all") tasks = tasks.filter((t) => t.split === o.split);
  return tasks;
}

/** Opciones comunes de `claude -p`: solo las herramientas del servidor, nada de configuración del usuario. */
function claudeArgs(o, prompt, maxTurns, mcpFile, budget) {
  return [
    "-p", prompt,
    "--output-format", "stream-json", "--verbose",
    "--max-turns", String(maxTurns),
    "--mcp-config", mcpFile, "--strict-mcp-config",
    "--allowedTools", "mcp__tlaku__*",
    "--tools", "",
    "--permission-mode", "dontAsk",
    "--setting-sources", "",
    "--disable-slash-commands",
    "--no-session-persistence",
    "--model", o.model,
    "--max-budget-usd", budget.toFixed(2),
  ];
}

function runClaude(args, cwd) {
  return new Promise((res) => {
    const p = spawn("claude", args, { cwd, stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, ENABLE_TOOL_SEARCH: "false" } });
    let out = "";
    let err = "";
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    const timer = setTimeout(() => p.kill("SIGKILL"), 15 * 60 * 1000);
    p.on("close", (code) => {
      clearTimeout(timer);
      res({ code, out, err });
    });
  });
}

const INVALID_ARGS = /failed to deserialize|unknown field|missing field|invalid type|invalid value|Valid fields|ops\[\d+\]/i;

/** Extrae del flujo los tool_use, sus errores, el texto final y el resumen. */
export function parseStream(raw) {
  const events = [];
  for (const line of raw.split("\n")) {
    if (!line.trim()) continue;
    try { events.push(JSON.parse(line)); } catch { /* línea sin JSON */ }
  }
  const toolUses = [];
  const byId = new Map();
  let result = null;
  let init = null;
  let lastText = "";
  for (const e of events) {
    if (e.type === "system" && e.subtype === "init") init = e;
    if (e.type === "assistant") {
      for (const c of e.message?.content ?? []) {
        if (c.type === "tool_use") {
          const t = { id: c.id, name: String(c.name).replace(/^mcp__tlaku__/, ""), input: c.input, isError: false, invalidArgs: false };
          toolUses.push(t);
          byId.set(c.id, t);
        } else if (c.type === "text" && c.text.trim()) lastText = c.text;
      }
    }
    if (e.type === "user") {
      for (const c of e.message?.content ?? []) {
        if (c.type === "tool_result" && byId.has(c.tool_use_id)) {
          const t = byId.get(c.tool_use_id);
          const text = typeof c.content === "string" ? c.content : (c.content ?? []).map((x) => x.text ?? "").join("\n");
          t.isError = !!c.is_error;
          if (t.isError) {
            t.error = text.slice(0, 400);
            t.invalidArgs = INVALID_ARGS.test(text);
          }
        }
      }
    }
    if (e.type === "result") result = e;
  }
  return { events, toolUses, result, init, answer: result?.result ?? lastText };
}

async function runOne(o, task, run, outDir, spent) {
  const base = mkdtempSync(join(process.env.EVALS_TMP || tmpdir(), "tlaku-eval-"));
  const work = join(base, "work");
  mkdirSync(work);
  // El agente trabaja dentro de la carpeta permitida, como un usuario que abre su proyecto en ella.
  const cwd = work;
  for (const f of task.fixture ?? []) cpSync(join(HERE, "fixtures", f), join(work, f));
  const baseline = readdirSync(work);
  const mcpFile = join(base, "mcp.json");
  writeFileSync(mcpFile, JSON.stringify({ mcpServers: { tlaku: { type: "stdio", command: BIN, args: ["mcp", "--allow-dir", work] } } }));
  const budget = Math.max(0.05, Math.min(0.5, o.maxUsd - spent.total));
  const t0 = Date.now();
  const { code, out, err } = await runClaude(claudeArgs(o, task.prompt, task.max_turns, mcpFile, budget), cwd);
  const p = parseStream(out);
  const cost = p.result?.total_cost_usd ?? 0;
  spent.total += cost;
  let v = { pass: false, results: [{ ok: false, msg: "el agente no terminó (sin resultado)" }] };
  if (p.result) {
    const client = new McpClient(BIN, work);
    try {
      await client.init();
      v = await verify(task, { dir: work, answer: p.answer, toolUses: p.toolUses, client, baseline });
    } catch (e) {
      v = { pass: false, results: [{ ok: false, msg: `verificador: ${e}` }] };
    } finally {
      client.close();
    }
  }
  const summary = {
    type: "eval_summary", task: task.id, split: task.split, run, model: o.model,
    pass: v.pass, checks: v.results, answer: String(p.answer ?? "").slice(0, 1500),
    tool_uses: p.toolUses.map((t) => ({ name: t.name, input: t.input, isError: t.isError, invalidArgs: t.invalidArgs, error: t.error })),
    calls: p.toolUses.length, errors: p.toolUses.filter((t) => t.isError).length,
    invalid_args: p.toolUses.filter((t) => t.invalidArgs).length,
    num_turns: p.result?.num_turns ?? null, subtype: p.result?.subtype ?? null, usage: p.result?.usage ?? null,
    total_cost_usd: cost, seconds: Math.round((Date.now() - t0) / 1000), exit_code: code,
    mcp_errors: p.init?.mcp_servers?.filter((s) => s.status !== "connected") ?? [], stderr: err.slice(0, 300),
  };
  appendFileSync(join(outDir, `${task.id}.jsonl`), out.trimEnd() + "\n" + JSON.stringify(summary) + "\n");
  rmSync(base, { recursive: true, force: true });
  return summary;
}

/** Cuánto cuesta conectar el servidor: la primera respuesta de una tarea trivial con y sin él. */
async function measureContext(o) {
  const base = mkdtempSync(join(tmpdir(), "tlaku-ctx-"));
  const cwd = join(base, "cwd");
  mkdirSync(cwd);
  const withFile = join(base, "with.json");
  const withoutFile = join(base, "without.json");
  writeFileSync(withFile, JSON.stringify({ mcpServers: { tlaku: { type: "stdio", command: BIN, args: ["mcp", "--allow-dir", base] } } }));
  writeFileSync(withoutFile, JSON.stringify({ mcpServers: {} }));
  const first = async (file) => {
    const { out } = await runClaude(claudeArgs(o, "Reply with the single word OK.", 2, file, 0.2), cwd);
    const p = parseStream(out);
    const a = p.events.find((e) => e.type === "assistant");
    const u = a?.message?.usage ?? {};
    return { total: (u.input_tokens ?? 0) + (u.cache_creation_input_tokens ?? 0) + (u.cache_read_input_tokens ?? 0), cost: p.result?.total_cost_usd ?? 0, tools: p.init?.tools?.length ?? 0 };
  };
  const a = await first(withFile);
  const b = await first(withoutFile);
  const c = new McpClient(BIN, base);
  await c.init();
  const bytes = JSON.stringify(await c.listTools()).length;
  c.close();
  rmSync(base, { recursive: true, force: true });
  console.log(`tools/list: ${bytes} bytes (${a.tools} herramientas en la sesión)`);
  console.log(`primera respuesta con el servidor: ${a.total} tokens de entrada; sin él: ${b.total}; costo de conectarse: ${a.total - b.total} tokens`);
  console.log(`costo de la tarea trivial: con ${a.cost.toFixed(4)} USD, sin ${b.cost.toFixed(4)} USD`);
}

async function main() {
  const o = parseArgs(process.argv.slice(2));
  if (!o.skipBuild) {
    const r = spawnSync("cargo", ["build", "--release", "-p", "tlaku-cli"], { cwd: ROOT, stdio: "inherit" });
    if (r.status !== 0) process.exit(1);
  }
  if (!existsSync(BIN)) {
    console.error(`falta ${BIN}; compila con: cargo build --release -p tlaku-cli`);
    process.exit(1);
  }
  if (o.context) return measureContext(o);
  const tasks = loadTasks(o);
  if (tasks.length === 0) {
    console.error("ninguna tarea coincide");
    process.exit(2);
  }
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const outDir = o.out ?? join(HERE, "results", stamp);
  mkdirSync(outDir, { recursive: true });
  const queue = [];
  for (const t of tasks) for (let r = 1; r <= o.repeat; r++) queue.push([t, r]);
  const spent = { total: 0 };
  let stopped = false;
  let done = 0;
  console.log(`${queue.length} corridas (${tasks.length} tareas x ${o.repeat}), modelo ${o.model}, tope ${o.maxUsd} USD, resultados en ${outDir}`);
  const worker = async () => {
    while (queue.length) {
      if (spent.total >= o.maxUsd) {
        if (!stopped) console.log(`\nTOPE DE GASTO alcanzado (${spent.total.toFixed(3)} >= ${o.maxUsd} USD): se detiene; quedan ${queue.length} corridas sin hacer.`);
        stopped = true;
        return;
      }
      const [t, r] = queue.shift();
      const s = await runOne(o, t, r, outDir, spent);
      done++;
      console.log(`[${done}] ${s.pass ? "ok  " : "FALLA"} ${t.id}#${r} (${t.split}) llamadas=${s.calls} errores=${s.errors} turnos=${s.num_turns} ${s.total_cost_usd.toFixed(3)} USD, acumulado ${spent.total.toFixed(3)}`);
      if (!s.pass) for (const c of s.checks.filter((c) => !c.ok)) console.log(`        - ${c.msg}`);
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, o.jobs) }, worker));
  console.log(`\ngasto total: ${spent.total.toFixed(3)} USD. Resumen: node tests/evals/mcp/report.mjs ${outDir}`);
  if (stopped) process.exitCode = 3;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main();
