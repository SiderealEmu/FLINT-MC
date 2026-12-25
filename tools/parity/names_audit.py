#!/usr/bin/env python3
"""What Mojang's server code names and Flint's never does: sounds, particles, statistics, game
events, damage types, tags, environment attributes, item components and texts.

    names_audit.py <server jar> [--javap PATH] [--but <older jar>] [-k KIND]

The jar is the one the server unpacks (versions/<version>/server-<version>.jar). For every constant
of the classes in HOLDERS that code outside them uses, and every translation key that stands in the
code, it looks for the name in quotes in src/ (tests, made tables and the plain lists of names left
out). What it prints is a list to go through by hand, best after a new version: most of it is played
by the client alone (`animateTick`), put together from parts ("entity.{}.hurt") or read from data.
Give an older version's jar with --but to see only what is new.
"""

import argparse
import collections
import json
import os
import re
import struct
import subprocess
import zipfile

HOLDERS = {
    "sound": "net/minecraft/sounds/SoundEvents",
    "particle": "net/minecraft/core/particles/ParticleTypes",
    "event": "net/minecraft/world/level/gameevent/GameEvent",
    "stat": "net/minecraft/stats/Stats",
    "damage": "net/minecraft/world/damagesource/DamageTypes",
    "attribute": "net/minecraft/world/attribute/EnvironmentAttributes",
    "component": "net/minecraft/core/component/DataComponents",
    **{f"{k.lower()}_tag": f"net/minecraft/tags/{k}Tags" for k in ["Block", "Item", "EntityType", "DamageType", "Biome", "Fluid", "PoiType", "Structure", "GameEvent", "Enchantment"]},
}
SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../src")
# Files that only list names.
LISTS = {"sound": [], "particle": ["game/particle.rs"], "event": ["game/gameevent.rs"], "stat": ["game/stats.rs"], "attribute": ["game/envattr.rs"]}


def pool(d):
    """A class file's constant pool."""
    n, at, k = struct.unpack(">H", d[8:10])[0], 10, 1
    p = [None] * n
    while k < n:
        t = d[at]
        if t == 1:
            size = struct.unpack(">H", d[at + 1:at + 3])[0]
            p[k] = (1, d[at + 3:at + 3 + size].decode("utf8", "replace"))
            at += 3 + size
        elif t in (7, 8, 16, 19, 20):
            p[k] = (t, struct.unpack(">H", d[at + 1:at + 3])[0])
            at += 3
        elif t in (9, 10, 11, 12, 17, 18):
            p[k] = (t, *struct.unpack(">HH", d[at + 1:at + 5]))
            at += 5
        else:
            at += {3: 5, 4: 5, 5: 9, 6: 9, 15: 4}[t]
            k += t in (5, 6)
        k += 1
    return p


def used(jar):
    """(kind, constant) and ("text", key), each with the classes that use it."""
    kinds = {c: k for k, c in HOLDERS.items()}
    out = collections.defaultdict(set)
    with zipfile.ZipFile(jar) as z:
        lang = json.loads(z.read("assets/minecraft/lang/en_us.json"))
        for f in z.namelist():
            if not f.startswith("net/minecraft/") or not f.endswith(".class") or "/client/" in f or "/data/" in f or "/gametest/" in f:
                continue
            p, me = pool(z.read(f)), f[:-6]
            for e in p:
                if e and e[0] == 9:
                    c = p[p[e[1]][1]][1]
                    if c in kinds and c != me:
                        out[kinds[c], p[p[e[2]][1]][1]].add(me.rsplit("/", 1)[1])
                elif e and e[0] == 8 and p[e[1]][1] in lang:
                    out["text", p[e[1]][1]].add(me.rsplit("/", 1)[1])
    return out


def names(jar, javap):
    """The id behind each constant: the first text loaded since the last one was stored."""
    out = {}
    for kind, c in HOLDERS.items():
        text, last = subprocess.run([javap, "-c", "-p", "-cp", jar, c], capture_output=True, text=True, check=True).stdout, None
        for line in text.splitlines():
            if m := re.search(r"// String (.*)", line):
                last = last or m[1].strip()
            elif m := re.search(r"putstatic .*// Field (?:[\w/$]+\.)?(\w+):", line):
                out[kind, m[1]], last = last, None
    return out


def ours():
    """The words in quotes in each of Flint's files, and the members of its lists (`Attr::BED_RULE`,
    `GameEvent::BlockOpen`) in small letters."""
    out = {}
    for path, _, files in os.walk(SRC):
        for f in files:
            whole = os.path.join(path, f)
            if f.endswith(".rs") and not f.endswith(("_gen.rs", "tests.rs", "generated.rs")) and "datafix" not in path and "older" not in path:
                with open(whole, encoding="utf8") as src:
                    text = src.read()
                quoted = {w.removeprefix("minecraft:") for w in re.findall(r'"#?([A-Za-z0-9_:./-]+)"', text)}
                members = {re.sub(r"(?<=[a-z])(?=[A-Z0-9])", "_", w).lower() for w in re.findall(r"::([A-Z]\w+)", text)}
                out[os.path.relpath(whole, SRC)] = quoted | members
    return out


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("jar")
    a.add_argument("--javap", default="javap")
    a.add_argument("--but", help="an older version's jar: what its code names already is left out")
    a.add_argument("-k", "--kind", help=f"only one of {', '.join([*HOLDERS, 'text'])}")
    a = a.parse_args()
    use, ids, words = used(a.jar), names(a.jar, a.javap), ours()
    before = used(a.but) if a.but else {}
    for kind in [*HOLDERS, "text"]:
        if a.kind not in (None, kind):
            continue
        known = set().union(*(w for f, w in words.items() if f not in LISTS.get(kind, [])))
        asked = {k: who for k, who in use.items() if k[0] == kind and k not in before}
        missing = sorted((name, who) for k, who in asked.items() if (name := k[1] if kind == "text" else ids.get(k)) and name not in known and (kind in ("sound", "text") or name.rsplit("/", 1)[-1] not in known))
        print(f"== {kind}: {len(asked)} named by the server, {len(missing)} of them not here")
        for name, who in missing:
            print(f"  {name} ({', '.join(sorted(who)[:4])})")


if __name__ == "__main__":
    main()
