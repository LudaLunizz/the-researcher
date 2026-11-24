#!/bin/bash
# SPDX-License-Identifier: MIT
# Sign a finished release: check every file against SHA256SUMS.txt, sign SHA256SUMS.txt with the
# maintainer's minisign key (password-protected, kept on the maintainer's machine only, never in
# GitHub), check the signature against minisign.pub in this repo, and upload
# SHA256SUMS.txt.minisig to the release.
#
#   tools/sign-release.sh v0.7.6
#
# Run it after the release workflow has finished (the Windows job adds its line to
# SHA256SUMS.txt last). RESEARCHER_SIGNING_KEY overrides the key path.
set -euo pipefail
tag=${1:?usage: tools/sign-release.sh vX.Y.Z}
repo=LudaLunizz/the-researcher
key=${RESEARCHER_SIGNING_KEY:-$HOME/.config/researcher-release/minisign.key}
pub="$(cd "$(dirname "$0")/.." && pwd)/minisign.pub"
command -v minisign >/dev/null || { echo "minisign is not installed"; exit 1; }
[ -f "$key" ] || { echo "no signing key at $key"; exit 1; }
[ -f "$pub" ] || { echo "no minisign.pub in the repo"; exit 1; }

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
gh release download "$tag" --repo "$repo" --dir "$dir" --pattern '*' --skip-existing
cd "$dir"
grep -q -- '-x86_64-linux$' SHA256SUMS.txt || { echo "SHA256SUMS.txt has no Linux line yet"; exit 1; }
grep -q -- '-x86_64-windows.exe$' SHA256SUMS.txt || { echo "SHA256SUMS.txt has no Windows line yet: wait for the release workflow"; exit 1; }
sha256sum -c SHA256SUMS.txt
rm -f SHA256SUMS.txt.minisig
minisign -S -s "$key" -m SHA256SUMS.txt -t "The Researcher $tag: SHA256SUMS.txt"
minisign -V -p "$pub" -m SHA256SUMS.txt
gh release upload "$tag" SHA256SUMS.txt.minisig --repo "$repo" --clobber
echo "signed $tag: SHA256SUMS.txt.minisig uploaded"
