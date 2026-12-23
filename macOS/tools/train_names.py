"""Offline compiler. See assets/names/README.md for sources and reproduction."""
from pathlib import Path
import math, re, sys, hashlib, collections
words, given, holdout = map(Path, sys.argv[1:])
out = Path(__file__).resolve().parents[1] / "assets/names"
letters = "абвгдежзийклмнопрстуфхцчшщъыьэюя"
latin = dict(zip(letters, "a b v g d e zh z i y k l m n o p r s t u f kh ts ch sh shch - y - e yu ya".split()))
latin.update({"ь":"", "ъ":"", "ё":"e"})

def key(s, passport=False):
    table = {**latin,"й":"i","ю":"iu","я":"ia"} if passport else latin
    return "".join(table[c] for c in s.lower())

def save(name, lines):
    (out / name).write_text("".join(s+"\n" for s in sorted(lines)), encoding="utf8")

names = set()
for filename in ("man.txt","woman.txt"):
    for name in (given / filename).read_text(encoding="utf8").splitlines():
        if re.fullmatch("[А-ЯЁ][а-яё]{2,18}", name):
            names.add(name)
save("given.txt",names)

# Source includes inflections. Select productive nominative endings only.
raw = (words / "russian_surnames.txt").read_text(encoding="cp1251").splitlines()
pool = {s for s in raw if re.fullmatch(r"[А-ЯЁ][а-яё]{1,23}(?:ов|ев|ёв|ин|ын|ский|цкий|енко|ко|ич|ук|юк|ян|янц|швили|дзе|ых|их|ец|чук|ашвили|оглы|янский)",s)}
# Group identical romanizations, including soft-sign variants, in the same split.
test = {s for s in pool if int(hashlib.sha256(key(s).encode()).hexdigest()[:8],16)%20 == 0}
train = pool-test
holdout.write_text("".join(f"{key(s)}\t{key(s,True)}\t{s}\n" for s in sorted(test)), encoding="utf8")
# Count character trigrams with boundary 0. Store negative log costs at 1/16 nat.
counts=collections.Counter()
for s in sorted(train):
    seq=[0,0]+[letters.index(c)+1 for c in s.lower().replace("ё","е")]+[0]
    counts.update(zip(seq,seq[1:],seq[2:]))
n=len(letters)+1
cost=bytearray()
for a in range(n):
    for b in range(n):
        row=[counts[a,b,c]+0.12 for c in range(n)]
        total=sum(row)
        cost.extend(min(255,round(-16*math.log(v/total))) for v in row)
(out/"trigrams.bin").write_bytes(cost)
# Ambiguous keys are left to the decoder rather than picked by file order.
groups=collections.defaultdict(set)
for s in train:
    for passport in (False, True):
        groups[key(s,passport)].add(s)
entries=[f"{k} {next(iter(v))}" for k,v in groups.items() if k and len(v)==1]
save("family.txt",entries)
print(len(names),"given,",len(train),"training surnames,",len(test),"held out,",len(entries),"keys,",n)
