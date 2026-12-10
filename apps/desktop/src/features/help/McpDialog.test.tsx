// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { getLanguage, setLanguage } from '@/i18n';
import { startMcpLive } from '@/features/mcpLive/mcpLive';
import { useStore } from '@/store';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { useHelpUi } from './helpStore';
import { McpDialog, MOCK_MCP_FOLDER } from './McpDialog';

let api: ReturnType<typeof createMockApi>;
beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  useStore.getState().setPref('mcpLive', false);
  setLanguage('es');
  useHelpUi.setState({ dialog: 'mcp' });
});
afterEach(cleanup);

const text = () => document.body.textContent ?? '';
const button = (label: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(label))!;

describe('Conectar un agente de IA (MCP)', () => {
  it('explica qué es, dice que el agente nunca controla la máquina y muestra los cuatro bloques', async () => {
    await mount(<McpDialog />);
    await vi.waitFor(() => expect(document.querySelectorAll('pre').length).toBe(4));
    expect(text()).toContain('El agente nunca controla la máquina');
    for (const name of ['Claude Desktop', 'Claude Code', 'Cursor', 'VS Code']) expect(text()).toContain(name);
    // Sin carpeta elegida los bloques llevan el marcador, no una ruta inventada.
    expect(text()).toContain('RUTA_DE_TU_CARPETA');
  });

  it('al elegir la carpeta, los bloques la llevan junto con el comando de esta instalación', async () => {
    await mount(<McpDialog />);
    await vi.waitFor(() => expect(document.querySelectorAll('pre').length).toBe(4));
    await click(button('Elegir carpeta'));
    await vi.waitFor(() => expect(text()).not.toContain('RUTA_DE_TU_CARPETA'));
    const blocks = [...document.querySelectorAll('pre code')].map((c) => c.textContent ?? '');
    expect(blocks[0]).toContain('"mcpServers"');
    expect(blocks[0]).toContain(MOCK_MCP_FOLDER);
    expect(blocks[0]).toContain('"--allow-dir"');
    expect(blocks[1]).toMatch(/^claude mcp add tlaku -- .*mcp --allow-dir \/mock\/Tlaku$/);
    expect(blocks[3]).toContain('"servers"');
    expect(blocks[3]).toContain('"type": "stdio"');
  });

  it('el botón Copiar de cada bloque copia ese bloque', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await mount(<McpDialog />);
    await vi.waitFor(() => expect(document.querySelectorAll('pre').length).toBe(4));
    const copy = document.querySelector<HTMLButtonElement>('button[aria-label="Copiar la configuración para Claude Code"]')!;
    await click(copy);
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledOnce());
    expect(String(writeText.mock.calls[0]![0])).toMatch(/^claude mcp add tlaku -- /);
  });

  it('abre el manual en el capítulo del servidor MCP', async () => {
    await mount(<McpDialog />);
    await click(button('Abrir el manual'));
    expect(useHelpUi.getState().dialog).toBe('manual');
    expect(useHelpUi.getState().page).toBe('06b-servidor-mcp.md');
  });

  it('el texto cambia con el idioma', async () => {
    setLanguage('en');
    await mount(<McpDialog />);
    expect(getLanguage()).toBe('en');
    expect(text()).toContain('The agent never controls the machine');
    expect(text()).not.toContain('El agente nunca');
  });

  it('pasa la auditoría de accesibilidad', async () => {
    const m = await mount(<McpDialog />);
    await vi.waitFor(() => expect(document.querySelectorAll('pre').length).toBe(4));
    const results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });

  it('trae el interruptor «Conexión en vivo», apagado, que explica el deshacer y que nunca toca la máquina', async () => {
    await mount(<McpDialog />);
    const box = document.querySelector<HTMLInputElement>('.mcp__live input[type="checkbox"]')!;
    expect(box.checked).toBe(false);
    expect(text()).toContain('Conexión en vivo');
    expect(text()).toContain('un Deshacer los quita todos');
    expect(text()).toContain('Nunca toca la máquina');
    expect(text()).toContain('Apagada');
  });

  it('encender el interruptor guarda la preferencia y, con el anfitrión montado, abre el puente; apagarlo lo cierra', async () => {
    const stop = startMcpLive();
    await vi.waitFor(() => expect(api.mcpBridge.enabled).toBe(false));
    await mount(<McpDialog />);
    const box = () => document.querySelector<HTMLInputElement>('.mcp__live input[type="checkbox"]')!;
    await click(box());
    expect(useStore.getState().prefs.mcpLive).toBe(true);
    await vi.waitFor(() => expect(api.mcpBridge.enabled).toBe(true));
    await vi.waitFor(() => expect(text()).toContain('Activa'));
    await click(box());
    expect(useStore.getState().prefs.mcpLive).toBe(false);
    await vi.waitFor(() => expect(api.mcpBridge.enabled).toBe(false));
    stop();
  });

  it('si el puente no pudo arrancar, el diálogo dice por qué', async () => {
    api.mcpBridge.failWith = 'otra instancia ya lo tiene';
    const stop = startMcpLive();
    await mount(<McpDialog />);
    await click(document.querySelector<HTMLInputElement>('.mcp__live input[type="checkbox"]')!);
    await vi.waitFor(() => expect(document.querySelector('[role="alert"]')?.textContent).toContain('otra instancia ya lo tiene'));
    stop();
  });

  it('en inglés, el interruptor y su explicación también están traducidos', async () => {
    setLanguage('en');
    await mount(<McpDialog />);
    expect(text()).toContain('Live connection');
    expect(text()).toContain('one Undo removes the whole batch');
  });
});
