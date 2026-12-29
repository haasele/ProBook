#!/usr/bin/env bash
# Tries out an installed ProBook: smoke.sh PROGRAM
# Covers finding the backend, uv, downloading Python, the syntax trees and running code.
set -euo pipefail
probook=$1
work=$(mktemp -d)
cd "$work"
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
mkdir shop && cd shop
printf 'def total(x):\n    return x\n' > cart.py
"$probook" init
"$probook" write Cart $'# Cart\n\n![[shop:cart.py::total]]'
"$probook" check
printf 'a → b' | "$probook" append Cart
"$probook" read Cart > note.txt
grep -q "a → b" note.txt
printf 'def total(x):\n    return -x\n' > cart.py
if "$probook" check > out.txt; then echo "a change was not noticed" && exit 1; fi
grep -q "changed: the code differs" out.txt
echo "ProBook works"
