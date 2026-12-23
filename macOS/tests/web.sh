#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Reuse the production listener, including its origin check. No real website is contacted.
python3 - "$work/listener.js" <<'PY'
from pathlib import Path
import sys
rust = Path("src/ui/mac/express.rs").read_text()
js = rust.split('let js = r#"')[1].split('"#;')[0]
Path(sys.argv[1]).write_text(js.replace("ORIGIN", '"https://local.invalid"'))
PY
clang -Wno-deprecated-declarations -I. -fobjc-arc -framework Cocoa -framework AVFoundation \
  -framework WebKit -framework ServiceManagement -framework UserNotifications \
  -framework CoreImage -framework CoreVideo -framework CoreMedia \
  -framework UniformTypeIdentifiers tests/web.m -o "$work/check"
"$work/check" "$work/listener.js"
