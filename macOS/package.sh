#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=12.0
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
version=$(plutil -extract CFBundleShortVersionString raw Info.plist)
dest="$PWD/releases"
mkdir -p "$dest"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bundle="$work/payload/MatterFlow.app"
mkdir -p "$bundle/Contents/"{MacOS,Resources}
if [[ ${1:-} != --package-only ]]; then
 for arch in aarch64 x86_64; do
   cargo build --locked --release --manifest-path Cargo.toml --target "$arch-apple-darwin"
 done
fi
bin="$bundle/Contents/MacOS/MatterFlow"
lipo -create target/{aarch64,x86_64}-apple-darwin/release/matterflow -output "$bin.new"
lipo "$bin.new" -verify_arch arm64 x86_64
mv "$bin.new" "$bin"
cp Info.plist "$bundle/Contents/"
cp MatterFlow.wav ../LICENSE assets/names/NAMES-LICENSE.txt "$bundle/Contents/Resources/"
cp assets/spell/{COPYING.MPL,FREQUENCY.txt,README_en_US.txt,README_ru_RU.txt,MODIFICATIONS.md} "$bundle/Contents/Resources/"
icons="$work/MatterFlow.iconset"
mkdir -p "$icons"
rustc -O icon.rs -o "$work/mark"
clang -fobjc-arc -framework Cocoa icon.m -o "$work/png"
"$work/mark" | "$work/png" "$work/icon.png"
for n in 16 32 128 256 512; do
 sips -z "$n" "$n" "$work/icon.png" --out "$icons/icon_${n}x$n.png" >/dev/null
 sips -z "$((n*2))" "$((n*2))" "$work/icon.png" --out "$icons/icon_${n}x$n@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$bundle/Contents/Resources/MatterFlow.icns"
cp assets/update.pub "$bundle/Contents/Resources/"
for slice in arm64 x86_64; do
 swiftc -O -target "$slice-apple-macos12.0" tools/Updater.swift -o "$work/helper-$slice"
done
helper="$bundle/Contents/MacOS/MFUpdate"
lipo -create "$work/helper-arm64" "$work/helper-x86_64" -output "$helper"
codesign --force --sign "${SIGN_IDENTITY:--}" "$helper"
codesign --force --sign "${SIGN_IDENTITY:--}" "$bundle"
codesign --verify --strict --all-architectures "$bundle"
pkg="MatterFlow-$version-universal.pkg"
mkdir -p "$work/components" "$work/resources"
cp -R installer/*.lproj "$work/resources/"
sed "s/@VERSION@/$version/g" installer/Distribution.xml > "$work/Distribution"
pkgbuild --analyze --root "$work/payload" "$work/component.plist"
plutil -replace 0.BundleIsRelocatable -bool NO "$work/component.plist"
plutil -replace 0.BundleIsVersionChecked -bool YES "$work/component.plist"
plutil -replace 0.BundleOverwriteAction -string upgrade "$work/component.plist"
pkgbuild --root "$work/payload" --component-plist "$work/component.plist" \
  --identifier io.matterflow.desktop.pkg --version "$version" --install-location /Applications \
  --ownership recommended "$work/components/MatterFlowCore.pkg"
productbuild --distribution "$work/Distribution" --resources "$work/resources" \
  --package-path "$work/components" "$work/$pkg"
pkgutil --expand-full "$work/$pkg" "$work/verify"
installed="$work/verify/MatterFlowCore.pkg/Payload/MatterFlow.app"
codesign --verify --strict --deep --all-architectures "$installed"
for exe in MatterFlow MFUpdate; do
  cmp "$bundle/Contents/MacOS/$exe" "$installed/Contents/MacOS/$exe"
done
# Catch thin binaries even when nested in a future plug-in or framework.
while IFS= read -r -d '' binary; do
  if [[ $(file -b "$binary") == *Mach-O* ]]; then
    lipo "$binary" -verify_arch arm64 x86_64
  fi
done < <(find "$installed" -type f -print0)
python3 tools/sbom.py > "$work/SBOM.json"
(cd "$work"; shasum -a 256 "$pkg" SBOM.json > SHA256SUMS.txt)
cp "$work/$pkg" "$work/SBOM.json" "$work/SHA256SUMS.txt" "$dest/"
(cd "$dest"; shasum -a 256 -c SHA256SUMS.txt)
./tools/bundle.sh
if [[ -e "$dest/MatterFlow.app" ]]; then
 mv "$dest/MatterFlow.app" "$work/previous.app"
fi
ditto "$bundle" "$dest/MatterFlow.app"
codesign --verify --strict --deep --all-architectures "$dest/MatterFlow.app"
