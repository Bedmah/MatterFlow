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
cd "$work"
python3 - "$dest" "$name" "$version" <<'PYZIP'
from pathlib import Path
import sys
import zipfile

dest, name, version = sys.argv[1:]
guide = Path(dest).parent / "installer" / "START-HERE.txt"
with zipfile.ZipFile(name + ".zip", "w") as archive:
    archive.writestr(name + "/Как установить.txt", guide.read_text(encoding="utf-8").replace("@VERSION@", version))
    archive.write(Path(dest) / (name + ".pkg"), name + "/" + name + ".pkg")
PYZIP
unzip -tq "$name.zip"
shasum -a 256 "$name.zip" > "$name.zip.sha256"
cp "$name.zip" "$name.zip.sha256" "$dest/"
