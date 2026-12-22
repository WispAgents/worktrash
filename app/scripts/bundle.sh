#!/bin/bash
# Builds dist/Worktrash.app for this Mac's processor. Signed to run here only, unless you say who signs it.
#   SIGN="Developer ID Application: …"   sign it to share
#   --notarize                           also send it to Apple and staple the ticket (needs SIGN and
#                                        NOTARY_KEY, NOTARY_KEY_ID, NOTARY_ISSUER: an App Store Connect API key)
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/Worktrash.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/worktrash-app "$app/Contents/MacOS/Worktrash"
set=$(mktemp -d)/icon.iconset
mkdir "$set"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon.png --out "$set/icon_${s}x${s}.png" > /dev/null
  sips -z $((s * 2)) $((s * 2)) assets/icon.png --out "$set/icon_${s}x${s}@2x.png" > /dev/null
done
iconutil -c icns "$set" -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Worktrash</string>
<key>CFBundleIdentifier</key><string>dev.trywisp.worktrash</string>
<key>CFBundleExecutable</key><string>Worktrash</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
if [ -n "${SIGN:-}" ]; then stamp=--timestamp; else stamp=--timestamp=none; fi
codesign --force --options runtime $stamp --sign "${SIGN:--}" "$app"
codesign --verify --deep --strict "$app"
if [ "${1:-}" = --notarize ]; then
  zip=dist/notarize.zip
  ditto -c -k --keepParent "$app" "$zip"
  scripts/notarize.sh "$zip"
  rm "$zip"
  xcrun stapler staple "$app"
  spctl --assess --type execute --verbose=2 "$app"
fi
echo "$PWD/$app"
