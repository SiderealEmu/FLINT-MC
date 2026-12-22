#!/usr/bin/env python3
"""A data pack that changes vanilla's tags at random, to see that Flint asks the tags where vanilla
does: run any of the sweeps here (place, path, grid, attack, shot, interact..., tools/sweep_bot.py)
on vanilla and on Flint with the pack in both worlds.

usage: tag_packs.py <world folder> <seed> [registry,registry...] [share=0.5]

Writes `datapacks/tags<seed>` (the same for the same seed). `share` of the tags of these registries
are changed: each member stays with a chance of two in three, and some others join. Then `reload`
and `datapack enable "file/tags<seed>"`; `datapack disable` puts vanilla's back.

VANILLA_DATA names the data/minecraft folder of the unpacked inner server jar, VANILLA_REPORTS the reports
of vanilla's data generator (registries.json).
"""
import json
import os
import random
import sys

DATA = os.environ.get("VANILLA_DATA", "/tmp/vanilla/cls/data/minecraft")
REPORTS = os.environ.get("VANILLA_REPORTS", "/tmp/vanilla/gen/reports")
# What Flint asks the kind of fluid for: rain, buckets and sponges would be all there is to see.
LEFT = {("fluid", "water"), ("fluid", "lava")}


def members(registry, registries):
    r = registries.get("minecraft:" + registry)
    if r:
        return [n.removeprefix("minecraft:") for n in sorted(r["entries"])]
    d = f"{DATA}/{registry}"
    return sorted(f[:-5] for f in os.listdir(d) if f.endswith(".json"))


def tags(registry):
    d = f"{DATA}/tags/{registry}"
    return sorted(os.path.relpath(os.path.join(at, f), d)[:-5] for at, _, files in os.walk(d) for f in files if f.endswith(".json"))


def has(registry, tag, seen=()):
    """All that is in vanilla's tag, those of other tags too."""
    out = []
    for v in json.load(open(f"{DATA}/tags/{registry}/{tag}.json"))["values"]:
        v = (v if isinstance(v, str) else v["id"]).replace("minecraft:", "")
        out += has(registry, v[1:]) if v[0] == "#" else [v]
    return list(dict.fromkeys(out))


def pack(world, seed, registries=None, share=0.5):
    known = json.load(open(REPORTS + "/registries.json"))
    dice = random.Random(seed)
    root = f"{world}/datapacks/tags{seed}"
    changed = 0
    for registry in registries or ["block", "item", "entity_type", "fluid", "game_event", "damage_type", "enchantment", "potion", "point_of_interest_type"]:
        everything = [m for m in members(registry, known) if m not in ("air", "empty")]
        for tag in tags(registry):
            if dice.random() >= share or (registry, tag) in LEFT:
                continue
            values = [m for m in has(registry, tag) if dice.random() < 2 / 3]
            values += dice.sample(everything, min(len(everything), 1 + int(len(everything) * dice.random() ** 3 / 20)))
            path = f"{root}/data/minecraft/tags/{registry}/{tag}.json"
            os.makedirs(os.path.dirname(path), exist_ok=True)
            json.dump({"replace": True, "values": list(dict.fromkeys(values))}, open(path, "w"))
            changed += 1
    os.makedirs(root, exist_ok=True)
    now = json.load(open(DATA + "/../../version.json"))["pack_version"]["data_major"]
    json.dump({"pack": {"min_format": now, "max_format": now, "description": f"tags {seed}"}}, open(root + "/pack.mcmeta", "w"))
    return changed


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    world, seed, *more = sys.argv[1:]
    share = next((float(m[6:]) for m in more if m.startswith("share=")), 0.5)
    names = next((m.split(",") for m in more if not m.startswith("share=")), None)
    print(pack(world, int(seed), names, share), "tags changed")
