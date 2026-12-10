// @vitest-environment jsdom
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApi } from '@/api';
import { createMockApi } from '@/api/mock';
import { setLanguage } from '@/i18n';
import { cleanup, click, mount } from '@/test/dom';
import { cameraFailure, CameraError, liveCameraSupported, startCamera, stopStream, type CameraEnv } from './camera';
import { LiveCamera } from './LiveCamera';
import { TraceSheet } from './TraceSheet';

beforeEach(() => {
  // jsdom no implementa `play()` y avisa por consola.
  HTMLMediaElement.prototype.play = vi.fn(async () => undefined);
  setApi(createMockApi({ latencyMs: 0 }), 'remote');
  setLanguage('es');
});
afterEach(cleanup);

/** Una cámara falsa: lleva la cuenta de las pistas apagadas. */
function fakeStream() {
  const track = { stop: vi.fn() };
  return { stream: { getTracks: () => [track] } as unknown as MediaStream, track };
}
const domError = (name: string) => Object.assign(new Error(name), { name });
const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

describe('cámara: soporte y apertura', () => {
  it('solo con contexto seguro y getUserMedia', () => {
    const gum = vi.fn();
    expect(liveCameraSupported({ isSecureContext: true, mediaDevices: { getUserMedia: gum } })).toBe(true);
    expect(liveCameraSupported({ isSecureContext: false, mediaDevices: { getUserMedia: gum } })).toBe(false);
    expect(liveCameraSupported({ isSecureContext: true, mediaDevices: undefined })).toBe(false);
    expect(liveCameraSupported({ isSecureContext: true, mediaDevices: {} })).toBe(false);
  });

  it('pide la cámara trasera sin audio', async () => {
    const { stream } = fakeStream();
    const gum = vi.fn().mockResolvedValue(stream);
    await expect(startCamera({ isSecureContext: true, mediaDevices: { getUserMedia: gum } })).resolves.toBe(stream);
    const c = gum.mock.calls[0]![0] as MediaStreamConstraints;
    expect(c.audio).toBe(false);
    expect(c.video).toMatchObject({ facingMode: { ideal: 'environment' } });
  });

  it('clasifica los fallos y nunca llama a getUserMedia en HTTP', async () => {
    expect(cameraFailure(domError('NotAllowedError'))).toBe('denied');
    expect(cameraFailure(domError('NotFoundError'))).toBe('none');
    expect(cameraFailure(domError('AbortError'))).toBe('other');
    expect(cameraFailure('algo')).toBe('other');
    const gum = vi.fn();
    await expect(startCamera({ isSecureContext: false, mediaDevices: { getUserMedia: gum } })).rejects.toMatchObject({ failure: 'unsupported' });
    expect(gum).not.toHaveBeenCalled();
    await expect(startCamera({ isSecureContext: true, mediaDevices: { getUserMedia: vi.fn().mockRejectedValue(domError('NotAllowedError')) } })).rejects.toBeInstanceOf(CameraError);
  });

  it('stopStream apaga todas las pistas', () => {
    const { stream, track } = fakeStream();
    stopStream(stream);
    expect(track.stop).toHaveBeenCalledOnce();
    expect(() => stopStream(null)).not.toThrow();
  });
});

describe('vista de la cámara', () => {
  it('éxito: muestra el video, «Tomar foto» entrega la foto y al cerrar se apaga la cámara', async () => {
    const { stream, track } = fakeStream();
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: vi.fn().mockResolvedValue(stream) } };
    const photo = new Blob([new Uint8Array(4)], { type: 'image/jpeg' });
    const onShot = vi.fn();
    const m = await mount(<LiveCamera env={env} onShot={onShot} onFail={vi.fn()} grab={async () => photo} />);
    await flush();
    const video = m.host.querySelector('video')!;
    expect(video.srcObject).toBe(stream);
    const btn = [...m.host.querySelectorAll('button')].find((b) => b.textContent === 'Tomar foto')!;
    expect(btn.disabled).toBe(false);
    await click(btn);
    await flush();
    expect(onShot).toHaveBeenCalledWith(photo);
    expect(track.stop).not.toHaveBeenCalled();
    await m.unmount();
    expect(track.stop).toHaveBeenCalledOnce();
  });

  it('permiso denegado: avisa con el motivo y no deja botón activo', async () => {
    const onFail = vi.fn();
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: vi.fn().mockRejectedValue(domError('NotAllowedError')) } };
    const m = await mount(<LiveCamera env={env} onShot={vi.fn()} onFail={onFail} />);
    await flush();
    expect(onFail).toHaveBeenCalledWith('denied');
    expect(m.host.querySelector('button')!.disabled).toBe(true);
  });

  it('si la hoja se cierra mientras el navegador pide el permiso, la cámara se apaga al llegar', async () => {
    const { stream, track } = fakeStream();
    let grant!: (s: MediaStream) => void;
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: () => new Promise<MediaStream>((r) => (grant = r)) } };
    const m = await mount(<LiveCamera env={env} onShot={vi.fn()} onFail={vi.fn()} />);
    await m.unmount();
    grant(stream);
    await flush();
    expect(track.stop).toHaveBeenCalledOnce();
  });

  it('un cuadro que no sale avisa y no entrega nada', async () => {
    const { stream } = fakeStream();
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: vi.fn().mockResolvedValue(stream) } };
    const onShot = vi.fn();
    const m = await mount(<LiveCamera env={env} onShot={onShot} onFail={vi.fn()} grab={async () => null} />);
    await flush();
    await click(m.host.querySelector('button')!);
    await flush();
    expect(onShot).not.toHaveBeenCalled();
    expect(m.host.querySelector('[role="alert"]')?.textContent).toContain('No se pudo tomar la foto');
  });
});

describe('hoja del calco con cámara en vivo', () => {
  const photo = new File([new Uint8Array(20)], 'foto.jpg', { type: 'image/jpeg' });

  it('con HTTPS y cámara: abre la vista en vivo, no el selector; cerrar la hoja apaga la cámara', async () => {
    const { stream, track } = fakeStream();
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: vi.fn().mockResolvedValue(stream) } };
    const onPick = vi.fn();
    const m = await mount(<TraceSheet file={null} onPick={onPick} onClose={() => undefined} onPhoto={vi.fn()} camera={env} />);
    await flush();
    expect(m.host.querySelector('video')).not.toBeNull();
    expect(onPick).not.toHaveBeenCalled();
    await m.unmount();
    expect(track.stop).toHaveBeenCalledOnce();
  });

  it('si la cámara falla queda el respaldo del selector de archivos y un aviso', async () => {
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: vi.fn().mockRejectedValue(domError('NotFoundError')) } };
    const onPick = vi.fn();
    const m = await mount(<TraceSheet file={null} onPick={onPick} onClose={() => undefined} onPhoto={vi.fn()} camera={env} />);
    await flush();
    expect(m.host.querySelector('video')).toBeNull();
    expect(m.host.querySelector('[data-testid="camera-notice"]')?.textContent).toContain('No se encontró ninguna cámara');
    await click([...m.host.querySelectorAll('button')].find((b) => b.textContent?.includes('Tomar o elegir foto'))!);
    expect(onPick).toHaveBeenCalledOnce();
  });

  it('en HTTP (sin contexto seguro) todo sigue como antes: selector y nada de cámara', async () => {
    const gum = vi.fn();
    const env: CameraEnv = { isSecureContext: false, mediaDevices: { getUserMedia: gum } };
    const m = await mount(<TraceSheet file={null} onPick={vi.fn()} onClose={() => undefined} onPhoto={vi.fn()} camera={env} />);
    await flush();
    expect(gum).not.toHaveBeenCalled();
    expect(m.host.querySelector('video')).toBeNull();
    expect(m.host.textContent).toContain('Tomar o elegir foto');
    expect(m.host.querySelector('[data-testid="camera-notice"]')).toBeNull();
  });

  it('«Otra foto» vuelve a la cámara en vivo y apaga la anterior', async () => {
    const first = fakeStream();
    const second = fakeStream();
    const gum = vi.fn().mockResolvedValueOnce(first.stream).mockResolvedValueOnce(second.stream);
    const env: CameraEnv = { isSecureContext: true, mediaDevices: { getUserMedia: gum } };
    const m = await mount(<TraceSheet file={photo} onPick={vi.fn()} onClose={() => undefined} onPhoto={vi.fn()} camera={env} />);
    await flush();
    expect(gum).not.toHaveBeenCalled(); // con foto en pantalla no se enciende la cámara
    await click([...m.host.querySelectorAll('button')].find((b) => b.textContent?.includes('Otra foto'))!);
    await flush();
    expect(gum).toHaveBeenCalledOnce();
    expect(m.host.querySelector('video')).not.toBeNull();
    await m.unmount();
    expect(first.track.stop).toHaveBeenCalledOnce();
  });
});
