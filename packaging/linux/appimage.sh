#!/usr/bin/env bash
# appimage.sh APPIMAGETOOL OUTPUT: packs stage/lib from stage.sh.
set -euo pipefail
cd "$(dirname "$0")/../.."
app=stage/ProBook.AppDir
rm -rf "$app"
mkdir -p "$app/usr/lib"
cp -r stage/lib "$app/usr/lib/probook"
cp packaging/linux/probook.desktop "$app/"
cp packaging/icon-256.png "$app/probook.png"
ln -s probook.png "$app/.DirIcon"
ln -s usr/lib/probook/probook "$app/AppRun"
APPIMAGE_EXTRACT_AND_RUN=1 "$1" --no-appstream "$app" "$2"
