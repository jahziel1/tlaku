#!/usr/bin/env bash
# Genera cargo-sources.json y node-sources.json para el manifiesto Flatpak que compila desde fuentes
# (packaging/flatpak/io.github.jahziel1.tlaku.fuentes.yml). Guía: docs/publicar.md#estrategia-b-compilar-desde-fuentes
#
#   bash scripts/flathub-fuentes.sh [carpeta-de-salida]     (por omisión: packaging/flatpak)
#
# Lee Cargo.lock y apps/desktop/package-lock.json del árbol actual: córrelo con la etiqueta de la
# versión a publicar ya extraída. Necesita red (baja las herramientas y consulta los registros de npm)
# y git, python3 (3.11 o más) y el módulo venv. No instala nada fuera de una carpeta temporal.
#
# Herramientas: https://github.com/flatpak/flatpak-builder-tools (MIT), fijadas a un commit para que
# el resultado no cambie sin avisar. Para actualizarlas, cambia HERRAMIENTAS_COMMIT y revisa el diff.
set -euo pipefail

HERRAMIENTAS_COMMIT=9d86d336a39b9af38b86f114b6ce5820fe260f91

raiz=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
salida=${1:-$raiz/packaging/flatpak}
mkdir -p "$salida"
salida=$(cd "$salida" && pwd)

trabajo=$(mktemp -d "${TMPDIR:-/tmp}/tlaku-flathub-fuentes.XXXXXX")
trap 'rm -rf "$trabajo"' EXIT

echo "Bajando flatpak-builder-tools ($HERRAMIENTAS_COMMIT)..."
git init -q "$trabajo/fbt"
git -C "$trabajo/fbt" fetch -q --depth 1 https://github.com/flatpak/flatpak-builder-tools.git "$HERRAMIENTAS_COMMIT"
git -C "$trabajo/fbt" checkout -q FETCH_HEAD

echo "Preparando un entorno de Python aparte..."
python3 -m venv "$trabajo/venv"
"$trabajo/venv/bin/pip" install -q --disable-pip-version-check \
  "aiohttp>=3.9.5,<4" "PyYAML>=6.0.2,<7" "tomlkit>=0.13.3,<1" "$trabajo/fbt/node"

echo "Generando cargo-sources.json..."
"$trabajo/venv/bin/python" "$trabajo/fbt/cargo/flatpak-cargo-generator.py" \
  "$raiz/Cargo.lock" -o "$salida/cargo-sources.json"

# flatpak-node-generator exige que no exista node_modules (su README: «must run when the node_modules
# directory is NOT present»): sin él, el árbol de dependencias que lee no es el del package-lock.json.
if [ -d "$raiz/apps/desktop/node_modules" ]; then
  echo "AVISO: existe apps/desktop/node_modules; si el resultado sale distinto del esperado, muévelo y repite." >&2
fi
echo "Generando node-sources.json..."
"$trabajo/venv/bin/flatpak-node-generator" npm "$raiz/apps/desktop/package-lock.json" \
  -o "$salida/node-sources.json"

ls -l "$salida/cargo-sources.json" "$salida/node-sources.json"
