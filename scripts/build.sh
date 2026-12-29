#!/bin/bash
# Compila Nexo sin Xcode: núcleo Rust → enlaces UniFFI → app Swift → Nexo.app firmada.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export MACOSX_DEPLOYMENT_TARGET=14.0

echo "▸ Núcleo Rust (nexo-core)…"
cargo build --release -p nexo-core

echo "▸ Enlaces Swift (UniFFI)…"
cargo run --quiet --release -p uniffi-bindgen -- generate \
    --library target/release/libnexo_core.dylib --language swift --out-dir target/uniffi
mkdir -p macos/Sources/nexo_coreFFI macos/Sources/Nexo/Generated macos/.rust-lib
cp target/uniffi/nexo_coreFFI.h macos/Sources/nexo_coreFFI/nexo_coreFFI.h
cp target/uniffi/nexo_coreFFI.modulemap macos/Sources/nexo_coreFFI/module.modulemap
cmp -s target/uniffi/nexo_core.swift macos/Sources/Nexo/Generated/nexo_core.swift \
    || cp target/uniffi/nexo_core.swift macos/Sources/Nexo/Generated/nexo_core.swift
# Solo la biblioteca estática: si el .dylib estuviera al lado, el enlazador lo preferiría.
cp target/release/libnexo_core.a macos/.rust-lib/libnexo_core.a

echo "▸ App Swift…"
# Al enlazar, SwiftPM no detecta la versión del SDK y marca la app como hecha con el
# de macOS 14: AppKit la dibuja entonces en modo compatible, sin los controles de
# cristal (Liquid Glass) de macOS 26. Se le pasa la versión de verdad.
SWIFT_FLAGS=(-c release --package-path macos
    -Xlinker -platform_version -Xlinker macos
    -Xlinker "$MACOSX_DEPLOYMENT_TARGET" -Xlinker "$(xcrun --show-sdk-version)")
swift build "${SWIFT_FLAGS[@]}"
BIN="$(swift build "${SWIFT_FLAGS[@]}" --show-bin-path)/Nexo"

echo "▸ Icono…"
mkdir -p build
if [ ! -f build/AppIcon.icns ] || [ scripts/make-icon.swift -nt build/AppIcon.icns ]; then
    rm -rf build/AppIcon.iconset
    swiftc -O scripts/make-icon.swift -o build/make-icon
    build/make-icon build/AppIcon.iconset
    iconutil -c icns build/AppIcon.iconset -o build/AppIcon.icns
fi

echo "▸ Nexo.app…"
APP="build/Nexo.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/Nexo"
strip -x "$APP/Contents/MacOS/Nexo"
cp macos/Info.plist "$APP/Contents/Info.plist"
if [ -n "${NEXO_SYNC_URL:-}" ]; then
    /usr/bin/plutil -insert NexoSyncURL -string "$NEXO_SYNC_URL" "$APP/Contents/Info.plist"
fi
cp build/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
codesign --force --sign - --timestamp=none "$APP"

echo "✓ Listo: $ROOT/$APP ($(du -sh "$APP" | cut -f1))"
