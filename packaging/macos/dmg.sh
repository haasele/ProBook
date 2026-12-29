#!/usr/bin/env bash
# dmg.sh VERSION OUTPUT: one app for Apple silicon and Intel.
set -euo pipefail
cd "$(dirname "$0")/../.."
contents=stage/dmg/ProBook.app/Contents
rm -rf stage/dmg
mkdir -p "$contents/MacOS" "$contents/Resources"
packaging/stage.sh "$contents/MacOS" "$contents/Resources/backend" aarch64-apple-darwin x86_64-apple-darwin
lipo -create target/{aarch64,x86_64}-apple-darwin/release/probook -output "$contents/MacOS/probook"
sed "s/@VERSION@/$1/" packaging/macos/Info.plist > "$contents/Info.plist"
cp packaging/icon.icns "$contents/Resources/"
# "-" means: valid, but without a developer's name. Apple silicon starts nothing unsigned.
codesign --force --sign - "$contents/MacOS/uv"
codesign --force --sign - stage/dmg/ProBook.app
codesign --verify --strict --deep stage/dmg/ProBook.app
ln -s /Applications stage/dmg/Applications
# hdiutil sometimes reports "Resource busy" on the build machines.
for try in 1 2 3 4 5; do
  hdiutil create -volname ProBook -srcfolder stage/dmg -format UDZO -ov "$2" && exit 0
  sleep $((try * 3))
done
exit 1
