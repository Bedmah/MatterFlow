#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
key="${MF_SIGNING_KEY:-$HOME/.config/MatterFlow-signing/mac.ed25519}"
if [[ ${1:-} == --init ]]; then
  mkdir -p "$(dirname "$key")"
  exec swift tools/sign.swift init "$key" assets/update.pub
fi
version=$(plutil -extract CFBundleShortVersionString raw Info.plist)
archive="releases/MatterFlow-$version-macos-update.zip"
if [[ ${1:-} == --verify ]]; then
  swift tools/sign.swift verify - assets/update.pub "$archive" "$version"
  exec swift tools/sign.swift verify - assets/update.pub "releases/MatterFlow-$version-universal.pkg" "$version"
fi
[[ $# == 0 ]]
app=releases/MatterFlow.app
[[ $(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist") == "$version" ]]
cmp assets/update.pub "$app/Contents/Resources/update.pub"
codesign --verify --deep --strict --all-architectures "$app"
ditto -c -k --keepParent "$app" "$archive"
swift tools/sign.swift sign "$key" assets/update.pub "$archive" "$version"
swift tools/sign.swift sign "$key" assets/update.pub "releases/MatterFlow-$version-universal.pkg" "$version"
(cd releases; shasum -a 256 MatterFlow-"$version"-universal.{pkg,pkg.sig,zip} MatterFlow-"$version"-macos-update.zip{,.sig} SBOM.json > SHA256SUMS.txt)
