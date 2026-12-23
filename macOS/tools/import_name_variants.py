"""Generate offline aliases. No application profile or network access required."""
from pathlib import Path
from collections import defaultdict, Counter
import hashlib
import json
import re
import sys

wiki, repo, evaluation = map(Path, sys.argv[1:])
out = Path(__file__).resolve().parents[1] / "assets/names"
source = wiki.read_bytes()
assert hashlib.sha1(b"blob %d\0" % len(source) + source).hexdigest() == "d10a27a905829edfca2bbbfac8d5e74f90842581"
votes = defaultdict(Counter)
pairs = set()
# Extract only simple two-part names where the target explicitly marks
# family name first. No titles, occupations or other entity data are bundled.
for row in source.decode("utf8").splitlines():
    m = re.fullmatch(r"([A-Z][a-z]{2,24}) ([A-Z][a-z]{2,24})(?: \([^)]+\))?\t([А-ЯЁ][а-яё]{1,24}), ([А-ЯЁ][а-яё]{1,24})(?: [А-ЯЁ][а-яё]+)?", row)
    if m:
        first,last,family,given=m.groups()
        pairs.add((first,last,given,family))
test = []
for first,last,given,family in sorted(pairs):
    # Split by full Latin spelling, so duplicate people and ambiguous names
    # never contribute the same input to both sets.
    if hashlib.sha256(f"{first} {last}".encode()).digest()[0] < 51:
        test.append(f"{first}\t{last}\t{given}\t{family}\n")
        continue
    votes["g",first.lower()][given]+=1
    votes["f",last.lower()][family]+=1
evaluation.write_text("".join(test), encoding="utf8")
aliases={}
for key, counts in votes.items():
    value,n=counts.most_common(1)[0]
    if n>=2 and n/sum(counts.values())>=0.8:
        aliases[key]=value

# Only RU spellings, not name translations, nicknames or related names in
# another language. Require unambiguous single targets.
variants=defaultdict(set)
for path in sorted((repo / "data/names").glob("*.json")):
    for name in json.loads(path.read_text(encoding="utf8"))["names"]:
        targets=name["native"].get("ru",[])
        if name["kind"]=="family" and len(targets)==2 and targets[1]==targets[0]+"а":
            for spelling in name.get("latin",{}).get("ru",[]):
                if re.fullmatch("[a-z]{3,25}",spelling.lower()):
                    variants["f", spelling.lower()].add(targets[int(spelling.endswith("a"))])
        if name["kind"]!="given" or len(targets)!=1 or not re.fullmatch("[А-ЯЁ][а-яё]{2,24}",targets[0]):
            continue
        for spelling in name.get("latin",{}).get("ru",[]):
            if re.fullmatch("[a-z]{3,25}",spelling.lower()):
                variants["g",spelling.lower()].add(targets[0])
added=0
for key,targets in variants.items():
    if len(targets)==1 and key not in aliases:
        aliases[key]=next(iter(targets))
        added+=1
(out/"variants.tsv").write_text("".join(f"{role}{key}\t{value}\n" for (role,key),value in sorted(aliases.items())),encoding="utf8")
print("pairs",len(pairs),"test",len(test),"entries",len(aliases),"additional variants",added)
