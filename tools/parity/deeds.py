#!/usr/bin/env python3
"""What a data pack's advancements hear of whatever players do, on vanilla and on Flint.

    deeds.py pack <vanilla world> <flint world> [SHARE] [SEED]
    deeds.py compare <vanilla world> <flint world> [second vanilla world]    (after `save-all flush` on all)

`triggers.py` makes one thing after another happen and looks at which criteria were met. Here any other tool
plays (use_fuzz.py, fight_fuzz.py, work_fuzz.py...): `pack` puts an advancement for every criterion of
`triggers.py` (or a SHARE of them, as 0.2) into both worlds, whose reward writes its name and the player into a
storage and takes the advancement away again; DEEDS="trigger trigger" takes those alone. `compare` then counts how
often each said it. What the other tool plays again, because it differed, counts twice, and so does what rolls dice.
(Tools that make their own worlds, such as herd_fuzz.py, take the pack with PACKS=<world>/datapacks/deeds.)
WHERE="trigger trigger" shows where in turn the logs of each player differ.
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
        for d, name, text in (("function", "load.mcfunction", "scoreboard objectives add deeds dummy\n"), ("tags/function", "load.json", '{"values": ["d:load"]}')):
            root = os.path.join(world, "datapacks", "deeds", "data", "d" if d == "function" else "minecraft", d)
            os.makedirs(root, exist_ok=True)
            open(os.path.join(root, name), "w").write(text)
    for t in os.environ.get("DEEDS", "").split() or sorted({*FIELDS, *PLAIN} - SILENT):
        for n, (name, c) in enumerate(criteria(t)):
            # (Light is worked out at another moment.)
            if name.endswith((": bright", ": sees the sky")) or n and r.random() >= share:
                continue
            made += 1
            adv = json.dumps({"criteria": {"c": {"trigger": t, "conditions": c}}, "rewards": {"function": f"d:{t}/{n}"}})
            # (Who it was: the first part of the UUID, which is the same on both servers.)
            said = (f'data modify storage deeds:d said append value {{t:"{t}: {name}"}}\n'
                    "execute unless score @s deeds = @s deeds store result score @s deeds run data get entity @s UUID[0]\n"
                    "execute store result storage deeds:d said[-1].p int 1 run scoreboard players get @s deeds\n") + (f"advancement revoke @s only d:{t}/{n}\n" if t not in ONCE else "")
            for world in worlds:
                root = os.path.join(world, "datapacks", "deeds", "data", "d")
                open(os.path.join(root, "advancement", t, f"{n}.json"), "w").write(adv)
                open(os.path.join(root, "function", t, f"{n}.mcfunction"), "w").write(said)
    print(made, "advancements")


def heard(world):
    """(player, trigger, what was met), one after another."""
    d = gzip.decompress(open(os.path.join(world, "data", "deeds", "command_storage.dat"), "rb").read())
    head = b"\x09\x00\x04said\x0a"
    if head not in d: return []
    i, out = d.index(head) + len(head) + 4, []
    for _ in range(int.from_bytes(d[i - 4:i])):
        who = text = None
        while d[i]:
            kind, i = d[i], i + 4  # (Its name has one letter.)
            if kind == 3:
                who, i = int.from_bytes(d[i:i + 4]), i + 4
            else:
                n = int.from_bytes(d[i:i + 2])
                text, i = d[i + 2:i + 2 + n].decode(), i + 2 + n
        i += 1
        out.append((who or 0, *text.split(": ", 1)))
    return out


def compare(worlds, twin=None):
    v, f = (collections.Counter(h[1:] for h in heard(w)) for w in worlds)
    w = collections.Counter(h[1:] for h in heard(twin)) if twin else v
    print(sum(v.values()), "deeds on vanilla,", *([sum(w.values()), "on a second vanilla,"] if twin else []), sum(f.values()), "on Flint")
    by = collections.defaultdict(list)
    for k in v.keys() | f.keys() | w.keys():
        by[k[0]].append((k[1], v[k], w[k], f[k]))
    long = int(os.environ.get("LONG", 8))
    for t, l in sorted(by.items()):
        a, a2, b = next((x[1:] for x in l if x[0] == "always"), tuple(max(x[i] for x in l) for i in (1, 2, 3)))
        print(f"{t}: {a} {f'({a2} on the second) ' if twin else ''}and {b}; {len(l)} criteria met")
        # (How often depends on how long something lasted; what share of them met it does not.)
        far = lambda x, y, a: abs(x / max(a, 1) - y / max(b, 1)) > 0.02 + 1.5 / max(min(a, b), 1)
        for what, some in (("only on vanilla", [(n, x) for n, x, z, y in l if x and z and not y]), ("only on Flint", [(n, y) for n, x, z, y in l if not x and not z]),
                           ("not as often", [(n, x, y) for n, x, z, y in l if x and z and y and far(x, y, a) and far(z, y, a2)])):
            if some: print(f"    {what}: " + ", ".join(f"{x[0]} ({' and '.join(map(str, x[1:]))})" for x in some[:long]) + (f" and {len(some) - long} more" if len(some) > long else ""))


def where(worlds, trigger):
    """One deed after another of one trigger, player by player: what stands in one log only, by what was met."""
    said = []
    for w in worlds:
        of, last = collections.defaultdict(list), None
        for who, t, name in heard(w):
            if t == trigger:
                if last != (who, t) or name in of[who][-1]: of[who].append([])
                of[who][-1].append(name)
            last = (who, t)
        said.append({who: [tuple(sorted(d)) for d in deeds] for who, deeds in of.items()})
    for who in sorted(said[0].keys() | said[1].keys()):
        both = [s.get(who, []) for s in said]
        for op, a, b, c, d in difflib.SequenceMatcher(None, *both, autojunk=False).get_opcodes():
            if op != "equal":
                v, f = ({x for deed in l for x in deed} for l in (both[0][a:b], both[1][c:d]))
                print(f"  {trigger} of {who:08x}: {a}-{b} of {len(both[0])} on vanilla, {c}-{d} of {len(both[1])} on Flint: only vanilla {sorted(v - f)} only Flint {sorted(f - v)}")


if __name__ == "__main__":
    if sys.argv[1] == "pack":
        pack(sys.argv[2:4], *(float(sys.argv[4]) if len(sys.argv) > 4 else 1.0, sys.argv[5] if len(sys.argv) > 5 else "0"))
    else:
        compare(sys.argv[2:4], *sys.argv[4:5])
        for t in os.environ.get("WHERE", "").split():
            where(sys.argv[2:4], t)
