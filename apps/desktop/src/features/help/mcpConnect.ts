import type { McpLaunchInfo } from '@/api/types';

/** Clientes de IA para los que se genera un bloque listo para copiar. */
export const MCP_CLIENTS = ['claudeDesktop', 'claudeCode', 'cursor', 'vscode'] as const;
export type McpClient = (typeof MCP_CLIENTS)[number];

export interface McpSnippet {
  client: McpClient;
  /** Texto a copiar tal cual. */
  text: string;
  /** `json` para los archivos de configuración; `shell` para la línea de comandos. */
  format: 'json' | 'shell';
}

/** Argumentos completos con los que el cliente lanza el servidor (después del comando). */
export function mcpArgs(launch: Pick<McpLaunchInfo, 'args_prefix'>, folder: string): string[] {
  return [...launch.args_prefix, 'mcp', '--allow-dir', folder];
}

const WINDOWS_PATH = /^(?:[A-Za-z]:[\\/]|\\\\)/;

/** Una ruta de Windows (con letra de unidad o de red): cambia cómo se cita en la línea de comandos. */
export function isWindowsPath(path: string): boolean {
  return WINDOWS_PATH.test(path);
}

/**
 * Cita un argumento para pegarlo en una terminal: comillas simples en macOS y Linux, dobles en
 * Windows (PowerShell y cmd las entienden). Sin comillas si no hace falta.
 */
export function quoteArg(arg: string, windows: boolean): string {
  if (arg !== '' && /^[A-Za-z0-9_@%+=:,./-]+$/.test(arg)) return arg;
  if (windows) return `"${arg.replace(/"/g, '\\"')}"`;
  return `'${arg.replace(/'/g, `'\\''`)}'`;
}

/** Línea de `claude mcp add` para Claude Code. */
export function claudeCodeCommand(launch: McpLaunchInfo, folder: string): string {
  const windows = isWindowsPath(launch.command) || isWindowsPath(folder);
  const parts = [launch.command, ...mcpArgs(launch, folder)].map((a) => quoteArg(a, windows));
  return `claude mcp add tlaku -- ${parts.join(' ')}`;
}

/** JSON de configuración; `JSON.stringify` ya escapa las barras invertidas de las rutas de Windows. */
function configJson(root: 'mcpServers' | 'servers', launch: McpLaunchInfo, folder: string, withType: boolean): string {
  const server = {
    ...(withType ? { type: 'stdio' } : {}),
    command: launch.command,
    args: mcpArgs(launch, folder),
  };
  return JSON.stringify({ [root]: { tlaku: server } }, null, 2);
}

/** Los cuatro bloques para copiar, en el orden de `MCP_CLIENTS`. */
export function buildSnippets(launch: McpLaunchInfo, folder: string): McpSnippet[] {
  return [
    { client: 'claudeDesktop', format: 'json', text: configJson('mcpServers', launch, folder, false) },
    { client: 'claudeCode', format: 'shell', text: claudeCodeCommand(launch, folder) },
    { client: 'cursor', format: 'json', text: configJson('mcpServers', launch, folder, false) },
    { client: 'vscode', format: 'json', text: configJson('servers', launch, folder, true) },
  ];
}
