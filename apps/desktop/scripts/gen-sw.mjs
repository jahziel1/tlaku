// Genera `dist/sw.js`, el service worker de la tablet, al terminar la compilación (lo llama el plugin de
// `vite.config.ts`; también sirve a mano: `node scripts/gen-sw.mjs [dist]`).
//
// La lógica vive en `src/features/tablet/sw.ts` (con pruebas); aquí se transpila a JavaScript, se le quitan
// los `export` y se le agrega la llamada de arranque con la lista de precarga y el identificador de
// compilación. Sin Workbox: el archivo resultante se lee entero en un minuto.
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const here = dirname(fileURLToPath(import.meta.url));
const SW_SOURCE = join(here, '..', 'src', 'features', 'tablet', 'sw.ts');

/**
 * Qué archivos de `assets/` son código de la app (se precargan): programas, estilos, tipografías y wasm.
 * Las imágenes (capturas del manual...) no: pesan MB, la tablet no las necesita sin red.
 */
const CODE_EXT = /\.(?:m?js|css|woff2?|wasm)$/;

/** Archivos sueltos (no de `assets/`) que forman parte del shell de la app. */
const SHELL_FILES = ['index.html', 'manifest.webmanifest', 'favicon.svg', 'theme-init.js'];

/** Hash corto del commit actual, o `null` si no hay git. */
export function gitCommit() {
  try {
    return execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: here, stdio: ['ignore', 'pipe', 'ignore'] })
      .toString()
      .trim();
  } catch {
    return null;
  }
}

/** Identificador de compilación: versión de la app + hash corto del commit (`0.1.4-ab12cd3`). */
export function buildId(version, commit) {
  return `${version}-${commit || 'nogit'}`;
}

function walk(dir) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(path));
    else if (entry.isFile()) out.push(path);
  }
  return out;
}

function exists(path) {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/**
 * Lista de precarga de una carpeta `dist`: solo archivos que existen en ella. Rutas absolutas con `/`,
 * ordenadas: `index.html`, el manifiesto, el favicon, `theme-init.js`, los iconos y los archivos con huella
 * de `assets/` que son código (ver `CODE_EXT`). `sw.js` no se lista a sí mismo.
 */
export function collectPrecache(distDir) {
  const urls = [];
  for (const name of SHELL_FILES) if (exists(join(distDir, name))) urls.push(`/${name}`);
  for (const sub of ['icons', 'assets']) {
    const dir = join(distDir, sub);
    let files;
    try {
      files = walk(dir);
    } catch {
      continue; // la carpeta no existe en esta compilación
    }
    for (const file of files) {
      if (sub === 'assets' && !CODE_EXT.test(file)) continue; // también deja fuera los .map
      urls.push('/' + relative(distDir, file).split(sep).join('/'));
    }
  }
  return [...new Set(urls)].sort();
}

/** `sw.ts` convertido a JavaScript de script clásico (sin `export`). */
export function swScript() {
  const { outputText } = ts.transpileModule(readFileSync(SW_SOURCE, 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext, removeComments: false },
  });
  return outputText.replace(/^export (?=function|const)/gm, '');
}

/** El texto completo de `sw.js`. */
export function renderSw({ build, precache }) {
  return [
    `// Service worker de Tlaku (tablet). Generado por scripts/gen-sw.mjs: no se edita a mano.`,
    `// Compilación ${build}.`,
    swScript(),
    `installServiceWorker(self, { build: ${JSON.stringify(build)}, precache: ${JSON.stringify(precache, null, 2)} });`,
    '',
  ].join('\n');
}

/** Escribe `<distDir>/sw.js`. Devuelve lo que contiene. */
export function generateSw({ distDir, version, commit }) {
  const build = buildId(version, commit);
  const precache = collectPrecache(distDir);
  writeFileSync(join(distDir, 'sw.js'), renderSw({ build, precache }));
  return { build, precache };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const distDir = process.argv[2] ?? join(here, '..', 'dist');
  const { version } = JSON.parse(readFileSync(join(here, '..', 'package.json'), 'utf8'));
  const { build, precache } = generateSw({ distDir, version, commit: gitCommit() });
  console.log(`sw.js: compilación ${build}, ${precache.length} archivos en la precarga`);
}
