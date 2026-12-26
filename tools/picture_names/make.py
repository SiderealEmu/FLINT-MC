#!/usr/bin/env python3
"""Which of Java's pictures is which of Bedrock's: writes src/plugin/same_pictures.txt.

    python3 tools/picture_names/make.py <Java's textures> <Bedrock's textures> [the file]

The first folder is `assets/minecraft/textures` of a Java client, the second `resource_pack/textures` of Mojang's
bedrock-samples (https://github.com/Mojang/bedrock-samples). Neither has to be whole, and nothing of them gets into
the file but names. Needs numpy and Pillow.

A line is `<Java's name> [<Bedrock's name>] [how]`: names have no ending but `.tga`, where Bedrock's picture is one of
those, and of the second name only the ending is there where the rest follows from the first (`block/stone` is
`blocks/stone`). With `-` for the other's name stands a picture that only one of them has. How a picture of Bedrock's
becomes Java's stands in `HOW` below (`at:x,y,w,h`: it lies there on a sheet, in blocks of 16 pixels), and `~` is behind what then is not the same pixel for pixel, but has the same
things at the same places.
"""

import collections
import os
import re
import sys

import numpy as np
from PIL import Image

FOLDERS = {"block": "blocks", "item": "items"}
KINDS = ("block", "item", "entity", "environment", "misc", "colormap", "painting")
# Those of a kind that Bedrock has on one sheet of 16 by 16 blocks, some of them.
SHEETS = {"painting": "painting/kz"}

# What only an eye can tell, as Java's name, Bedrock's and, where the pictures say nothing about it, how (`=`: as it is).
BY_HAND = """
block/bamboo_large_leaves blocks/bamboo_leaf
block/bamboo_small_leaves blocks/bamboo_small_leaf
block/beehive_end blocks/beehive_top
block/bubble_coral_block blocks/coral_purple
block/cocoa_stage2 blocks/cocoa_stage_2
block/fire_coral_block blocks/coral_red
block/grass_block_side blocks/grass_side
block/grass_block_snow blocks/grass_side_snowed
block/loom_top blocks/loom_top
block/observer_back_on blocks/observer_back_lit
block/piston_top blocks/piston_top_normal
block/potted_azalea_bush_side blocks/potted_azalea_bush_side =
block/potted_flowering_azalea_bush_side blocks/potted_flowering_azalea_bush_side =
block/pumpkin_stem blocks/pumpkin_stem_disconnected
block/redstone_torch blocks/redstone_torch_on
block/short_grass blocks/tallgrass
block/tripwire blocks/trip_wire =
block/water_flow blocks/water_flow_grey
block/water_still blocks/water_still_grey
block/weeping_vines blocks/weeping_vines_bottom
block/weeping_vines_plant blocks/weeping_vines_base
entity/armorstand/armorstand entity/armor_stand
entity/bear/polarbear entity/polar_bear
entity/blaze/blaze entity/blaze
entity/camel/camel_husk entity/camel_husk/camel_husk
entity/cat/cat_black entity/cat/tuxedo
entity/chest/ender entity/chest/ender
entity/chest/normal entity/chest/normal
entity/chest/normal_left entity/chest/double_normal
entity/chest/normal_right entity/chest/double_normal
entity/chest/trapped entity/chest/trapped
entity/chest/trapped_left entity/chest/trapped_double
entity/chest/trapped_right entity/chest/trapped_double
entity/cow/cow_temperate entity/cow/cow_v2
entity/cow/mooshroom_brown entity/cow/brown_mooshroom_v2
entity/cow/mooshroom_red entity/cow/mooshroom_v2
entity/enderdragon/dragon entity/dragon/dragon
entity/enderman/enderman entity/enderman/enderman solid
entity/equipment/horse_body/leather entity/horse2/armor/horse_armor_leather
entity/equipment/humanoid/leather models/armor/leather_1
entity/equipment/humanoid/leather_overlay models/armor/leather_1
entity/equipment/humanoid_leggings/leather models/armor/leather_2
entity/equipment/humanoid_leggings/leather_overlay models/armor/leather_2
entity/ghast/happy_ghast_baby entity/happy_ghast/ghastling
entity/hoglin/zoglin entity/zoglin/zoglin
entity/horse/donkey entity/horse2/donkey
entity/horse/horse_black entity/horse2/horse_black
entity/horse/horse_brown entity/horse2/horse_brown
entity/horse/horse_chestnut entity/horse2/horse_chestnut
entity/horse/horse_creamy entity/horse2/horse_creamy
entity/horse/horse_darkbrown entity/horse2/horse_darkbrown
entity/horse/horse_gray entity/horse2/horse_gray
entity/horse/horse_skeleton entity/horse2/horse_skeleton
entity/horse/horse_white entity/horse2/horse_white
entity/horse/horse_zombie entity/horse2/horse_zombie
entity/horse/mule entity/horse2/mule
entity/illager/pillager entity/pillager
entity/illager/vindicator entity/vindicator
entity/iron_golem/iron_golem entity/iron_golem
entity/lead_knot/lead_knot entity/lead_knot
entity/llama/llama_white entity/llama/llama_white =
entity/minecart/minecart entity/minecart
entity/player/slim/alex entity/alex
entity/player/wide/steve entity/steve
entity/projectiles/arrow entity/arrows
entity/rabbit/rabbit_caerbannog entity/rabbit/rabbit_white
entity/sheep/sheep entity/sheep/sheep
entity/sheep/sheep_baby entity/sheep/sheep_baby wide
entity/sheep/sheep_wool entity/sheep/sheep
entity/skeleton/parched entity/parched/parched
entity/slime/magmacube entity/slime/magmacube_v2
entity/spider/cave_spider entity/spider/cave_spider solid
entity/spider/spider entity/spider/spider solid
entity/strider/strider_cold entity/strider/strider_suffocated
entity/trident/trident entity/trident
entity/turtle/turtle entity/sea_turtle
entity/wolf/wolf_collar entity/wolf/wolf_tame
entity/wolf/wolf_collar_baby entity/wolf/wolf_tame_baby
entity/zombie/drowned entity/zombie/drowned over
entity/zombie/drowned_baby entity/zombie/drowned_baby over
entity/zombie/husk entity/zombie/husk
entity/zombie/zombie entity/zombie/zombie
item/abandoned_camp_map items/map_abandoned_campsite
item/buried_ancient_city_map items/map_ancient_city
item/honeycomb items/honeycomb =
item/leather_boots items/leather_boots
item/leather_boots_overlay items/leather_boots
item/leather_chestplate items/leather_chestplate
item/leather_chestplate_overlay items/leather_chestplate
item/leather_helmet items/leather_helmet
item/leather_helmet_overlay items/leather_helmet
item/leather_horse_armor items/leather_horse_armor
item/leather_horse_armor_overlay items/leather_horse_armor
item/leather_leggings items/leather_leggings
item/leather_leggings_overlay items/leather_leggings
item/pink_petals items/pink_petals =
item/wildflowers items/wildflowers =
"""

# Pictures of one name that have other things at other places.
UNLIKE = """
block/bamboo_fence_gate block/glass_pane_top entity/fox/fox entity/phantom/phantom_eyes item/potion_overlay
misc/enchanted_glint_armor misc/enchanted_glint_item
""".split()


def turned(p):
    return p[::-1, ::-1]


def alpha(p, there):
    """These pixels fully, and nothing of the others."""
    out = p.copy()
    out[..., 3] = np.where(there, 255, 0)
    return out


def chest(p, part=None):
    """On Bedrock every side of a chest's boxes is turned by half, and the top is where the bottom was. Both halves of a
    double one are one box there, twice as wide, and two pictures on Java: `part` 0 is its left one, 1 its right one."""
    whole = part is None
    if p.shape[0] % 64 or p.shape[1] != p.shape[0] * (1 if whole else 2):
        return p
    n, wide = p.shape[0] // 64, 14 if whole else 15
    out = np.zeros((64 * n, 64 * n, 4), p.dtype)
    for u, v, w, h, d in ((0, 0, wide, 5, 14), (0, 19, wide, 10, 14), (0, 0, 2 if whole else 1, 4, 1)):
        big = w if whole else 2 * w
        # (How far in the other box's side this one's begins.)
        near, far = (0, 0) if whole else ((w, 0) if part == 0 else (0, w))
        up, down = (u + d, v, 0), (u + d + big, v, 0)
        north, south = (u + d, v + d, 1), (u + d + big + d, v + d, 1)
        sides = [
            ((u + d, v, w, d), down, near),
            ((u + d + w, v, w, d), up, near),
            ((u + d, v + d, w, h), south, far),
            ((u + d + w + d, v + d, w, h), north, near),
        ]
        if part != 0:
            sides.append(((u, v + d, d, h), (u, v + d, 1), 0))
        if part != 1:
            sides.append(((u + d + w, v + d, d, h), (u + d + big, v + d, 1), 0))
        for (x, y, w2, h2), (x2, y2, turn), more in sides:
            side = p[n * y2 : n * (y2 + h2), n * (x2 + more) : n * (x2 + more + w2)]
            out[n * y : n * (y + h2), n * x : n * (x + w2)] = turned(side) if turn else side[::-1]
    return out


# How a picture of Bedrock's becomes Java's, what is simple first. (src/plugin/repaint.rs does the same.)
HOW = {
    "": lambda p: p,
    # On Bedrock they say what glows or is dyed.
    "solid": lambda p: alpha(p, p[..., 3] > 0),
    "opaque": lambda p: alpha(p, True),
    # What is dyed, and the rest.
    "dyed": lambda p: alpha(p, p[..., 3] == 255),
    # See-through, which Bedrock says elsewhere.
    "water": lambda p: np.dstack([p[..., :3], np.minimum(p[..., 3], 180)]),
    "undyed": lambda p: alpha(p, (p[..., 3] > 0) & (p[..., 3] < 255)),
    # Twice as high, with nothing below.
    "pad": lambda p: np.concatenate([p, np.zeros_like(p)]),
    "upper": lambda p: p[: p.shape[0] // 2],
    "lower": lambda p: p[p.shape[0] // 2 :],
    "turn": turned,
    # Twice as wide, with nothing on the right.
    "wide": lambda p: alpha(np.concatenate([p, np.zeros_like(p)], axis=1), np.concatenate([p, np.zeros_like(p)], axis=1)[..., 3] > 0),
    # It has more on it than Java's, at places where that has nothing.
    "over": lambda p: alpha(p, p[..., 3] > 0),
    "chest": chest,
    "chest-left": lambda p: chest(p, 0),
    "chest-right": lambda p: chest(p, 1),
}


def on_sheet(p, sheet):
    """Where the picture lies on the sheet."""
    h, w = p.shape[0] // 16, p.shape[1] // 16
    for y in range(17 - h):
        for x in range(17 - w):
            if (sheet[16 * y : 16 * (y + h), 16 * x : 16 * (x + w)] == p).all():
                return f"at:{x},{y},{w},{h}"
    return None


def pictures(folder, kinds):
    """All of them by their names, and which of them are TGA files."""
    found, targa = {}, set()
    for kind in kinds:
        for where, _, files in os.walk(os.path.join(folder, kind)):
            for file in files:
                if not file.endswith((".png", ".tga")):
                    continue
                path = os.path.join(where, file)
                try:
                    pixels = np.asarray(Image.open(path).convert("RGBA")).copy()
                except OSError:
                    continue
                name = os.path.relpath(path, folder).rsplit(".", 1)[0].replace(os.sep, "/")
                found[name] = pixels
                targa |= {name} if file.endswith(".tga") else set()
    return found, targa


def seen(pixels):
    """What cannot be seen has no colour."""
    out = pixels.copy()
    out[out[..., 3] == 0] = 0
    return out


def usual(java):
    kind, rest = java.split("/", 1)
    return f"{FOLDERS.get(kind, kind)}/{rest}"


def words(name):
    return set(re.split(r"[_/.\-]", name.lower())) - {"blocks", "items", "block", "item", "entity", ""}


def best(pixels, other, only):
    """How the other becomes these: `(how far they are from one another then, how)`."""
    ways = []
    for n, (how, does) in enumerate(HOW.items()):
        if only is not None and how != only:
            continue
        made = seen(does(other))
        if made.shape == pixels.shape:
            far = float(np.abs(made.astype(int) - pixels).mean())
            ways.append((far + (n > 0 and 0.5), far, n, how))
    return min(ways)[1::2] if ways else (999.0, "")


def main():
    java = {name: seen(pixels) for name, pixels in pictures(sys.argv[1], KINDS)[0].items()}
    kinds = sorted({d for d in os.listdir(sys.argv[2]) if os.path.isdir(os.path.join(sys.argv[2], d))})
    bedrock, targa = pictures(sys.argv[2], kinds)
    as_seen = {name: seen(pixels) for name, pixels in bedrock.items()}
    same = collections.defaultdict(list)
    for name, pixels in as_seen.items():
        same[pixels.shape, pixels.tobytes()].append(name)
    by_hand = {line.split()[0]: line.split()[1:] for line in BY_HAND.split("\n") if line}
    table = {}
    for name, pixels in java.items():
        if name in UNLIKE or not pixels.any():
            continue
        sheet = SHEETS.get(name.split("/")[0])
        if sheet:
            at = on_sheet(pixels, as_seen[sheet])
            if at:
                table[name] = (sheet, at, 0)
            continue
        # (Of several that are the same, the one that is called most like it.)
        alike = sorted(same[pixels.shape, pixels.tobytes()], key=lambda b: (b != usual(name), -len(words(b) & words(name)), len(words(b) - words(name)), b))
        said = by_hand.get(name, [None])
        other = said[0] or next(iter(alike), None) or (usual(name) if usual(name) in bedrock else None)
        if other is None:
            near = [(float(np.abs(o.astype(int) - pixels).mean()), b) for b, o in as_seen.items() if o.shape == pixels.shape and words(b) & words(name)]
            if not near or min(near)[0] >= 1:
                continue
            other = min(near)[1]
        far, how = best(pixels, bedrock[other], said[1].strip("=") if len(said) > 1 else None)
        table[name] = (other, how, far)
    out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(__file__), "../../src/plugin/same_pictures.txt")
    with open(out, "w", encoding="utf-8", newline="\n") as file:
        for name, (other, how, far) in sorted(table.items()):
            ending = ".tga" if other in targa else ""
            file.write(" ".join(filter(None, [name, ending if other == usual(name) else other + ending, how, "~" if far else ""])) + "\n")
        for name in sorted(set(java) - set(table)):
            file.write(f"{name} -\n")
        for other in sorted(set(bedrock) - {other for other, *_ in table.values()}):
            file.write(f"- {other}{'.tga' if other in targa else ''}\n")
    print(f"{len(table)} of {len(java)} pictures, {sum(not far for *_, far in table.values())} of them the same")
    print("least alike:", *(f"{name} ({far:.0f})" for name, (_, _, far) in sorted(table.items(), key=lambda t: -t[1][2])[:30]), sep="\n  ")


main()
