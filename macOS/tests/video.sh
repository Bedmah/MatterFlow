#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=12.0
export MF_VIDEO_QA
MF_VIDEO_QA=$(mktemp -d)
trap 'rm -rf "$MF_VIDEO_QA"' EXIT
"${FFMPEG:-ffmpeg}" -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=25 \
    -t 23 -c:v libx264 -b:v 6M -preset ultrafast "$MF_VIDEO_QA/tail.mp4"
"${FFMPEG:-ffmpeg}" -loglevel error -i "$MF_VIDEO_QA/tail.mp4" -c copy \
    -movflags +faststart "$MF_VIDEO_QA/front.mp4"
cargo run --locked --release --features mac-media-check --target "$(rustc -vV | sed -n 's/^host: //p')"
