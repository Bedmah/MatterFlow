#!/bin/bash
# Test only. The updater, signing key, launch target and configuration are isolated.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
lab=$(mktemp -d)
trap 'rm -rf "$lab"' EXIT
id="local.matterflow.qa.$RANDOM"
sed "s/io.matterflow.desktop/$id/g" tools/Updater.swift >"$lab/helper.swift"
sed "s/io.matterflow.desktop/$id/g" tools/sign.swift >"$lab/sign.swift"
swift "$lab/sign.swift" init "$lab/key" "$lab/pub"
swiftc -target "$(uname -m)-apple-macos12.0" -O "$lab/helper.swift" -o "$lab/helper"
cat >"$lab/app.m" <<'C'
#import <Cocoa/Cocoa.h>
#include <stdio.h>
#include <unistd.h>
#include <string.h>
int main(int argc,char **argv){
  if(argc!=3 || strcmp(argv[1],"--updated") || strlen(argv[2])!=36) return 4;
  [NSApplication sharedApplication];
  [NSApp finishLaunching];
  FILE *config=fopen(PROFILE,"r");
  if(!config || fgetc(config)!='K')return 2;
  FILE *out=fopen(RESULT,"w");
  if(!out)return 3;
  fputs(VERSION,out);
  fclose(out);
  char path[2048];
  snprintf(path,sizeof(path),"%s/.MatterFlow-%s/ready",ROOT,argv[2]);
  FILE *receipt=fopen(path,"wx");
  if(!receipt)return 5;
  fprintf(receipt,"%d %s",getpid(),VERSION);
  fclose(receipt);
  [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:3]];
}
C
echo Keep > "$lab/profile"
mkdir -p "$lab/download" "$lab/new"
for v in 0.0.4 0.0.5;do
  root="$lab"
  if [[ "$v" == 0.0.5 ]];then root="$lab/new";fi
  a="$root/MatterFlow.app"; c="$a/Contents"
  mkdir -p "$c/MacOS" "$c/Resources"
  cp Info.plist "$c/Info.plist"
  plutil -replace CFBundleIdentifier -string "$id" "$c/Info.plist"
  plutil -replace CFBundleShortVersionString -string "$v" "$c/Info.plist"
  plutil -remove CFBundleURLTypes "$c/Info.plist"
  plutil -insert LSUIElement -bool YES "$c/Info.plist"
  cp "$lab/pub" "$c/Resources/update.pub"
  cp "$lab/helper" "$c/MacOS/MFUpdate"
  clang -framework Cocoa -mmacosx-version-min=12.0 -arch arm64 -arch x86_64 "$lab/app.m" -DROOT="\"$lab\"" -DPROFILE="\"$lab/profile\"" -DRESULT="\"$lab/restarted\"" -DVERSION="\"$v\"" -o "$c/MacOS/MatterFlow"
  codesign --force --sign - "$c/MacOS/MFUpdate"
  codesign --force --sign - "$a"
done
ditto -c -k --keepParent "$lab/new/MatterFlow.app" "$lab/download/update.zip"
swift "$lab/sign.swift" sign "$lab/key" "$lab/pub" "$lab/download/update.zip" 0.0.5
mv "$lab/download/update.zip.sig" "$lab/download/update.sig"
# Serve only the fixture payload on loopback. Nothing under the signing directory is served.
python3 - "$lab" <<'PYHTTP'
from http.server import BaseHTTPRequestHandler,HTTPServer
import sys,threading,urllib.request
from pathlib import Path
root=Path(sys.argv[1])
class Local(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in ('/update.zip','/update.sig'):
            self.send_error(404)
            return
        data=(root/'download'/self.path[1:]).read_bytes()
        self.send_response(200)
        self.send_header('Content-Length',str(len(data)))
        self.end_headers()
        self.wfile.write(data)
with HTTPServer(('127.0.0.1',0),Local) as server:
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        for name in ['update.zip','update.sig']:
            with urllib.request.build_opener(urllib.request.ProxyHandler({})).open('http://127.0.0.1:%d/%s'%(server.server_port,name),timeout=10) as r:
                (root/'download'/name).write_bytes(r.read())
    finally:
        server.shutdown()
PYHTTP
helper="$lab/MatterFlow.app/Contents/MacOS/MFUpdate"
"$helper" verify "$lab/download" 0.0.5
if "$helper" verify "$lab/download" 0.0.4;then exit 2;fi
chmod 500 "$lab"
result=0
"$helper" verify "$lab/download" 0.0.5 || result=$?
chmod 700 "$lab"
test "$result" = 5
cp "$lab/download/update.zip" "$lab/good"
printf 'broken' >>"$lab/download/update.zip"
if "$helper" verify "$lab/download" 0.0.5;then exit 3;fi
cp "$lab/good" "$lab/download/update.zip"
cp "$lab/download/update.sig" "$lab/sig"
printf 'x' >>"$lab/download/update.sig"
if "$helper" verify "$lab/download" 0.0.5;then exit 4;fi
cp "$lab/sig" "$lab/download/update.sig"
echo 'Signature, damage and downgrade checks OK'
python3 - "$helper" "$lab/download" <<'PY'
import subprocess,sys
child=subprocess.Popen([sys.argv[1],"install",sys.argv[2],"0.0.5"],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
assert child.stdout.readline()==b"READY\n"
child.stdin.write(b"COMMIT\n")
child.stdin.close()
PY
for i in {1..70}; do [[ -f "$lab/restarted" ]] && break; sleep 0.25; done
sleep 3
test "$(cat "$lab/restarted")" = 0.0.5
test "$(plutil -extract CFBundleShortVersionString raw "$lab/MatterFlow.app/Contents/Info.plist")" = 0.0.5
test -z "$(find "$lab" -maxdepth 1 -name '.MatterFlow-*' -print)"
echo "Swap, launch, confirmation, cleanup, retained profile OK"
