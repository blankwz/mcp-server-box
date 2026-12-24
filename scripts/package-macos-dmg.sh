#!/usr/bin/env bash
set -euo pipefail

# Package a compiled macOS mcp-server-box binary into a drag-and-drop .app + .dmg installer.
# Usage: scripts/package-macos-dmg.sh <binary_path> <version> <output_dmg_path>

if [ "$#" -lt 3 ]; then
  echo "Usage: $0 <binary_path> <version> <output_dmg_path>" >&2
  exit 1
fi

BIN_PATH="$1"
VERSION="$2"
OUT_DMG="$3"

if [ ! -f "$BIN_PATH" ]; then
  echo "ERROR: binary not found at '$BIN_PATH'" >&2
  exit 1
fi

if ! command -v hdiutil >/dev/null 2>&1; then
  echo "ERROR: hdiutil is required and only available on macOS." >&2
  exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

STAGE_DIR="$WORK_DIR/dmg-stage"
APP_NAME="MCP Server Box.app"
APP_DIR="$STAGE_DIR/$APP_NAME"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$BIN_PATH" "$MACOS_DIR/mcp-server-box"
chmod +x "$MACOS_DIR/mcp-server-box"

# Generate AppIcon.icns from assets/mcp-icon-192.png using macOS built-in sips + iconutil
ICON_SRC="assets/mcp-icon-192.png"
ICON_PLIST_ENTRY=""
if [ -f "$ICON_SRC" ] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
  ICONSET_DIR="$WORK_DIR/AppIcon.iconset"
  mkdir -p "$ICONSET_DIR"
  for sz in 16 32 128 256 512; do
    sips -z "$sz" "$sz" "$ICON_SRC" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null 2>&1 || true
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" "$ICON_SRC" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null 2>&1 || true
  done
  if iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/AppIcon.icns" >/dev/null 2>&1; then
    ICON_PLIST_ENTRY="  <key>CFBundleIconFile</key>
  <string>AppIcon</string>"
  fi
fi

cat > "$CONTENTS_DIR/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>MCP Server Box</string>
  <key>CFBundleDisplayName</key>
  <string>MCP Server Box</string>
  <key>CFBundleIdentifier</key>
  <string>dev.mcpserverbox.app</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>mcp-server-box</string>
${ICON_PLIST_ENTRY}
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

# Ad-hoc sign so Apple Silicon Mach-O passes local AMFI checks
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP_DIR"
fi

# Add Applications symlink and helper docs into DMG root
ln -s /Applications "$STAGE_DIR/Applications"
[ -f "README.md" ] && cp "README.md" "$STAGE_DIR/"
[ -f "config.example.toml" ] && cp "config.example.toml" "$STAGE_DIR/"

rm -f "$OUT_DMG"
hdiutil create \
  -volname "MCP Server Box ${VERSION}" \
  -srcfolder "$STAGE_DIR" \
  -ov \
  -format UDZO \
  "$OUT_DMG"

hdiutil verify "$OUT_DMG"
echo "DMG packaged and verified: $OUT_DMG"
