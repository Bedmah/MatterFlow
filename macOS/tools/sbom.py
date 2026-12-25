"""Generate a CycloneDX 1.6 inventory from both target graphs without local paths."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

components = {}
checksums = {}
for part in Path("Cargo.lock").read_text().split("[[package]]")[1:]:
    fields = dict(line.split(" = ", 1) for line in part.splitlines()
                  if line.startswith(("name =", "version =", "checksum =")))
    if "checksum" in fields:
        name, version, checksum = (json.loads(fields[k]) for k in ("name", "version", "checksum"))
        checksums[(name, version)] = checksum

for arch in ("aarch64", "x86_64"):
    graph = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", arch + "-apple-darwin",
    ]))
    root = graph["resolve"]["root"]
    for p in graph["packages"]:
        name, version = p["name"], p["version"]
        if p["id"] == root:
            app_version = version
            continue
        key = "pkg:cargo/" + name + "@" + version
        c = dict(type="library", name=name, version=version, purl=key,
                 hashes=[{"alg":"SHA-256","content":checksums[name,version]}])
        if p["license"]:
            c["licenses"] = [{"license":{"name":p["license"]}}]
        components[key] = c

for name, version, license_name in [
    ("Hunspell (modified)", "1.7.3", "MPL-1.1"),
    ("FrequencyWords RU + EN", "2018", "CC-BY-SA-4.0"),
    ("Russian given names", "4ac756f", "MIT"),
    ("Russian surnames", "d68c007", "MIT"),
    ("Translit names", "1073730", "MIT"),
    ("Wikidict RU", "4d88a4a", "CC0-1.0"),
]:
    components[name] = dict(type="library",name=name,version=version,
                            licenses=[{"license":{"id":license_name}}])
for f in sorted(Path("assets/spell").glob("*.*")) + sorted(Path("assets/names").glob("*")) + [
    *sorted(Path("assets").glob("russian-trusted-*.der")), Path("private/yadro.a8"), Path("assets/update.pub"), Path("tools/Updater.swift")
]:
    if f.is_file() and f.suffix in {".pub",".swift",".aff",".dic",".a8",".der",".tsv",".bin",".txt"} and not f.name.startswith(("README","NAMES-LICENSE","FREQUENCY")):
        components[str(f)] = dict(type="file",name=f.name,
            hashes=[{"alg":"SHA-256","content":hashlib.sha256(f.read_bytes()).hexdigest()}])
app=dict(type="application", name="MatterFlow", version=app_version,
         licenses=[{"license":{"id":"MIT"}}],
         description="macOS Universal 2 (arm64, x86_64). Includes build dependencies.")
json.dump(dict(bomFormat="CycloneDX",specVersion="1.6",version=1,
               metadata=dict(component=app),components=[components[k] for k in sorted(components)]),
          sys.stdout,indent=2,ensure_ascii=False)
print()
