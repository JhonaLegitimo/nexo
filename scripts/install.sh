#!/bin/bash
# Compila (si hace falta) y copia Nexo.app a ~/Applications.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/build/Nexo.app"
[ -d "$APP" ] || "$ROOT/scripts/build.sh"
DEST="$HOME/Applications"
mkdir -p "$DEST"
if pgrep -xq Nexo; then
    osascript -e 'tell application id "local.nexo.app" to quit' || true
    sleep 1
fi
rm -rf "$DEST/Nexo.app"
cp -R "$APP" "$DEST/"
echo "✓ Instalado en $DEST/Nexo.app"
open "$DEST/Nexo.app"
