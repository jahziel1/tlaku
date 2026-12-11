// Cliente MCP mínimo por stdio (JSON por líneas), sin dependencias. Lo usa el verificador
// para leer el resultado que dejó el agente con el propio servidor `tlaku mcp`.
import { spawn } from "node:child_process";

export class McpClient {
  constructor(bin, allowDir) {
    this.proc = spawn(bin, ["mcp", "--allow-dir", allowDir], { stdio: ["pipe", "pipe", "pipe"] });
    this.nextId = 1;
    this.pending = new Map();
    this.buf = "";
    this.proc.stdout.on("data", (d) => {
      this.buf += d.toString();
      let i;
      while ((i = this.buf.indexOf("\n")) >= 0) {
        const line = this.buf.slice(0, i).trim();
        this.buf = this.buf.slice(i + 1);
        if (!line) continue;
        try {
          const m = JSON.parse(line);
          if (m.id !== undefined && this.pending.has(m.id)) {
            this.pending.get(m.id)(m);
            this.pending.delete(m.id);
          }
        } catch {
          // línea que no es JSON: se ignora
        }
      }
    });
    this.proc.stderr.on("data", () => {});
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const t = setTimeout(() => reject(new Error(`timeout ${method}`)), 60000);
      this.pending.set(id, (m) => {
        clearTimeout(t);
        if (m.error) reject(new Error(JSON.stringify(m.error)));
        else resolve(m.result);
      });
      this.proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  }

  async init() {
    await this.request("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "tlaku-evals", version: "0" },
    });
    this.proc.stdin.write(
      JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n",
    );
  }

  /** Llama una herramienta y devuelve el contenido estructurado (o el texto) y si fue error. */
  async call(name, args) {
    const r = await this.request("tools/call", { name, arguments: args });
    let data = r.structuredContent;
    if (data === undefined) {
      const t = (r.content || []).find((c) => c.type === "text");
      try {
        data = t ? JSON.parse(t.text) : null;
      } catch {
        data = t ? t.text : null;
      }
    }
    return { isError: !!r.isError, data };
  }

  /** Lista las herramientas (para medir el costo de contexto). */
  async listTools() {
    return (await this.request("tools/list", {})).tools;
  }

  close() {
    try {
      this.proc.stdin.end();
      this.proc.kill();
    } catch {
      // ya cerrado
    }
  }
}
