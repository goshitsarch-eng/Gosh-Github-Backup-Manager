#!/usr/bin/env bash
# Build the Rust binary and assemble a macOS .app bundle.
#
# Usage: ./scripts/bundle-macos.sh [target-triple]
#   Default target: the host arch. For a universal binary, build both
#   aarch64-apple-darwin and x86_64-apple-darwin first and pass
#   "universal" to lipo them together.
# Signing: set SIGN_ID to a codesigning identity to sign; notarization
# is intentionally left to release automation with real credentials.
set -euo pipefail
cd "$(dirname "$0")/.."

APP="target/release/Gosh GitHub Backup Manager.app"
BIN_NAME="gosh-github-backup-manager"

if [ "${1:-}" = "universal" ]; then
    cargo build --release --locked -p gosh-app --target aarch64-apple-darwin
    cargo build --release --locked -p gosh-app --target x86_64-apple-darwin
    mkdir -p target/release
    lipo -create -output "target/release/$BIN_NAME" \
        "target/aarch64-apple-darwin/release/$BIN_NAME" \
        "target/x86_64-apple-darwin/release/$BIN_NAME"
elif [ $# -ge 1 ] && [ -n "$1" ]; then
    cargo build --release --locked -p gosh-app --target "$1"
    mkdir -p target/release
    cp "target/$1/release/$BIN_NAME" "target/release/$BIN_NAME"
else
    cargo build --release --locked -p gosh-app
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/$BIN_NAME" "$APP/Contents/MacOS/$BIN_NAME"
cp assets/icon.icns "$APP/Contents/Resources/AppIcon.icns"
# The texts of the licenses of everything that is in the program.
python3 scripts/licenses.py "$APP/Contents/Resources/licenses"
VERSION="$(grep -m1 '^version = ' Cargo.toml | sed 's/.*\"\(.*\)\".*/\1/')"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Gosh GitHub Backup Manager</string>
    <key>CFBundleDisplayName</key><string>Gosh GitHub Backup Manager</string>
    <key>CFBundleIdentifier</key><string>com.goshitsarch-eng.gosh-github-backup-manager</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleExecutable</key><string>$BIN_NAME</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>LSMinimumSystemVersion</key><string>10.15</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

if [ -n "${SIGN_ID:-}" ]; then
    codesign --force --options runtime --sign "$SIGN_ID" "$APP"
    echo "Signed with identity: $SIGN_ID"
fi
echo "Bundle: $APP"
