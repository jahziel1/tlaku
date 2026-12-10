import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { runInNewContext } from 'node:vm';
import { afterEach, describe, expect, it } from 'vitest';
import { buildId, collectPrecache, generateSw, renderSw, swScript } from '../../../scripts/gen-sw.mjs';

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

/** Una carpeta `dist` falsa con lo que deja Vite. */
function fakeDist(): string {
  const dist = mkdtempSync(join(tmpdir(), 'tlaku-dist-'));
  dirs.push(dist);
  mkdirSync(join(dist, 'assets'));
  mkdirSync(join(dist, 'icons'));
  const files = [
    'index.html',
    'manifest.webmanifest',
    'favicon.svg',
    'theme-init.js',
    'sw.js', // de una compilación anterior: no debe listarse a sí mismo
    'LEEME.txt', // no es de la app
    'icons/icon-192.png',
    'icons/icon-512.png',
    'assets/index-ab12cd.js',
    'assets/index-ef34.css',
    'assets/index-ab12cd.js.map',
    'assets/68-vista-previa-BbeAoVLZ.png', // captura del manual: pesa y no es código
    'assets/archivo-latin-DY7.woff2',
  ];
  for (const f of files) writeFileSync(join(dist, f), 'x');
  return dist;
}

describe('lista de precarga', () => {
  it('lista solo archivos que existen en dist, sin mapas ni imágenes, sin sw.js y sin lo ajeno', () => {
    expect(collectPrecache(fakeDist())).toEqual([
      '/assets/archivo-latin-DY7.woff2',
      '/assets/index-ab12cd.js',
      '/assets/index-ef34.css',
      '/favicon.svg',
      '/icons/icon-192.png',
      '/icons/icon-512.png',
      '/index.html',
      '/manifest.webmanifest',
      '/theme-init.js',
    ]);
  });

  it('no inventa archivos que faltan (sin icons ni assets)', () => {
    const dist = mkdtempSync(join(tmpdir(), 'tlaku-dist-'));
    dirs.push(dist);
    writeFileSync(join(dist, 'index.html'), 'x');
    expect(collectPrecache(dist)).toEqual(['/index.html']);
  });

  it('cada ruta del sw.js generado corresponde a un archivo de dist', () => {
    const dist = fakeDist();
    const { precache } = generateSw({ distDir: dist, version: '0.1.4', commit: 'ab12cd3' });
    for (const url of precache) expect(() => readFileSync(join(dist, url)), url).not.toThrow();
  });
});

describe('sw.js generado', () => {
  it('lleva la compilación (versión + commit) y es JavaScript válido de script clásico', () => {
    const dist = fakeDist();
    const { build } = generateSw({ distDir: dist, version: '0.1.4', commit: 'ab12cd3' });
    expect(build).toBe('0.1.4-ab12cd3');
    expect(buildId('0.1.4', null)).toBe('0.1.4-nogit');
    const text = readFileSync(join(dist, 'sw.js'), 'utf8');
    expect(text).toContain('"0.1.4-ab12cd3"');
    expect(text).not.toMatch(/^export /m);
    expect(text).not.toMatch(/^import /m);
    expect(swScript()).toContain('function decide');
  });

  it('al ejecutarlo engancha install, activate y fetch con la lista de precarga', () => {
    const precache = ['/index.html', '/assets/a-1.js'];
    const listeners: string[] = [];
    const scope = {
      addEventListener: (t: string) => listeners.push(t),
      location: { origin: 'https://192.168.1.20:47803' },
    };
    // `new Function` con `self` como único dato: lo mismo que ve un service worker.
    runInNewContext(renderSw({ build: 'b1', precache }), { self: scope, Request, Response, URL, fetch });
    expect(listeners.sort()).toEqual(['activate', 'fetch', 'install']);
  });
});
