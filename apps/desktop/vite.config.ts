import { resolve } from 'node:path';
import { fileURLToPath, URL } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vitest/config';
import pkg from './package.json' with { type: 'json' };
import { buildId, generateSw, gitCommit } from './scripts/gen-sw.mjs';

// Tauri espera un puerto fijo y que el servidor no limpie la consola.
const host = process.env.TAURI_DEV_HOST;

// Identificador de compilación (versión + commit): lo comparten la página y `sw.js` para saber si el
// service worker de la tablet quedó viejo respecto al servidor (`features/tablet/pwa.ts`).
const commit = gitCommit();
const build = buildId(pkg.version, commit);

/** Escribe `dist/sw.js` (service worker de la tablet) al terminar la compilación. */
function tabletServiceWorker(): Plugin {
  let distDir = '';
  return {
    name: 'tlaku-tablet-sw',
    apply: 'build',
    configResolved(config) {
      distDir = resolve(config.root, config.build.outDir);
    },
    closeBundle() {
      generateSw({ distDir, version: pkg.version, commit });
    },
  };
}

export default defineConfig({
  plugins: [react(), tabletServiceWorker()],
  define: { __TLAKU_BUILD__: JSON.stringify(build) },
  clearScreen: false,
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: 'ws', host, port: 1421 } : undefined,
    watch: { ignored: ['**/src-tauri/**'] },
    // El manual (docs/manual/) y THIRD_PARTY.md viven fuera de apps/desktop y se importan con `?raw`.
    fs: { allow: ['../..'] },
  },
  build: {
    target: 'es2022',
    sourcemap: false,
    // Dos páginas: la app y `/diag.html` (diagnóstico de la tablet, con su propio código y sin scripts en línea).
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL('./index.html', import.meta.url)),
        diag: fileURLToPath(new URL('./diag.html', import.meta.url)),
      },
    },
  },
  test: {
    environment: 'node',
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx'],
  },
});
