#!/usr/bin/env bash
# The parts that every package contains, see README.md.
#   stage.sh PROGRAMS BACKEND TARGET...
# PROGRAMS gets uv (several targets: one universal program for macOS), BACKEND the Python files.
set -euo pipefail
cd "$(dirname "$0")/.."
programs=$1 backend=$2
shift 2

UV=0.13.13
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$programs" "$backend"

git archive HEAD:backend | tar -x -C "$backend"
rm -rf "$backend/tests"

# macOS has only the second one, Git for Windows only the first.
sha256=$(command -v sha256sum || echo "shasum -a 256")
found=()
for target in "$@"; do
  case $target in *windows*) file=uv-$target.zip ;; *) file=uv-$target.tar.gz ;; esac
  url=https://github.com/astral-sh/uv/releases/download/$UV/$file
  curl -fsSL --retry 3 -o "$work/$file" "$url"
  # Written into this repository: a file exchanged later on GitHub is noticed.
  (cd "$work" && grep " $file\$" "$OLDPWD/packaging/uv.sha256" | $sha256 -c -)
  mkdir "$work/$target"
  case $file in
    *.zip)
      7z x -bso0 -o"$work/$target" "$work/$file"
      found+=("$work/$target/uv.exe")
      ;;
    *)
      tar -xzf "$work/$file" -C "$work/$target" --strip-components 1
      found+=("$work/$target/uv")
      ;;
  esac
done
if [ ${#found[@]} -gt 1 ]; then
  lipo -create "${found[@]}" -output "$programs/uv"
else
  cp "${found[0]}" "$programs/"
fi
cp packaging/README.md "$backend/../THIRD-PARTY.md"
cp crates/app/assets/lucide/LICENSE "$backend/../lucide-LICENSE"
