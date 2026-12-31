"""Generate a CycloneDX 1.6 inventory from the Linux package's locked notices."""
import hashlib
import json
from pathlib import Path
import re
import sys

components = {}
checksums = {}
for part in Path("Cargo.lock").read_text().split("[[package]]")[1:]:
    fields = dict(line.split(" = ", 1) for line in part.splitlines()
                  if line.startswith(("name =", "version =", "checksum =")))
    if "checksum" in fields:
        name, version, checksum = (json.loads(fields[k]) for k in ("name", "version", "checksum"))
        checksums[(name, version)] = checksum

app_version = re.search(r'^version = "([^"]+)"', Path("Cargo.toml").read_text(), re.M)[1]
notices = Path(sys.argv[1]).read_text().partition("\n---\n")[0]
for line in notices.strip().splitlines():
    name, version, rest = line.split(" ", 2)
    license_name, url = rest.rsplit(" ", 1)
    if url != f"https://crates.io/crates/{name}/{version}":
        sys.exit(f"Unexpected crate record for {name}")
    key = f"pkg:cargo/{name}@{version}"
    component = dict(type="library", name=name, version=version, purl=key,
                     hashes=[{"alg": "SHA-256", "content": checksums[name, version]}])
    if license_name != "None":
        component["licenses"] = [{"license": {"name": license_name}}]
    components[key] = component
if not components:
    sys.exit("No locked crates in package notices")

for name, version, license_name in [
    ("Hunspell (modified)", "1.7.3", "MPL-1.1"),
    ("FrequencyWords RU + EN", "2018", "CC-BY-SA-4.0"),
    ("Russian given names", "4ac756f", "MIT"),
    ("Russian surnames", "d68c007", "MIT"),
    ("Translit names", "1073730", "MIT"),
    ("Wikidict RU", "4d88a4a", "CC0-1.0"),
    ("Lucide Static", "1.91.0", "ISC"),
]:
    components[name] = dict(type="library", name=name, version=version,
                            licenses=[{"license": {"id": license_name}}])
assets = Path("assets")
if not (assets / "icons.png").is_file() or not (assets / "russian-trusted-root.der").is_file():
    sys.exit("Missing Linux assets. Generate the SBOM from the complete Linux source tree.")
for f in sorted(assets.rglob("*")):
    if f.is_file() and f.suffix in {".aff", ".dic", ".der", ".tsv", ".bin", ".txt", ".png", ".svg"}:
        components[str(f)] = dict(type="file", name=str(f),
            hashes=[{"alg": "SHA-256", "content": hashlib.sha256(f.read_bytes()).hexdigest()}])
app = dict(type="application", name="MatterFlow", version=app_version,
           licenses=[{"license": {"id": "MIT"}}],
           description="Linux x86-64. Includes Rust build dependencies and bundled assets.")
json.dump(dict(bomFormat="CycloneDX", specVersion="1.6", version=1,
               metadata=dict(component=app), components=[components[k] for k in sorted(components)]),
          sys.stdout, indent=2, ensure_ascii=False)
print()
