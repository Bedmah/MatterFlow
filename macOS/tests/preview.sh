#!/bin/bash
# Keep the main queue available to AVPlayer while the Rust harness exercises the preview UI.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=12.0
lab=$(mktemp -d)
trap 'rm -rf "$lab"' EXIT
export MF_VIDEO_QA="$lab" MF_SHOT_DIR="$lab"
"${FFMPEG:-ffmpeg}" -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=25 \
  -t 8 -c:v libx264 -preset ultrafast -movflags +faststart "$lab/poster4k.mp4"
test "$(stat -f %z "$lab/poster4k.mp4")" -gt 2097152
cat > "$lab/runner.m" <<'OBJC'
#import <Foundation/Foundation.h>
extern int main(int, char**);
int mf_test_main(int argc, char **argv) {
    @autoreleasepool {
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            exit(main(argc, argv));
        });
        CFRunLoopRun();
    }
    return 1;
}
OBJC
clang -c -fobjc-arc "$lab/runner.m" -o "$lab/runner.o"
cargo rustc --locked --target "$(rustc -vV | sed -n 's/^host: //p')" \
  --profile test --bin matterflow --message-format json-render-diagnostics \
  -- -C link-arg="$lab/runner.o" -C link-arg=-Wl,-e,_mf_test_main > "$lab/build.jsonl"
exe=$(python3 - "$lab/build.jsonl" <<'PY'
import json, sys
with open(sys.argv[1]) as log:
    [binary] = [row['executable'] for row in map(json.loads, log)
                if row.get('executable') and row['target']['name'] == 'matterflow']
print(binary)
PY
)
"$exe" --ignored --exact ui::services::connections_qa::split_tests::media26_preview_playback
test -s "$lab/media-video.png"
"$exe" --ignored --exact ui::services::connections_qa::cover22_card
test -s "$lab/cover22.png"
