#!/bin/bash
# Optional local artwork from the published Android package. Never commit it.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p private
work=$(mktemp -d private/tmp.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl --fail --location --proto '=https' --proto-redir '=https' --silent --show-error \
  https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.2/MatterFlow-0.0.2.apk -o app.apk
echo 'b96b748d0ab3d8cf2035ebf8b6855ccbe4f64c0cc3f4510504bb6e366a30f272  app.apk' | shasum -a 256 -c -
unzip -p app.apk assets/yadro.a8 > yadro.a8
echo '97835ff5707198bacf04493692c65c3482e5355d8e88f4bca678f812939f9d0d  yadro.a8' | shasum -a 256 -c -
ln yadro.a8 ../yadro.a8
