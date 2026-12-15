#!/usr/bin/env bash
# Builds a self-contained x86_64 AppImage of iFlash ESP Studio.
# Usage: scripts/build-appimage.sh
# Output: dist/iFlash-ESP-Studio-x86_64.AppImage
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

ARCH="$(uname -m)"
if [[ "$ARCH" != "x86_64" ]]; then
    echo "error: this script builds an x86_64 AppImage (current architecture: $ARCH)" >&2
    exit 1
fi

APP_ID="iflash-esp-studio"
APP_NAME="iFlash ESP Studio"
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
OUT_DIR="$ROOT/dist"
WORK="$ROOT/target/appimage"
APPDIR="$WORK/${APP_ID}.AppDir"
TOOLS_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/iflash-esp-studio-tools"
TOOL="$TOOLS_DIR/appimagetool-x86_64.AppImage"
TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"

echo "==> Building release binary"
cargo build --release

echo "==> Preparing AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
         "$APPDIR/usr/share/metainfo"

install -m 755 "target/release/${APP_ID}" "$APPDIR/usr/bin/${APP_ID}"
install -m 644 "packaging/${APP_ID}.desktop" "$APPDIR/usr/share/applications/${APP_ID}.desktop"
install -m 644 "packaging/${APP_ID}.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/${APP_ID}.png"
# Top-level files are required by the AppImage specification.
install -m 644 "packaging/${APP_ID}.desktop" "$APPDIR/${APP_ID}.desktop"
install -m 644 "packaging/${APP_ID}.png" "$APPDIR/${APP_ID}.png"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/iflash-esp-studio" "$@"
APPRUN
chmod 755 "$APPDIR/AppRun"

cat > "$APPDIR/usr/share/metainfo/${APP_ID}.appdata.xml" <<META
<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>${APP_ID}</id>
  <name>${APP_NAME}</name>
  <summary>Build, flash and monitor ESP32 firmware with native espflash</summary>
  <metadata_license>MIT</metadata_license>
  <project_license>MIT</project_license>
  <description>
    <p>iFlash ESP Studio is a lightweight desktop tool for ESP32-family devices. It scans USB/serial ports, compiles ESP-IDF projects, flashes firmware natively with espflash (no Python needed for flashing), supports prebuilt .bin files and includes a built-in terminal and automatic updates.</p>
  </description>
  <launchable type="desktop-id">${APP_ID}.desktop</launchable>
  <developer_name>Maze404 &amp; Opencode</developer_name>
  <url type="homepage">https://github.com/mazee404/iflash-esp-studio</url>
  <releases>
    <release version="${VERSION}" date="2026-12-15"/>
  </releases>
</component>
META

if [[ ! -x "$TOOL" ]]; then
    echo "==> Downloading appimagetool"
    mkdir -p "$TOOLS_DIR"
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 3 -o "$TOOL" "$TOOL_URL"
    else
        wget -O "$TOOL" "$TOOL_URL"
    fi
    chmod 755 "$TOOL"
fi

echo "==> Building AppImage"
mkdir -p "$OUT_DIR"
OUT="$OUT_DIR/iFlash-ESP-Studio-x86_64.AppImage"
rm -f "$OUT"
# APPIMAGE_EXTRACT_AND_RUN lets appimagetool run on systems without FUSE.
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1 "$TOOL" --no-appstream "$APPDIR" "$OUT"
chmod 755 "$OUT"

echo "==> Done: $OUT"
ls -lh "$OUT"
