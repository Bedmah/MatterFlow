"""Generate notices from this Linux build's locked dependency graph."""
import json
from pathlib import Path
import re
import subprocess
import sys

metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1",
    "--filter-platform", "x86_64-unknown-linux-gnu"
]))
groups = {}
licenses = Path("../Docs/Windows/licenses")
for p in metadata["packages"]:
    if not p["source"]:
        continue
    root = Path(p["manifest_path"]).parent
    name = p["name"] + " " + p["version"]
    print(name, p["license"], "https://crates.io/crates/" + p["name"] + "/" + p["version"])
    files = [f for f in root.iterdir() if f.is_file() and re.search("licen[sc]e|copying|notice", f.name, re.I)]
    if not files and (root / ".cargo_vcs_info.json").exists():
        rev = json.loads((root / ".cargo_vcs_info.json").read_text())["git"]["sha1"]
        files.extend(licenses.glob(rev + "-*"))
        files.extend(Path("packaging/licenses").glob(rev + "-*"))
    if p["name"] == "epaint_default_fonts":
        files.extend(root.rglob("*.txt"))
    if not files:
        sys.exit("Missing license text for " + name)
    for f in sorted(files):
        groups.setdefault(f.read_text(errors="replace").strip(), []).append(name)
for text, names in groups.items():
    print("\n---\n", ", ".join(names), "\n", text)
print("MatterFlow is independent. Mattermost is a trademark of Mattermost, Inc. eXpress and its logo belong to their respective owner.")
print("Lucide Static 1.91.0", (licenses / "Lucide.txt").read_text())
print("Hunspell 1.7.3, modified source in Linux/assets/spell/hunspell. Dictionaries from LibreOffice.")
for name in ["COPYING.MPL", "README_ru_RU.txt", "README_en_US.txt", "FREQUENCY.txt", "MODIFICATIONS.md"]:
    print((Path("assets/spell") / name).read_text())
print(Path("assets/names/NAMES-LICENSE.txt").read_text())
