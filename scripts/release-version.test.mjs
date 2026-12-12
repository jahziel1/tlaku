// Pruebas de scripts/release-version.mjs: `node --test scripts/*.test.mjs`
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { botonesReadme, cask, manifiestoFlathub, sustituir } from './release-version.mjs';

const leer = (rel) => readFileSync(new URL(`../${rel}`, import.meta.url), 'utf8');

test('los botones de los dos README cambian a la versión nueva', () => {
  for (const f of ['README.md', 'README.es.md']) {
    const t = botonesReadme(leer(f), '9.8.7', f);
    assert.equal([...t.matchAll(/releases\/download\/v9\.8\.7\/Tlaku_9\.8\.7_/g)].length, 4);
    assert.doesNotMatch(t, /releases\/download\/v0\.\d+\.\d+\//);
    assert.match(t, /^### (Download the beta|Descarga la beta) \(9\.8\.7\)$/m);
    assert.match(t, /Tlaku \*\*9\.8\.7 \(beta\)\*\*/);
  }
});

test('el cask cambia versión y SHA256 y conserva lo demás', () => {
  const sha = 'a'.repeat(64);
  const t = cask(leer('packaging/homebrew/Casks/tlaku.rb'), '9.8.7', sha);
  assert.match(t, /^ {2}version "9\.8\.7"$/m);
  assert.match(t, new RegExp(`^ {2}sha256 "${sha}"$`, 'm'));
  assert.match(t, /Tlaku_#\{version\}_universal\.dmg/);
});

test('sustituir falla si el texto no tiene lo esperado', () => {
  assert.throws(() => sustituir('nada', /version "x"/, 'y', 'prueba'), /esperaba 1/);
  assert.throws(() => botonesReadme('sin botones', '1.0.0', 'README'), /esperaba 4/);
});

test('el manifiesto de Flathub cambia los .deb locales por URL y SHA256', () => {
  const a = 'a'.repeat(64);
  const b = 'b'.repeat(64);
  const t = manifiestoFlathub(leer('packaging/flatpak/io.github.jahziel1.tlaku.yml'), '9.8.7', a, b);
  assert.doesNotMatch(t, /path: debs\//);
  assert.match(t, new RegExp(`url: https://github\\.com/jahziel1/tlaku/releases/download/v9\\.8\\.7/Tlaku_9\\.8\\.7_amd64\\.deb\\n +sha256: ${a}`));
  assert.match(t, new RegExp(`Tlaku_9\\.8\\.7_arm64\\.deb\\n +sha256: ${b}`));
  assert.match(t, /^# Manifiesto para el PR a Flathub .*v9\.8\.7\)/);
  assert.match(t, /path: io\.github\.jahziel1\.tlaku\.mime\.xml/);
});
