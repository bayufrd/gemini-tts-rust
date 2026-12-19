#!/bin/zsh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="gemini-tts-rs"
DIST_DIR="$ROOT/dist"
APP_BUNDLE="$DIST_DIR/${APP_NAME}.app"
CONTENTS="$APP_BUNDLE/Contents"
MACOS="$CONTENTS/MacOS"
RESOURCES="$CONTENTS/Resources"
BIN_SRC="$ROOT/target/release/gemini-tts-rs"

if [[ ! -f "$BIN_SRC" ]]; then
  echo "Release binary not found, building..."
  (cd "$ROOT" && cargo build --release)
fi

rm -rf "$APP_BUNDLE"
mkdir -p "$MACOS" "$RESOURCES"

# Pure native Rust executable — no Brave, no WebView, no shell wrapper
cp "$BIN_SRC" "$MACOS/gemini-tts-rs"
chmod +x "$MACOS/gemini-tts-rs"

if [[ -f "$ROOT/assets/AppIcon.icns" ]]; then
  cp "$ROOT/assets/AppIcon.icns" "$RESOURCES/AppIcon.icns"
fi

cat > "$CONTENTS/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>gemini-tts-rs</string>
  <key>CFBundleDisplayName</key>
  <string>gemini-tts-rs</string>
  <key>CFBundleIdentifier</key>
  <string>local.gemini-tts-rs.app</string>
  <key>CFBundleVersion</key>
  <string>0.2.0</string>
  <key>CFBundleShortVersionString</key>
  <string>0.2.0</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>gemini-tts-rs</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>LSArchitecturePriority</key>
  <array>
    <string>x86_64</string>
  </array>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

# Install to /Applications (or ~/Applications if not writable)
if [[ -w "/Applications" ]]; then
  TARGET="/Applications/${APP_NAME}.app"
else
  mkdir -p "$HOME/Applications"
  TARGET="$HOME/Applications/${APP_NAME}.app"
fi

rm -rf "$TARGET"
cp -R "$APP_BUNDLE" "$TARGET"

echo "Built: $APP_BUNDLE"
echo "Installed: $TARGET"
du -sh "$APP_BUNDLE"
file "$MACOS/gemini-tts-rs"
