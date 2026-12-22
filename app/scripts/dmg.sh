#!/bin/bash
# Packs a notarized dist/Worktrash.app as dist/Worktrash.dmg (signed, notarized and stapled too) and
# dist/Worktrash.app.zip. Same variables as bundle.sh --notarize.
set -euo pipefail
cd "$(dirname "$0")/.."
app=dist/Worktrash.app dmg=dist/Worktrash.dmg
xcrun stapler validate "$app"
box=$(mktemp -d)
ditto "$app" "$box/Worktrash.app"
ln -s /Applications "$box/Applications"
hdiutil create -volname Worktrash -srcfolder "$box" -ov -format UDZO -fs HFS+ "$dmg"
rm -r "$box"
codesign --force --timestamp --sign "${SIGN:?}" "$dmg"
scripts/notarize.sh "$dmg"
xcrun stapler staple "$dmg"
spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
ditto -c -k --keepParent "$app" dist/Worktrash.app.zip
ls -l "$dmg" dist/Worktrash.app.zip
