#!/usr/bin/env python3
"""What a data pack's advancements hear of whatever players do, on vanilla and on Flint.

    deeds.py pack <vanilla world> <flint world> [SHARE] [SEED]
    deeds.py compare <vanilla world> <flint world>          (after `save-all flush` on both)

`triggers.py` makes one thing after another happen and looks at which criteria were met. Here any other tool
plays (use_fuzz.py, fight_fuzz.py, work_fuzz.py...): `pack` puts an advancement for every criterion of
`triggers.py` (or a SHARE of them, as 0.2) into both worlds, whose reward writes its name into a storage and
takes the advancement away again; DEEDS="trigger trigger" takes those alone. `compare` then counts who said what how often. What the other tool plays again, because
it differed, counts twice, and so does what rolls dice. WHERE="trigger trigger" shows where in turn the logs differ.
"""
import collections
import difflib
import gzip
import json
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from triggers import FIELDS, PLAIN, criteria  # noqa: E402

# (These say something all the time, or what depends on the moment.)
SILENT = {"location", "avoid_vibration", "tick"}
# (These come in every tick while something lasts: whether they came at all is what counts.)
ONCE = {"enter_block", "using_item", "levitation", "slide_down_block", "ride_entity_in_lava"}


def pack(worlds, share, seed):
    r = random.Random(seed)
    made = 0
    for world in worlds:
        os.makedirs(os.path.join(world, "datapacks", "deeds"), exist_ok=True)
        json.dump({"pack": {"description": "deeds", "min_format": 129, "max_format": 129}}, open(os.path.join(world, "datapacks", "deeds", "pack.mcmeta"), "w"))
        for d in ("advancement", "function"):
            for t in list(FIELDS) + PLAIN:
                os.makedirs(os.path.join(world, "datapacks", "deeds", "data", "d", d, t), exist_ok=True)
    for t in os.environ.get("DEEDS", "").split() or sorted({*FIELDS, *PLAIN} - SILENT):
        for n, (name, c) in enumerate(criteria(t)):
            # (Light is worked out at another moment.)
            if name.endswith((": bright", ": sees the sky")) or n and r.random() >= share:
                continue
            made += 1
            adv = json.dumps({"criteria": {"c": {"trigger": t, "conditions": c}}, "rewards": {"function": f"d:{t}/{n}"}})
            said = f'data modify storage deeds:d said append value "{t}: {name}"\n' + (f"advancement revoke @s only d:{t}/{n}\n" if t not in ONCE else "")
            for world in worlds:
                root = os.path.join(world, "datapacks", "deeds", "data", "d")
                open(os.path.join(root, "advancement", t, f"{n}.json"), "w").write(adv)
                open(os.path.join(root, "function", t, f"{n}.mcfunction"), "w").write(said)
    print(made, "advancements")


def heard(world):
    d = gzip.decompress(open(os.path.join(world, "data", "deeds", "command_storage.dat"), "rb").read())
    head = b"\x09\x00\x04said\x08"
    if head not in d: return []
    i, out = d.index(head) + len(head), []
    n = int.from_bytes(d[i:i + 4])
    i += 4
    for _ in range(n):
        k = int.from_bytes(d[i:i + 2])
        out.append(tuple(d[i + 2:i + 2 + k].decode().split(": ", 1)))
        i += 2 + k
    return out


def compare(worlds):
    v, f = (collections.Counter(heard(w)) for w in worlds)
    print(sum(v.values()), "deeds on vanilla,", sum(f.values()), "on Flint")
    by = collections.defaultdict(list)
    for k in v.keys() | f.keys():
        by[k[0]].append((k[1], v[k], f[k]))
    long = int(os.environ.get("LONG", 8))
    for t, l in sorted(by.items()):
        a, b = next(((a, b) for n, a, b in l if n == "always"), (max(x[1] for x in l), max(x[2] for x in l)))
        print(f"{t}: {a} and {b}; {len(l)} criteria met")
        # (How often depends on how long something lasted; what share of them met it does not.)
        for what, some in (("only on vanilla", [(n, x) for n, x, y in l if not y]), ("only on Flint", [(n, y) for n, x, y in l if not x]),
                           ("not as often", [(n, x, y) for n, x, y in l if x and y and abs(x / max(a, 1) - y / max(b, 1)) > 0.02 + 1.5 / min(a, b)])):
            if some: print(f"    {what}: " + ", ".join(f"{x[0]} ({' and '.join(map(str, x[1:]))})" for x in some[:long]) + (f" and {len(some) - long} more" if len(some) > long else ""))


def where(worlds, trigger):
    """One deed after another of one trigger: what stands in one log only, by what was met."""
    said = []
    for w in worlds:
        deeds, last = [], None
        for t, name in heard(w):
            if t == trigger:
                if last != t or name in deeds[-1]: deeds.append([])
                deeds[-1].append(name)
            last = t
        said.append([tuple(sorted(d)) for d in deeds])
    for op, a, b, c, d in difflib.SequenceMatcher(None, *said, autojunk=False).get_opcodes():
        if op != "equal":
            v, f = ({x for deed in l for x in deed} for l in (said[0][a:b], said[1][c:d]))
            print(f"  deeds {a}-{b} on vanilla, {c}-{d} on Flint: only vanilla {sorted(v - f)} only Flint {sorted(f - v)}")


if __name__ == "__main__":
    if sys.argv[1] == "pack":
        pack(sys.argv[2:4], *(float(sys.argv[4]) if len(sys.argv) > 4 else 1.0, sys.argv[5] if len(sys.argv) > 5 else "0"))
    else:
        compare(sys.argv[2:4])
        for t in os.environ.get("WHERE", "").split():
            where(sys.argv[2:4], t)
