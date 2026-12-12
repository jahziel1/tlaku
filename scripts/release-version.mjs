#!/usr/bin/env node
// Pasos de versión que antes se hacían a mano. Guía: docs/publicar.md#sacar-una-versión
//
//   node scripts/release-version.mjs bump X.Y.Z        antes de la etiqueta
//   node scripts/release-version.mjs after vX.Y.Z      después de publicar la Release
//   node scripts/release-version.mjs flathub-fuentes vX.Y.Z   solo la carpeta de Flathub que compila desde fuentes
//
// `bump` cambia la versión en los tres lugares que compara el paso «Verificar versión» de
// release.yml (Cargo.toml de la raíz, tauri.conf.json y package.json) más package-lock.json y
// Cargo.lock (con `cargo update --workspace --offline`).
// `after` lee los archivos de la Release publicada (API pública de GitHub, sin token) y pone al día
// los botones de descarga de README.md y README.es.md, el cask de Homebrew (versión y SHA256 del
// .dmg), los manifiestos de winget (packaging/winget/.../X.Y.Z, con scripts/winget-manifests.mjs) y la
// carpeta del PR a Flathub (copia de packaging/flatpak con los .deb por URL + SHA256 de la Release).
// Con `--fuentes`, `after` también genera la carpeta de Flathub en modo B (compila desde el código; ver
// `flathub-fuentes`). No sube nada: el tap y el PR de winget los envía el autor (docs/publicar.md#dar-de-alta-en-tiendas).
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..');
const REPO = 'jahziel1/tlaku';
const SEMVER = /^\d+\.\d+\.\d+$/;

const leer = (rel) => readFileSync(join(RAIZ, rel), 'utf8');
const escribir = (rel, texto) => writeFileSync(join(RAIZ, rel), texto);

/** Reemplaza con `re` y falla si no hubo exactamente `veces` coincidencias. */
export function sustituir(texto, re, nuevo, donde, veces = 1) {
  const n = [...texto.matchAll(new RegExp(re.source, re.flags.includes('g') ? re.flags : `${re.flags}g`))].length;
  if (n !== veces) throw new Error(`${donde}: esperaba ${veces} coincidencia(s) de ${re}, hay ${n}`);
  return texto.replace(new RegExp(re.source, re.flags.includes('g') ? re.flags : `${re.flags}g`), nuevo);
}

export function versionActual() {
  return JSON.parse(leer('apps/desktop/src-tauri/tauri.conf.json')).version;
}

function bump(version) {
  if (!SEMVER.test(version ?? '')) throw new Error('uso: bump X.Y.Z');
  const antes = versionActual();
  const cargo = leer('Cargo.toml');
  escribir(
    'Cargo.toml',
    sustituir(cargo, /(\[workspace\.package\][^[]*?\nversion = )"[^"]+"/, `$1"${version}"`, 'Cargo.toml'),
  );
  for (const rel of ['apps/desktop/src-tauri/tauri.conf.json', 'apps/desktop/package.json']) {
    escribir(rel, sustituir(leer(rel), /^( {2}"version": )"[^"]+"/m, `$1"${version}"`, rel));
  }
  // package-lock.json: la raíz y packages[""] (las dos primeras apariciones).
  const lock = 'apps/desktop/package-lock.json';
  const datos = JSON.parse(leer(lock));
  datos.version = version;
  datos.packages[''].version = version;
  escribir(lock, `${JSON.stringify(datos, null, 2)}\n`);
  execFileSync('cargo', ['update', '--workspace', '--offline'], { cwd: RAIZ, stdio: 'inherit' });
  console.log(`Versión ${antes} -> ${version}. Revisa con git diff y crea la etiqueta v${version} solo con aprobación.`);
}

/**
 * README: los cuatro botones de descarga (vA.B.C/Tlaku_A.B.C_), el título «Download the beta (A.B.C)»
 * o «Descarga la beta (A.B.C)» y «Tlaku **A.B.C (beta)**» de la instalación.
 */
export function botonesReadme(texto, version, donde) {
  let t = sustituir(
    texto,
    /releases\/download\/v\d+\.\d+\.\d+\/Tlaku_\d+\.\d+\.\d+_/,
    `releases/download/v${version}/Tlaku_${version}_`,
    donde,
    4,
  );
  t = sustituir(t, /^(### (?:Download the beta|Descarga la beta) \()\d+\.\d+\.\d+\)/m, `$1${version})`, donde);
  return sustituir(t, /Tlaku \*\*\d+\.\d+\.\d+ \(beta\)\*\*/, `Tlaku **${version} (beta)**`, donde);
}

export function cask(texto, version, sha256) {
  let t = sustituir(texto, /^( {2}version )"[^"]+"/m, `$1"${version}"`, 'cask');
  t = sustituir(t, /^( {2}sha256 )"[0-9a-f]{64}"/m, `$1"${sha256}"`, 'cask');
  return t;
}

const FLATPAK = 'packaging/flatpak';
const FLATHUB = 'packaging/flathub/io.github.jahziel1.tlaku';
const APP_ID = 'io.github.jahziel1.tlaku';
const CABECERA_FLATHUB = (version) => `# Manifiesto para el PR a Flathub (estrategia A: reempaqueta los .deb de la Release v${version}).
# Lo genera \`node scripts/release-version.mjs after v${version}\` desde packaging/flatpak/${APP_ID}.yml,
# con las fuentes locales cambiadas por URL + sha256. No lo edites a mano: cambia el de packaging/flatpak.
# Pasos del envío y riesgos (Flathub pide compilar desde fuentes): docs/publicar.md#flathub-linux.
#
# Probar en Linux (con flatpak-builder):
#   flatpak-builder --user --install-deps-from=flathub --force-clean \\
#     --repo=repo build-dir ${APP_ID}.yml
`;

/** Manifiesto de Flathub a partir del de packaging/flatpak: cabecera propia y .deb por URL + SHA256. */
export function manifiestoFlathub(texto, version, shaAmd64, shaArm64) {
  const cuerpo = texto.replace(/^(#[^\n]*\n)+/, '');
  let t = sustituir(
    cuerpo,
    /^( +)path: debs\/tlaku_x86_64\.deb$/m,
    `$1url: https://github.com/${REPO}/releases/download/v${version}/Tlaku_${version}_amd64.deb\n$1sha256: ${shaAmd64}`,
    'manifiesto flatpak (x86_64)',
  );
  t = sustituir(
    t,
    /^( +)path: debs\/tlaku_aarch64\.deb$/m,
    `$1url: https://github.com/${REPO}/releases/download/v${version}/Tlaku_${version}_arm64.deb\n$1sha256: ${shaArm64}`,
    'manifiesto flatpak (aarch64)',
  );
  return CABECERA_FLATHUB(version) + t;
}

const FLATHUB_B = 'packaging/flathub/io.github.jahziel1.tlaku-fuentes';
const CABECERA_FLATHUB_B = (version) => `# Manifiesto para el PR a Flathub (estrategia B: compila Tlaku desde la etiqueta v${version}, sin red).
# Lo genera \`node scripts/release-version.mjs flathub-fuentes v${version}\` desde
# packaging/flatpak/${APP_ID}.fuentes.yml, con la fuente local cambiada por la etiqueta y el commit.
# Junto a este archivo van cargo-sources.json y node-sources.json (scripts/flathub-fuentes.sh).
# No lo edites a mano: cambia el de packaging/flatpak. Pasos y riesgos: docs/publicar.md#flathub-linux.
#
# Probar en Linux (con flatpak-builder):
#   flatpak-builder --user --install-deps-from=flathub --force-clean \\
#     --repo=repo build-dir ${APP_ID}.yml
`;

/**
 * Manifiesto de Flathub en modo B a partir de packaging/flatpak/<id>.fuentes.yml: cabecera propia y la
 * fuente `type: dir` (copia local del repositorio) cambiada por `type: git` con la etiqueta y el commit.
 */
export function manifiestoFlathubFuentes(texto, version, commit) {
  if (!/^[0-9a-f]{40}$/.test(commit ?? '')) throw new Error('el commit debe ser un SHA-1 de 40 caracteres');
  const cuerpo = texto.replace(/^(#[^\n]*\n)+/, '');
  const t = sustituir(
    cuerpo,
    /^( +)- type: dir\n +path: \.\.\/\.\.\n +skip: \[[^\]\n]*\]\n/m,
    `$1- type: git\n$1  url: https://github.com/${REPO}.git\n$1  tag: v${version}\n$1  commit: ${commit}\n`,
    'manifiesto flatpak desde fuentes (fuente dir)',
  );
  return CABECERA_FLATHUB_B(version) + t;
}

/** Commit al que apunta la etiqueta en GitHub (API pública, sin token). */
async function commitDeEtiqueta(tag) {
  const r = await fetch(`https://api.github.com/repos/${REPO}/commits/${tag}`, {
    headers: { accept: 'application/vnd.github+json' },
  });
  if (!r.ok) throw new Error(`La etiqueta ${tag} no está en GitHub (HTTP ${r.status})`);
  return (await r.json()).sha;
}

/**
 * Carpeta del PR a Flathub en modo B: el manifiesto con la etiqueta y el commit, y los cargo-sources.json y
 * node-sources.json que genera scripts/flathub-fuentes.sh (necesita red, git y python3; unos minutos).
 */
async function flathubFuentes(tag, { generar = true } = {}) {
  if (!/^v\d+\.\d+\.\d+$/.test(tag ?? '')) throw new Error('uso: flathub-fuentes vX.Y.Z');
  const version = tag.slice(1);
  if (version !== versionActual()) throw new Error(`tauri.conf.json dice ${versionActual()}, no ${version}`);
  const commit = await commitDeEtiqueta(tag);
  mkdirSync(join(RAIZ, FLATHUB_B), { recursive: true });
  const yml = `${APP_ID}.yml`;
  escribir(`${FLATHUB_B}/${yml}`, manifiestoFlathubFuentes(leer(`${FLATPAK}/${APP_ID}.fuentes.yml`), version, commit));
  if (generar) {
    execFileSync('bash', [join(RAIZ, 'scripts/flathub-fuentes.sh'), join(RAIZ, FLATHUB_B)], { stdio: 'inherit' });
  }
  console.log(`\nCarpeta de Flathub (compila desde fuentes) lista para ${tag} (${commit.slice(0, 12)}): ${FLATHUB_B}`);
}

const shaDe = (asset, nombre) => {
  const sha = (asset?.digest ?? '').replace(/^sha256:/, '');
  if (!/^[0-9a-f]{64}$/.test(sha)) throw new Error(`GitHub no dio el SHA256 de ${nombre}`);
  return sha;
};

async function after(tag, fuentes = false) {
  if (!/^v\d+\.\d+\.\d+$/.test(tag ?? '')) throw new Error('uso: after vX.Y.Z');
  const version = tag.slice(1);
  if (version !== versionActual()) throw new Error(`tauri.conf.json dice ${versionActual()}, no ${version}`);
  const r = await fetch(`https://api.github.com/repos/${REPO}/releases/tags/${tag}`, {
    headers: { accept: 'application/vnd.github+json' },
  });
  if (!r.ok) throw new Error(`La Release ${tag} no está publicada (HTTP ${r.status})`);
  const rel = await r.json();
  if (rel.draft) throw new Error(`${tag} sigue en borrador`);
  const assets = new Map(rel.assets.map((a) => [a.name, a]));
  const necesarios = ['x64-setup.exe', 'universal.dmg', 'amd64.deb', 'arm64.deb', 'amd64.AppImage'].map(
    (s) => `Tlaku_${version}_${s}`,
  );
  const faltan = necesarios.filter((n) => !assets.has(n));
  if (faltan.length) throw new Error(`faltan en la Release: ${faltan.join(', ')}`);
  const deb = (arq) => `Tlaku_${version}_${arq}.deb`;
  const sha = shaDe(assets.get(`Tlaku_${version}_universal.dmg`), 'el .dmg');
  const shaAmd64 = shaDe(assets.get(deb('amd64')), deb('amd64'));
  const shaArm64 = shaDe(assets.get(deb('arm64')), deb('arm64'));

  for (const f of ['README.md', 'README.es.md']) escribir(f, botonesReadme(leer(f), version, f));
  const rutaCask = 'packaging/homebrew/Casks/tlaku.rb';
  escribir(rutaCask, cask(leer(rutaCask), version, sha));
  for (const ext of ['desktop', 'metainfo.xml', 'mime.xml', 'svg']) {
    copyFileSync(join(RAIZ, FLATPAK, `${APP_ID}.${ext}`), join(RAIZ, FLATHUB, `${APP_ID}.${ext}`));
  }
  const yml = `${APP_ID}.yml`;
  escribir(`${FLATHUB}/${yml}`, manifiestoFlathub(leer(`${FLATPAK}/${yml}`), version, shaAmd64, shaArm64));
  if (fuentes) await flathubFuentes(tag);
  const fecha = rel.published_at.slice(0, 10);
  execFileSync(
    'node',
    [join(RAIZ, 'scripts/winget-manifests.mjs'), 'generate', tag, join(RAIZ, 'packaging/winget'), '--date', fecha],
    { stdio: 'inherit' },
  );
  console.log(`\nListo para ${tag}: README.md, README.es.md, ${rutaCask}, packaging/winget/.../${version} y ${FLATHUB}.
Siguiente: commit, copiar el cask al tap jahziel1/homebrew-tlaku y abrir el PR "Update" de winget.`);
}

const [cmd, ...args] = process.argv.slice(2);
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const accion = {
    bump: () => bump(args[0]),
    after: () => after(args[0], args.includes('--fuentes')),
    'flathub-fuentes': () => flathubFuentes(args[0], { generar: !args.includes('--sin-generar') }),
  }[cmd];
  if (!accion) {
    console.error('uso: release-version.mjs bump X.Y.Z | after vX.Y.Z [--fuentes] | flathub-fuentes vX.Y.Z [--sin-generar]');
    process.exit(2);
  }
  Promise.resolve(accion()).catch((e) => {
    console.error(e.message);
    process.exit(1);
  });
}
