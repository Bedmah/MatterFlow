#!/bin/bash
# Add a readable guide outside the installer, without modifying the PKG.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(plutil -extract CFBundleShortVersionString raw Info.plist)
name="MatterFlow-$version-universal"
dest="$PWD/releases"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$dest"; shasum -a 256 -c SHA256SUMS.txt)
mkdir "$work/$name"
cp "$dest/$name.pkg" "$work/$name/"
sed "s/@VERSION@/$version/g" installer/START-HERE.txt > "$work/$name/START-HERE.txt"
cd "$work"
zip -q -X -0 "$name.zip" "$name/START-HERE.txt" "$name/$name.pkg"
unzip -tq "$name.zip"
shasum -a 256 "$name.zip" > "$name.zip.sha256"
cp "$name.zip" "$name.zip.sha256" "$dest/"
