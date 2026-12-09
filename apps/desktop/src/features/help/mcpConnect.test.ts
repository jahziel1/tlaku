import { describe, expect, it } from 'vitest';
import type { McpLaunchInfo } from '@/api/types';
import { buildSnippets, claudeCodeCommand, isWindowsPath, mcpArgs, quoteArg } from './mcpConnect';

const mac: McpLaunchInfo = { command: '/Applications/Tlaku.app/Contents/MacOS/tlaku-desktop', args_prefix: [], kind: 'app', note: null };
const flatpak: McpLaunchInfo = { command: 'flatpak', args_prefix: ['run', 'io.github.jahziel1.tlaku'], kind: 'flatpak', note: 'flatpak_folders' };
const win: McpLaunchInfo = { command: 'C:\\Users\\Ana López\\AppData\\Local\\Tlaku\\tlaku-desktop.exe', args_prefix: [], kind: 'app', note: null };

const byClient = (launch: McpLaunchInfo, folder: string) => Object.fromEntries(buildSnippets(launch, folder).map((s) => [s.client, s.text]));

describe('bloques para conectar un agente de IA', () => {
  it('arma los argumentos con el prefijo, mcp y la carpeta', () => {
    expect(mcpArgs(mac, '/Users/ana/Tlaku')).toEqual(['mcp', '--allow-dir', '/Users/ana/Tlaku']);
    expect(mcpArgs(flatpak, '/home/ana/Documents/Tlaku')).toEqual(['run', 'io.github.jahziel1.tlaku', 'mcp', '--allow-dir', '/home/ana/Documents/Tlaku']);
  });

  it('Claude Desktop y Cursor: mcpServers; VS Code: servers con type stdio', () => {
    const s = byClient(mac, '/Users/ana/Tlaku');
    const desktop = JSON.parse(s.claudeDesktop!) as { mcpServers: { tlaku: { command: string; args: string[] } } };
    expect(desktop.mcpServers.tlaku).toEqual({ command: mac.command, args: ['mcp', '--allow-dir', '/Users/ana/Tlaku'] });
    expect(JSON.parse(s.cursor!)).toEqual(desktop);
    const code = JSON.parse(s.vscode!) as { servers: { tlaku: Record<string, unknown> } };
    expect(code.servers.tlaku).toEqual({ type: 'stdio', command: mac.command, args: ['mcp', '--allow-dir', '/Users/ana/Tlaku'] });
    expect(s.vscode).not.toContain('mcpServers');
  });

  it('las rutas de Windows quedan bien escapadas en el JSON y se recuperan idénticas', () => {
    const folder = 'C:\\Users\\Ana López\\Tlaku';
    const text = byClient(win, folder).claudeDesktop!;
    expect(text).toContain('C:\\\\Users\\\\Ana López\\\\AppData');
    const back = JSON.parse(text) as { mcpServers: { tlaku: { command: string; args: string[] } } };
    expect(back.mcpServers.tlaku.command).toBe(win.command);
    expect(back.mcpServers.tlaku.args[2]).toBe(folder);
  });

  it('Claude Code: comando con comillas según el sistema', () => {
    expect(claudeCodeCommand(mac, '/Users/ana/Tlaku')).toBe(
      'claude mcp add tlaku -- /Applications/Tlaku.app/Contents/MacOS/tlaku-desktop mcp --allow-dir /Users/ana/Tlaku',
    );
    expect(claudeCodeCommand(mac, "/Users/ana/Mis diseños/it's")).toBe(
      `claude mcp add tlaku -- /Applications/Tlaku.app/Contents/MacOS/tlaku-desktop mcp --allow-dir '/Users/ana/Mis diseños/it'\\''s'`,
    );
    expect(claudeCodeCommand(win, 'C:\\Users\\Ana López\\Tlaku')).toBe(
      'claude mcp add tlaku -- "C:\\Users\\Ana López\\AppData\\Local\\Tlaku\\tlaku-desktop.exe" mcp --allow-dir "C:\\Users\\Ana López\\Tlaku"',
    );
    expect(claudeCodeCommand(flatpak, '/home/ana/Documents/Tlaku')).toBe(
      'claude mcp add tlaku -- flatpak run io.github.jahziel1.tlaku mcp --allow-dir /home/ana/Documents/Tlaku',
    );
  });

  it('detecta rutas de Windows y cita lo vacío', () => {
    expect(isWindowsPath('C:\\x')).toBe(true);
    expect(isWindowsPath('D:/x')).toBe(true);
    expect(isWindowsPath('\\\\servidor\\x')).toBe(true);
    expect(isWindowsPath('/usr/bin/x')).toBe(false);
    expect(quoteArg('', false)).toBe("''");
    expect(quoteArg('a b', true)).toBe('"a b"');
  });
});
