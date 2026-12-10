// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi, type MockApi } from '@/api/mock';
import { useHelpUi } from '@/features/help/helpStore';
import { setLanguage } from '@/i18n';
import { audit, cleanup, click, describeViolations, mount } from '@/test/dom';
import { clock, fingerprintRows, TabletDialog } from './TabletDialog';
import { rootFileName } from './rootFile';

const saveDialog = vi.hoisted(() => ({ save: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => saveDialog);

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
    expect(text()).toContain('Usar HTTPS (recomendado)');
    expect(text()).not.toContain('Sin cifrar');
    expect(document.querySelector('img')).toBeNull();
    expect(button('Activar')).toBeTruthy();
  });

  it('al activar muestra el QR, la dirección y cuánto dura el código', async () => {
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Activar')).toBeTruthy());
    await click(button('Activar'));
    await vi.waitFor(() => expect(document.querySelector('img')).not.toBeNull());
    expect(api.designRemote.config).toEqual({ enabled: true, ip: null, tls: true });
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
      expect(api.designRemote.config).toEqual({ enabled: true, ip: '10.0.0.7', tls: true });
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

describe('HTTPS en el diálogo (T3-4)', () => {
  const checkbox = () => document.querySelector<HTMLInputElement>('.set-check input[type="checkbox"]')!;
  const on = async () => {
    await api.designRemoteConfigure({ config: { enabled: true, ip: null, tls: true } });
  };
  const closeButton = () => document.querySelector<HTMLButtonElement>('button[aria-label="Cerrar"]')!;
  const setupImg = () => document.querySelector('img[alt^="Código QR para descargar"]');

  it('el interruptor manda `tls` y en HTTP avisa que no hay cifrado', async () => {
    await on();
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Paso 1'));
    expect(checkbox().checked).toBe(true);
    expect(text()).not.toContain('Sin cifrar');
    await click(checkbox());
    await vi.waitFor(() => expect(api.designRemote.config).toEqual({ enabled: true, ip: null, tls: false }));
    await vi.waitFor(() => expect(text()).toContain('Sin cifrar: el código y el diseño viajan en claro'));
    expect(checkbox().checked).toBe(false);
    // Sin cifrar no hay certificado que instalar: solo el QR de siempre, con http.
    expect(text()).not.toContain('Paso 1');
    expect(text()).not.toContain('Regenerar certificado');
    expect(text()).toContain('http://192.168.1.20:47803/');
    await click(checkbox());
    await vi.waitFor(() => expect(api.designRemote.config?.tls).toBe(true));
    await vi.waitFor(() => expect(text()).toContain('Paso 1'));
  });

  it('con el servidor apagado, el modo elegido se manda al activar', async () => {
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(checkbox()).toBeTruthy());
    await click(checkbox());
    expect(text()).toContain('Sin cifrar');
    expect(api.designRemote.config).toBeNull();
    await click(button('Activar'));
    await vi.waitFor(() => expect(api.designRemote.config).toEqual({ enabled: true, ip: null, tls: false }));
  });

  it('en HTTPS hay dos pasos: instalar el certificado con su huella y emparejar con el QR', async () => {
    await on();
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Paso 1: instalar el certificado (una vez por tablet)'));
    expect(text()).toContain('Paso 2: emparejar la tablet');
    expect(text()).toContain('Huella SHA-256: compárala con la de la tablet');
    const rows = fingerprintRows(api.designRemote.rootFingerprint);
    expect(rows).toHaveLength(4);
    for (const row of rows) expect(text()).toContain(row);
    expect(text()).toContain('envíalo por AirDrop, cable o nube');
    expect(button('Guardar certificado…')).toBeTruthy();
    // Solo el QR de emparejamiento: el de instalación espera a que se abra.
    expect(document.querySelectorAll('img')).toHaveLength(1);
    expect(document.querySelector('img')!.getAttribute('alt')).toBe('Código QR para emparejar la tablet');
  });

  it('abrir la instalación muestra su QR, su dirección y su cuenta atrás; cerrar el diálogo la cierra', async () => {
    await on();
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Abrir la instalación')).toBeTruthy());
    await click(button('Abrir la instalación'));
    await vi.waitFor(() => expect(setupImg()).not.toBeNull());
    expect(api.designRemote.setupSeconds).toBe(600);
    expect(text()).toContain('http://192.168.1.20:47804/setup');
    expect(text()).toContain('La descarga se cierra en 10:00.');
    expect(button('Abrir la instalación')).toBeUndefined();
    await click(closeButton());
    await vi.waitFor(() => expect(api.designRemote.setupSeconds).toBeNull());
  });

  it('desmontar el diálogo (Esc, fondo) también cierra la instalación', async () => {
    await on();
    api.designRemote.setupSeconds = 600;
    const m = await mount(<TabletDialog />);
    await vi.waitFor(() => expect(setupImg()).not.toBeNull());
    await m.unmount();
    await vi.waitFor(() => expect(api.designRemote.setupSeconds).toBeNull());
  });

  it('si la instalación se cerró sola, avisa y deja abrirla otra vez', async () => {
    await on();
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Abrir la instalación')).toBeTruthy());
    await click(button('Abrir la instalación'));
    await vi.waitFor(() => expect(text()).toContain('La descarga se cierra en'));
    api.designRemote.setupSeconds = null;
    await vi.waitFor(() => expect(text()).toContain('La descarga se cerró.'), { timeout: 5000 });
    expect(button('Abrir la instalación')).toBeTruthy();
  });

  it('guardar el certificado pide dónde, con el nombre sugerido, y lo manda a escribir', async () => {
    await on();
    api.designRemote.rootFingerprint = 'AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89';
    setApi(api, 'tauri');
    saveDialog.save.mockResolvedValueOnce('/Users/yo/Descargas/tlaku-root-abcdef01.cer');
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Guardar certificado…')).toBeTruthy());
    await click(button('Guardar certificado…'));
    await vi.waitFor(() => expect(api.designRemote.savedRoots).toEqual(['/Users/yo/Descargas/tlaku-root-abcdef01.cer']));
    expect(saveDialog.save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: 'tlaku-root-abcdef01.cer' }));
    await vi.waitFor(() => expect(text()).toContain('Certificado guardado en /Users/yo/Descargas/tlaku-root-abcdef01.cer.'));
  });

  it('si se cancela el diálogo de guardar no se escribe nada', async () => {
    await on();
    setApi(api, 'tauri');
    saveDialog.save.mockResolvedValueOnce(null);
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Guardar certificado…')).toBeTruthy());
    await click(button('Guardar certificado…'));
    await vi.waitFor(() => expect(saveDialog.save).toHaveBeenCalled());
    expect(api.designRemote.savedRoots).toEqual([]);
    expect(text()).not.toContain('Certificado guardado');
  });

  it('el nombre sugerido lleva los primeros 8 hex de la huella en minúsculas', () => {
    expect(rootFileName('AB:CD:EF:01:23:45')).toBe('tlaku-root-abcdef01.cer');
  });

  it('el paso 1 se pliega cuando una tablet ya confía, y se puede volver a abrir', async () => {
    await on();
    api.designRemote.trustedOnce = true;
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Una tablet ya confía en este certificado'));
    expect(button('Guardar certificado…')).toBeUndefined();
    expect(text()).toContain('Paso 2: emparejar la tablet');
    await click(button('Instalar en otra tablet'));
    expect(button('Guardar certificado…')).toBeTruthy();
    expect(button('Plegar el paso 1')).toBeTruthy();
    await click(button('Abrir la instalación'));
    await vi.waitFor(() => expect(api.designRemote.setupSeconds).toBe(600));
    // Plegarlo cierra la instalación.
    await click(button('Plegar el paso 1'));
    await vi.waitFor(() => expect(api.designRemote.setupSeconds).toBeNull());
    expect(button('Guardar certificado…')).toBeUndefined();
  });

  it('avisa si el certificado cambió y si una tablet no confía (con su IP)', async () => {
    await on();
    api.designRemote.rootRegenerated = true;
    api.designRemote.tlsRejects = 2;
    api.designRemote.tlsLastRejectIp = '192.168.1.44';
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('El certificado cambió: instala el nuevo en cada tablet.'));
    expect(text()).toContain('Una tablet (192.168.1.44) intentó abrir y aún no confía en el certificado.');
  });

  it('un rechazo sin IP usa el aviso corto', async () => {
    await on();
    api.designRemote.tlsRejects = 1;
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Una tablet intentó abrir y aún no confía en el certificado.'));
  });

  it('avisa del vencimiento solo cuando faltan 30 días o menos', async () => {
    await on();
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Paso 1'));
    expect(text()).not.toContain('El certificado vence');
    api.designRemote.rootNotAfter = Date.now() + 10 * 86_400_000;
    await vi.waitFor(() => expect(text()).toContain('El certificado vence el'), { timeout: 5000 });
    api.designRemote.rootNotAfter = Date.now() - 1000;
    await vi.waitFor(() => expect(text()).toContain('El certificado ya venció'), { timeout: 5000 });
  });

  it('sin avisos cuando todo está en orden', async () => {
    await on();
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Paso 1'));
    expect(text()).not.toContain('El certificado cambió');
    expect(text()).not.toContain('aún no confía');
  });

  it('regenerar pide confirmación; al confirmar cambia la huella y avisa', async () => {
    await on();
    const before = api.designRemote.rootFingerprint;
    api.designRemote.trustedOnce = true;
    api.designRemote.sessions = [SESSION];
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(button('Regenerar certificado de confianza')).toBeTruthy());
    await click(button('Regenerar certificado de confianza'));
    expect(text()).toContain('Se borrarán el certificado y su clave y se cerrarán todas las sesiones');
    // Cancelar no toca nada.
    await click(button('Cancelar'));
    expect(text()).not.toContain('Se borrarán el certificado');
    expect(api.designRemote.rootFingerprint).toBe(before);
    expect(api.designRemote.rootRegenerated).toBe(false);

    await click(button('Regenerar certificado de confianza'));
    await click(button('Sí, regenerar'));
    await vi.waitFor(() => expect(api.designRemote.rootFingerprint).not.toBe(before));
    await vi.waitFor(() => expect(text()).toContain('El certificado cambió: instala el nuevo en cada tablet.'));
    expect(api.designRemote.sessions).toEqual([]);
    // La raíz es otra: el paso 1 vuelve a estar a la vista.
    await vi.waitFor(() => expect(button('Guardar certificado…')).toBeTruthy());
  });

  it('los textos de HTTPS cambian con el idioma', async () => {
    await on();
    setLanguage('en');
    await mount(<TabletDialog />);
    await vi.waitFor(() => expect(text()).toContain('Step 1: install the certificate (once per tablet)'));
    expect(text()).toContain('Use HTTPS (recommended)');
    expect(text()).toContain('Regenerate trust certificate');
    expect(text()).not.toContain('Paso 1');
  });

  it('pasa la auditoría de accesibilidad con la instalación abierta, los avisos y la confirmación', async () => {
    await on();
    api.designRemote.setupSeconds = 600;
    api.designRemote.rootRegenerated = true;
    api.designRemote.tlsRejects = 1;
    const m = await mount(<TabletDialog />);
    await vi.waitFor(() => expect(setupImg()).not.toBeNull());
    await click(button('Regenerar certificado de confianza'));
    const results = await audit(m.host);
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
