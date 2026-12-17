#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="Token Monitor"
EXEC_NAME="TokenMonitor"
BUNDLE_DIR="$ROOT_DIR/dist/${APP_NAME}.app"
CONTENTS_DIR="$BUNDLE_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
ICON_SRC="$ROOT_DIR/assets/AppIcon.icns"

INSTALL_TO_APPS=false
for arg in "$@"; do
  if [ "$arg" = "--install" ]; then
    INSTALL_TO_APPS=true
  fi
done

CARGO_BIN="${CARGO_BIN:-cargo}"
if ! command -v "$CARGO_BIN" >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then
  CARGO_BIN="$HOME/.cargo/bin/cargo"
fi

echo "==> Building release binary..."
(cd "$ROOT_DIR" && "$CARGO_BIN" build --release -p token-monitor-app)

echo "==> Assembling macOS .app bundle at $BUNDLE_DIR..."
rm -rf "$BUNDLE_DIR" "$ROOT_DIR/dist/ModelQuotaDashboard.app" "$ROOT_DIR/dist/QuotaPulse.app"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR/en.lproj" "$RESOURCES_DIR/zh_CN.lproj"
cp "$ROOT_DIR/target/release/token-monitor-app" "$MACOS_DIR/$EXEC_NAME"
chmod +x "$MACOS_DIR/$EXEC_NAME"

if [ -f "$ICON_SRC" ]; then
  cp "$ICON_SRC" "$RESOURCES_DIR/AppIcon.icns"
fi

cat > "$RESOURCES_DIR/en.lproj/InfoPlist.strings" <<'STRINGS'
"CFBundleDisplayName" = "Token Monitor";
"CFBundleName" = "Token Monitor";
STRINGS

cat > "$RESOURCES_DIR/zh_CN.lproj/InfoPlist.strings" <<'STRINGS'
"CFBundleDisplayName" = "Token Monitor";
"CFBundleName" = "Token Monitor";
STRINGS

cat > "$CONTENTS_DIR/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh_CN</string>
  <key>CFBundleDisplayName</key>
  <string>Token Monitor</string>
  <key>CFBundleExecutable</key>
  <string>TokenMonitor</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.listenergao.token-monitor</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleLocalizations</key>
  <array>
    <string>zh_CN</string>
    <string>en</string>
  </array>
  <key>CFBundleName</key>
  <string>Token Monitor</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.1.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSEnvironment</key>
  <dict>
    <key>RUNE_LAUNCH_PLAIN</key>
    <string>1</string>
  </dict>
  <key>LSHasLocalizedDisplayName</key>
  <true/>
  <key>LSMinimumSystemVersion</key>
  <string>14.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$BUNDLE_DIR" >/dev/null 2>&1 || true
fi

if [ "$INSTALL_TO_APPS" = true ]; then
  TARGET_APP="/Applications/${APP_NAME}.app"
  echo "==> Installing to $TARGET_APP..."
  rm -rf "$TARGET_APP"
  cp -R "$BUNDLE_DIR" "$TARGET_APP"
  touch "$TARGET_APP"
  echo "==> Installed: $TARGET_APP"
fi

echo "==> Done: $BUNDLE_DIR"
