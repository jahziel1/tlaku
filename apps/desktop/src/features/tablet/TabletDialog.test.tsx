// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { useHelpUi } from '@/features/help/helpStore';
import { setLanguage } from '@/i18n';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { clock, TabletDialog } from './TabletDialog';

let api: MockApi;

beforeEach(() => {
  api = createMockApi({ latencyMs: 0 });
  setApi(api);
  setLanguage('es');
  useHelpUi.setState({ dialog: 'tablet' });
});
afterEach(cleanup);

const text = () => document.body.textContent ?? '';
const button = (label: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(label))!;
const SESSION = { id: 'a1b2c3d4', label: 'iPad · Safari', ip: '192.168.1.40', since_ms: 1, editor: true, connected: true };

describe('Diseñar desde una tablet…', () => {
  it('apagado de fábrica: explica, avisa del HTTP y de que la máquina no se controla desde la tablet', async () => {
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Activar')).toBeTruthy());
    expect(text()).toContain('La tablet nunca controla la máquina');
    expect(text()).toContain('Todavía no hay HTTPS');
    expect(document.querySelector('img')).toBeNull();
    expect(button('Activar')).toBeTruthy();
  });

  it('al activar muestra el QR, la dirección y cuánto dura el código', async () => {
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Activar')).toBeTruthy());
    await click(button('Activar'));
    await vi.waitFor(() => expect(document.querySelector('img')).not.toBeNull());
    expect(api.designRemote.config).toEqual({ enabled: true, ip: null });
    expect(document.querySelector('img')!.getAttribute('src')).toContain('data:image/svg+xml;utf8,%3Csvg');
    expect(text()).toContain('https://192.168.1.20:47803/');
    expect(text()).toContain('El código caduca en 2:00.');
    expect(text()).toContain('Libre: ninguna tablet está editando.');
    // El código de un solo uso no se escribe en pantalla, solo va dentro del QR.
    expect(text()).not.toContain(api.designRemote.code);
    expect(button('Desactivar')).toBeTruthy();
  });

  it('muestra qué tablet edita y la desconecta desde la computadora', async () => {
    await api.designRemoteConfigure({ config: { enabled: true, ip: null } });
    api.designRemote.sessions = [SESSION, { ...SESSION, id: 'e5f6a7b8', label: 'Android · Chrome', editor: false, connected: false }];
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Conectada y editando: iPad · Safari'));
    expect(text()).toContain('Tablets emparejadas');
    expect(text()).toContain('Emparejada');
    await click(document.querySelector<HTMLButtonElement>('button[aria-label="Desconectar iPad · Safari · 192.168.1.40"]')!);
    await vi.waitFor(() => expect(text()).toContain('Libre: ninguna tablet está editando.'));
    expect(api.designRemote.sessions.map((s) => s.id)).toEqual(['e5f6a7b8']);
  });

  it('un código gastado o caducado ofrece pedir otro', async () => {
    await api.designRemoteConfigure({ config: { enabled: true, ip: null } });
    api.designRemote.codeSeconds = null;
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('El código ya se usó o caducó'));
    expect(document.querySelector('img')).toBeNull();
    await click(button('Código nuevo'));
    await vi.waitFor(() => expect(document.querySelector('img')).not.toBeNull());
  });

  it('con varias redes deja elegir la dirección y vuelve a configurar', async () => {
    await api.designRemoteConfigure({ config: { enabled: true, ip: null } });
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(document.querySelector('select')).not.toBeNull());
    const select = document.querySelector('select')!;
    await vi.waitFor(() => expect(select.options.length).toBe(3));
    await vi.waitFor(() => {
      select.value = '10.0.0.7';
      select.dispatchEvent(new Event('change', { bubbles: true }));
      expect(api.designRemote.config).toEqual({ enabled: true, ip: '10.0.0.7' });
    });
  });

  it('desactivar apaga el servidor y borra las tablets', async () => {
    await api.designRemoteConfigure({ config: { enabled: true, ip: null } });
    api.designRemote.sessions = [SESSION];
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Desactivar')).toBeTruthy());
    await click(button('Desactivar'));
    await vi.waitFor(() => expect(button('Activar')).toBeTruthy());
    expect(api.designRemote.sessions).toEqual([]);
  });

  it('un fallo de la app se avisa sin romper el diálogo', async () => {
    api.designRemoteConfigure = () => Promise.reject(new Error('sin permiso'));
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Activar')).toBeTruthy());
    await click(button('Activar'));
    await vi.waitFor(() => expect(document.querySelector('[role="alert"]')?.textContent).toContain('sin permiso'));
  });

  it('el texto cambia con el idioma', async () => {
    setLanguage('en');
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Turn on')).toBeTruthy());
    expect(text()).toContain('The tablet never controls the machine');
    expect(text()).not.toContain('La tablet nunca');
  });

  it('pasa la auditoría de accesibilidad: apagado, encendido y con tablets', async () => {
    const m = await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Activar')).toBeTruthy());
    let results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);

    await api.designRemoteConfigure({ config: { enabled: true, ip: null } });
    api.designRemote.sessions = [SESSION];
    await vi.waitFor(() => expect(document.querySelector('img')).not.toBeNull(), { timeout: 5000 });
    await vi.waitFor(() => expect(text()).toContain('Conectada y editando'), { timeout: 5000 });
    results = await audit(m.host);
    expect(results.violations, describeViolations(results).join('\n')).toEqual([]);
  });
});

describe('reloj del código', () => {
  it('da minutos y segundos', () => {
    expect(clock(120)).toBe('2:00');
    expect(clock(95)).toBe('1:35');
    expect(clock(9)).toBe('0:09');
    expect(clock(-3)).toBe('0:00');
  });
});
