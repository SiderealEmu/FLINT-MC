#!/usr/bin/env python3
"""Which block could stay where: the block predicates of world generation, asked of every block on Flint and on vanilla.

    survive_sweep.py pack <file.zip> <vanilla reports folder> [-s SEED] [-n STATES A BLOCK]
    survive_sweep.py play <vanilla rcon> <flint rcon> <vanilla reports folder> [-s SEED] [-n STATES A BLOCK] [-e PLACES] [-v]

`pack` writes a data pack with a feature for each block that does nothing where `would_survive` holds for
one of its states, and one for each of the other simple predicates. `play` puts random blocks around a
spot (without letting them react), asks for all the features there with `/place feature`, and compares
what the two servers say. Both servers: flat worlds with the pack, RCON (password "parity").
"""

import argparse
import json
import random
import sys
import zipfile

sys.path[:0] = [__file__.rsplit("/", 1)[0]]
from command_fuzz import Rcon  # noqa: E402

AT = (8, 100, 8)
SIDES = {"down": (0, -1, 0), "up": (0, 1, 0), "north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}
# Blocks that others lean on or grow on; half of the blocks around are of these.
KIND = """stone dirt grass_block farmland sand gravel clay mud podzol mycelium moss_block soul_sand soul_soil magma_block netherrack
end_stone obsidian oak_log jungle_log oak_leaves azalea_leaves glass ice water lava air cave_air oak_fence cobblestone_wall
iron_bars glass_pane oak_slab oak_stairs hopper piston piston_head moving_piston scaffolding chorus_plant chorus_flower bamboo
bamboo_sapling kelp kelp_plant sugar_cane cactus big_dripleaf big_dripleaf_stem small_dripleaf tall_seagrass seagrass
cave_vines cave_vines_plant weeping_vines weeping_vines_plant twisting_vines vine glow_lichen pale_hanging_moss
pale_moss_carpet pointed_dripstone sulfur_spike icicle snow snow_block powder_snow packed_ice blue_ice barrier shulker_box
end_portal_frame oak_door oak_trapdoor oak_fence_gate bubble_column soul_fire fire sunflower pitcher_crop pitcher_plant wheat
warped_nylium crimson_nylium mangrove_roots muddy_mangrove_roots rooted_dirt honey_block slime_block cauldron composter bell
lectern enchanting_table anvil grindstone chest campfire sculk sculk_sensor turtle_egg melon pumpkin lightning_rod chain cake""".split()


def wire(block, props):
    return {"id": block, **({"properties": props} if props else {})}


def typed(block, props):
    return block + ("[" + ",".join(f"{k}={v}" for k, v in props.items()) + "]" if props else "")


def features(blocks, rng, n):
    out = []
    for name, b in blocks.items():
        states = [s.get("properties", {}) for s in b["states"]]
        first = next(s.get("properties", {}) for s in b["states"] if s.get("default"))
        for s in [first] + rng.sample([s for s in states if s != first], min(n - 1, len(states) - 1)):
            out.append(("survive " + typed(name, s), {"type": "would_survive", "state": wire(name, s)}))
    for d, o in SIDES.items():
        out.append((f"sturdy {d}", {"type": "has_sturdy_face", "direction": d}))
        out.append((f"solid {d}", {"type": "solid", "offset": list(o)}))
        out.append((f"replaceable {d}", {"type": "replaceable", "offset": list(o)}))
        for f in ("water", "lava", "empty"):
            out.append((f"fluid {f} {d}", {"type": "matching_fluids", "fluids": f, "offset": list(o)}))
    out.append(("unobstructed", {"type": "unobstructed"}))
    return out


def main():
    a = argparse.ArgumentParser()
    a.add_argument("what", choices=["pack", "play"])
    a.add_argument("args", nargs="+")
    a.add_argument("-s", type=int, default=1)
    a.add_argument("-n", type=int, default=3)
    a.add_argument("-e", type=int, default=60)
    a.add_argument("-v", action="store_true")
    a = a.parse_args()
    blocks = json.load(open(a.args[-1] + "/blocks.json"))
    fs = features(blocks, random.Random(a.s), a.n)
    if a.what == "pack":
        with zipfile.ZipFile(a.args[0], "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("pack.mcmeta", json.dumps({"pack": {"description": "survive", "min_format": 100, "max_format": 9999}}))
            for i, (_, p) in enumerate(fs):
                inner = {"feature": {"type": "no_op"}, "placement": [{"type": "block_predicate_filter", "predicate": p}]}
                z.writestr(f"data/sv/worldgen/feature/f{i}.json", json.dumps({"type": "overlay", "features": [inner]}))
            z.writestr("data/sv/function/all.mcfunction", "".join(f"execute store success storage sv:r e.f{i} byte 1 run place feature sv:f{i} {AT[0]} {AT[1]} {AT[2]}\n" for i in range(len(fs))))
        print(len(fs), "features")
        return
    both = [Rcon(int(a.args[0])), Rcon(int(a.args[1]))]

    def tell(c):
        return [r.cmd(c) for r in both]
    tell("forceload add 0 0 15 15")
    tell("gamerule max_command_sequence_length 1000000")
    tell("gamerule send_command_feedback false")
    r, bad = random.Random(a.s * 1000 + 7), {}
    every = list(blocks)

    def some():
        name = "minecraft:" + r.choice(KIND) if r.random() < 0.6 else r.choice(every)
        name = name if name in blocks else "minecraft:stone"
        return typed(name, r.choice(blocks[name]["states"]).get("properties", {}))
    for e in range(a.e):
        around = {"at": r.choice(["air", "air", "water", "lava", some()]), **{d: some() if r.random() < 0.8 else "air" for d in SIDES}}
        tell("fill 5 97 5 11 103 11 air strict")
        for d, b in around.items():
            o = SIDES.get(d, (0, 0, 0))
            said = tell(f"setblock {AT[0] + o[0]} {AT[1] + o[1]} {AT[2] + o[2]} {b} strict")
            if said[0] != said[1]:
                print("setblock", b, said)
        tell("data remove storage sv:r e")
        tell("function sv:all")
        got = []
        for x in both:
            s = x.cmd("data get storage sv:r e")
            got.append({k.strip(): v for k, v in (y.split(":") for y in s[s.index("{") + 1:s.rindex("}")].replace("b", "").split(","))} if "{" in s else {})
        if len(got[0]) != len(fs) or len(got[1]) != len(fs):
            print("answers", [len(g) for g in got], "of", len(fs))
        for i, (n, _) in enumerate(fs):
            v, f = (g.get(f"f{i}") for g in got)
            if v != f:
                bad.setdefault(n, []).append((v, f, around))
    for n, l in bad.items():
        v, f, around = l[0]
        print(f"{n}: {len(l)} places; vanilla {v}, flint {f}" + (f" where {around}" if a.v else ""))
    print(f"{len(bad)} of {len(fs)} questions answered differently in {a.e} places")


main()
