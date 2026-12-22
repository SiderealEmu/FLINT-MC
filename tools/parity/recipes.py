#!/usr/bin/env python3
"""What a data pack's recipes make on vanilla and on Flint.

    recipes.py <vanilla port> <vanilla rcon> <vanilla world> <flint port> <flint rcon> <flint world>

Puts a data pack with recipes of every kind into both worlds (ingredients that are lists or tags,
results with components, counts and times at their limits, recipes that want the same), then tries
them: grids in crafters, furnaces, campfires, brewing stands, stonecutter and smithing table, and
the packets that tell a player's client about recipes. Prints where the two differ.

Both servers: flat, offline mode, rcon password `parity`. About a minute.
"""
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_conditions import NAME, Pair  # noqa: E402
from javabot import rvi, vi  # noqa: E402

PLACE_RECIPE = 39
NAMED = {"id": "bowl", "count": 3, "components": {"custom_name": "Bowl", "max_stack_size": 5}}
STAR = "firework_star[firework_explosion={shape:star,colors:[I;255]}]"
SWORD = "diamond_sword[enchantments={sharpness:3},custom_name='Old',damage=7]"
BOOK = "written_book[written_book_content={title:'T',author:'A',pages:['x'],generation:%d}]"


def craft(kind, **f):
    return {"type": "crafting_" + kind, **f}


RECIPES = {
    "shaped": craft("shaped", pattern=["ab", "b "], key={"a": ["stone", "dirt"], "b": "#planks"}, result=NAMED),
    "leaning": craft("shaped", pattern=["   ", " c ", "cd "], key={"c": "flint", "d": "clay_ball"}, result="egg", category="redstone", group="g", show_notification=False),
    "one": craft("shapeless", ingredients=["bedrock"], result={"id": "bowl", "count": 99}),
    "sands": craft("shapeless", ingredients=["sand", "sand", ["sand", "gravel"]], result="glass"),
    "nine": craft("shapeless", ingredients=["bone"] * 9, result="bone_block"),
    "same_a": craft("shapeless", ingredients=["gold_nugget"], result="stone"),
    "same_b": craft("shapeless", ingredients=["gold_nugget"], result="dirt"),
    "a_stick": craft("shaped", pattern=["p", "p"], key={"p": "oak_planks"}, result="blaze_rod"),
    "z_stick": craft("shaped", pattern=["p", "p"], key={"p": "birch_planks"}, result="blaze_rod"),
    "changed": craft("transmute", input="diamond_sword", material="flint", material_count={"min": 1, "max": 3}, result={"components": {"rarity": "epic", "!damage": {}}}),
    "changed_id": craft("transmute", input=["egg", "bowl"], material="snowball", material_count={"min": 2, "max": 8}, result={"id": "clay_ball", "count": 2}, add_material_count_to_result=True),
    "changed_one": craft("transmute", input="#wool", material="slime_ball", result="magma_cream"),
    "dyed": craft("dye", target=["stick", "saddle"], dye="#dyes", result="blaze_rod"),
    "tipped": craft("imbue", source="potion", material="snowball", result={"id": "egg", "count": 4}),
    "pot": craft("decorated_pot", back="bone", left=["stick", "brick"], right="flint", front="#planks", result="flower_pot"),
    "books": craft("special_bookcloning", source="written_book", material="paper", allowed_generations={"min": 0, "max": 2}, result={"id": "written_book", "count": 2}),
    "map": craft("special_mapextending", map="filled_map", material="stick", result={"count": 2}),
    "rocket": craft("special_firework_rocket", shell="kelp", fuel="redstone", star="firework_star", result={"id": "snowball", "count": 2}),
    "star": craft("special_firework_star", shapes={"creeper": "dirt", "burst": "#planks"}, trail="stone", twinkle="sand", fuel="redstone", dye="#dyes", result="firework_star"),
    "fade": craft("special_firework_star_fade", target=["egg", "firework_star"], dye=["red_dye", "blue_dye"], result="egg"),
    "banners": craft("special_bannerduplicate", banner="red_banner", result="blue_banner"),
    "shield": craft("special_shielddecoration", banner="#banners", target="elytra", result="elytra"),
    "empty_tag": craft("shapeless", ingredients=["#g:nothing", "cobweb"], result="string"),
    "smelt": {"type": "smelting", "ingredient": ["bowl", "clay_ball"], "result": NAMED, "cookingtime": 7, "experience": 2.5},
    "smelt_a": {"type": "smelting", "ingredient": "egg", "result": "dirt", "cookingtime": 5},
    "smelt_b": {"type": "smelting", "ingredient": "egg", "result": "stone", "cookingtime": 6},
    "smelt_now": {"type": "smelting", "ingredient": "flint", "result": "dirt", "cookingtime": 0},
    "smelt_never": {"type": "smelting", "ingredient": "bone", "result": "dirt", "cookingtime": -5},
    "smelt_long": {"type": "smelting", "ingredient": "paper", "result": "dirt", "cookingtime": 40000},
    "smelt_much": {"type": "smelting", "ingredient": "feather", "result": {"id": "dirt", "count": 40}, "cookingtime": 1, "experience": 0.1},
    "blast": {"type": "blasting", "ingredient": "#planks", "result": "charcoal", "cookingtime": 3},
    "smoke": {"type": "smoking", "ingredient": "#planks", "result": "charcoal", "cookingtime": 4, "category": "food"},
    "camp": {"type": "campfire_cooking", "ingredient": ["stick", "oak_planks"], "result": NAMED, "cookingtime": 9},
    "cut_b": {"type": "stonecutting", "ingredient": "stick", "result": {"id": "bowl", "count": 64}},
    "cut_a": {"type": "stonecutting", "ingredient": ["stick", "bone"], "result": NAMED},
    "cut_c": {"type": "stonecutting", "ingredient": "#planks", "result": "stick"},
    "smith": {"type": "smithing_transform", "template": "flint", "base": "diamond_sword", "addition": "#planks", "result": {"id": "stick", "components": {"rarity": "rare"}}},
    "smith_bare": {"type": "smithing_transform", "base": "bowl", "result": "stick"},
    "smith_added": {"type": "smithing_transform", "base": ["bone", "egg"], "addition": "stone", "result": {"id": "stick", "count": 7}},
    "smith_template": {"type": "smithing_transform", "template": "stone", "base": "bone", "result": "dirt"},
    "trim": {"type": "smithing_trim", "template": "flint", "base": "#trimmable_armor", "addition": "#trim_materials", "pattern": "coast"},
    "trim_own": {"type": "smithing_trim", "template": "stone", "base": "#trimmable_armor", "addition": "gold_ingot", "pattern": {"asset_id": "g:own", "description": "Own"}},
    "brew_any": {"type": "brewing", "input": {"item": "honey_bottle"}, "reagent": {"item": ["stick", "flint"]}, "output": "potion"},
    "brew_set": {"type": "brewing", "input": {"item": ["potion", "splash_potion"], "potion_contents": {"potions": ["luck", "swiftness"]}}, "reagent": {"item": "#planks"}, "output": NAMED},
    "brew_tag": {"type": "brewing", "input": {"item": "potion", "potion_contents": {"potions": "#g:some"}}, "reagent": {"item": "bone"}, "output": "egg"},
    "brew_effects": {"type": "brewing", "input": {"item": "potion", "potion_contents": {"effects": {"contains": [{"luck": {"amplifier": 1}}]}}}, "reagent": {"item": "bone"}, "output": "bowl"},
    "brew_potion": {"type": "brewing", "input": {"item": "glass_bottle"}, "reagent": {"item": "potion", "potion_contents": {"potions": "water"}}, "output": "stone"},
}
TAGS = {"item/nothing": [], "potion/some": ["minecraft:healing", "minecraft:poison"]}
P = "potion[potion_contents=%s]"
LUCKY = "potion[potion_contents={custom_effects:[{id:luck,duration:50,amplifier:%d}]}]"

# What is laid in a crafter: rows of three, "." for nothing.
GRIDS = {
    "shaped": "stone oak_planks . birch_planks", "shaped lower": ". . . . dirt oak_planks . birch_planks .", "shaped mirrored": "oak_planks stone . . birch_planks",
    "shaped with more": "stone oak_planks . birch_planks . . . . stone", "leaning": ". flint . flint clay_ball", "leaning mirrored": "flint . . clay_ball flint", "leaning turned": "flint clay_ball . . flint",
    "one": ". . . . bedrock", "sands": "sand . gravel . . . . . sand", "sands only": "sand sand sand", "too much gravel": "sand gravel gravel", "nine": " ".join(["bone"] * 9),
    "same": "gold_nugget", "vanilla's sticks": "oak_planks . . oak_planks", "vanilla's other sticks": "birch_planks . . birch_planks",
    "sword": SWORD + " flint", "sword two": SWORD + " flint . flint", "sword four": SWORD + " flint flint flint flint", "two swords": SWORD + " " + SWORD + " flint",
    "bowl one": "bowl snowball", "bowl two": "bowl snowball snowball", "egg eight": "egg " + " ".join(["snowball"] * 8), "named bowl": "bowl[custom_name='B'] snowball snowball snowball",
    "wool": "red_wool slime_ball", "wool twice": "red_wool slime_ball slime_ball",
    "dyed": "stick red_dye", "dyed twice": "stick red_dye blue_dye yellow_dye", "dyed again": "saddle[dyed_color=255] white_dye", "dyed two": "stick stick red_dye",
    "tipped": "snowball snowball snowball snowball " + P % "luck" + " snowball snowball snowball snowball", "tipped wrong": "snowball snowball snowball snowball stick snowball snowball snowball snowball",
    "pot": ". bone . stick . flint . oak_planks .", "pot of bricks": ". bone . brick . flint . brick .", "pot vanilla": ". brick . brick . brick . brick .",
    "books": BOOK % 0 + " paper paper", "books copied": BOOK % 1 + " paper", "books twice copied": BOOK % 2 + " paper", "books three": BOOK % 3 + " paper", "books vanilla": BOOK % 0 + " writable_book",
    "map": "stick stick stick stick filled_map[map_id=0] stick stick stick stick",
    "rocket": "kelp redstone", "rocket long": "kelp redstone redstone redstone", "rocket longer": "kelp redstone redstone redstone redstone", "rocket star": "kelp redstone " + STAR, "rocket vanilla": "paper gunpowder " + STAR,
    "star": "redstone red_dye blue_dye", "star creeper": "redstone red_dye dirt", "star burst trail": "redstone red_dye oak_planks stone", "star all": "redstone red_dye oak_planks stone sand", "star two shapes": "redstone red_dye oak_planks dirt",
    "fade": STAR + " red_dye", "fade egg": "egg blue_dye red_dye", "fade other dye": STAR + " lime_dye",
    "banners": "red_banner[banner_patterns=[{pattern:creeper,color:lime}]] red_banner", "banners both": "red_banner[banner_patterns=[{pattern:creeper,color:lime}]] red_banner[banner_patterns=[{pattern:creeper,color:lime}]]",
    "shield": "elytra lime_banner[banner_patterns=[{pattern:creeper,color:red}]]", "shield again": "elytra[banner_patterns=[{pattern:creeper,color:lime}]] lime_banner", "shield vanilla": "shield lime_banner",
    "empty tag": "cobweb", "empty tag with": "cobweb stone",
}
FURNACES = {
    "smelt": ("furnace", "bowl", 9), "smelt clay": ("furnace", "clay_ball", 9), "same": ("furnace", "egg", 20), "at once": ("furnace", "flint", 9), "never": ("furnace", "bone", 9), "long": ("furnace", "paper", 9),
    "much": ("furnace", "feather", 4), "blast": ("blast_furnace", "oak_planks", 9), "smoke": ("smoker", "oak_planks", 9), "furnace planks": ("furnace", "oak_planks", 9), "blast bowl": ("blast_furnace", "bowl", 9),
}
BREWS = {
    "any": ("honey_bottle", "stick"), "any flint": ("honey_bottle", "flint"), "any bone": ("honey_bottle", "bone"), "set": (P % "luck", "oak_planks"), "set splash": ("splash_potion[potion_contents=swiftness]", "birch_planks"),
    "set not": (P % "poison", "oak_planks"), "set water": (P % "water", "oak_planks"), "tag": (P % "healing", "bone"), "tag not": (P % "luck", "bone"), "effects": (LUCKY % 1, "bone"), "effects weak": (LUCKY % 0, "bone"),
    "potion": ("glass_bottle", P % "water"), "potion not": ("glass_bottle", P % "luck"), "vanilla": (P % "water", "nether_wart"),
}
CUTS = [("stick", 0), ("stick", 1), ("stick", 2), ("bone", 0), ("bone", 1), ("oak_planks", 0), ("birch_planks", 0), ("stone", 0), ("stone", 1)]
SMITHS = {
    "all": ("flint", SWORD, "oak_planks"), "no addition": ("flint", SWORD, None), "wrong template": ("stone", SWORD, "oak_planks"), "bare": (None, "bowl[custom_name='B']", None), "bare with more": ("flint", "bowl", None),
    "added": (None, "egg 3", "stone 2"), "added and template": ("flint", "bone", "stone"), "template": ("stone 2", "bone", None), "template and added": ("stone", "bone", "stone"),
    "trim": ("flint", "iron_helmet[damage=5]", "emerald"), "trim same": ("flint", "iron_helmet[trim={pattern:coast,material:emerald}]", "emerald"), "trim own": ("stone", "iron_helmet", "gold_ingot"), "vanilla": ("netherite_upgrade_smithing_template", SWORD, "netherite_ingot"),
}

# A recipe to click in the book, and what the player has.
BOOK_CLICKS = [
    ("dyed", "stick 3", "red_dye 2", "blue_dye 5"), ("dyed", "red_dye 2"), ("tipped", "potion[potion_contents=luck]", "snowball 8"), ("tipped", "potion[potion_contents=luck]", "snowball 7"),
    ("changed_one", "white_wool 3", "slime_ball 2"), ("changed", "diamond_sword", "flint 3"), ("changed", "diamond_sword", "flint 2"), ("changed_id", "egg 2", "snowball 16"), ("changed_id", "egg 2", "snowball 15"),
    ("empty_tag", "cobweb 2"), ("shaped", "stone 2", "oak_planks", "birch_planks"), ("nine", "bone 20"), ("one", "bedrock 2"),
]


def item(text, slot=None):
    """`id[components] count` as item data."""
    m = re.match(r"(\w+)(?:\[(.*)\])?(?: (\d+))?$", text)
    comps = "{" + re.sub(r"(^|(?<=[\]}'\w]),)(\w+)=", r"\1\2:", m[2]) + "}" if m[2] else "{}"
    return "{" + (f"Slot:{slot}b," if slot is not None else "") + f"id:{m[1]},count:{m[3] or 1},components:{comps}" + "}"


class Kitchen(Pair):
    def begin(self):
        self.do("kill @e[type=!player]", "fill 4 -60 4 30 -56 30 air", f"clear {NAME}")

    def same(self, name, ask):
        got = [s.r.cmd(ask) for s in self.s]
        self.asked += 1
        self.told = getattr(self, "told", 0) + (not got[0].endswith(": []"))
        if got[0] != got[1]:
            self.differ += 1
            print(f"{name}\n    vanilla {got[0]}\n    flint   {got[1]}")


def now(s):
    return int(re.search(r"\d+", s.r.cmd("time query gametime"))[0])


def blocks(p, title, things, build, ticks, read):
    """Lay out many blocks at once and look what became of each."""
    p.begin()
    p.do("tick freeze")
    at = {name: (5 + 3 * (i % 8), -60, 5 + 3 * (i // 8)) for i, name in enumerate(things)}
    for name, pos in at.items():
        p.do(*build(things[name], *pos))
    for n in ticks:
        until = [now(x) + n for x in p.s]
        p.do(f"tick step {n}" if n <= 40 else f"tick sprint {n}")
        while any(now(x) < t for x, t in zip(p.s, until)):
            time.sleep(0.1)
        for name, pos in at.items():
            p.same(f"{title} {name}, tick {n}", read(*pos))
    p.do("tick unfreeze")


def crafter(grid, x, y, z):
    cells = grid.split(" ")
    # (Text in quotes has no spaces.)
    held = ",".join(item(c, i) for i, c in enumerate(cells) if c not in (".", ""))
    return f"setblock {x + 1} {y} {z} barrel", f"setblock {x} {y} {z} crafter[orientation=east_up]{{Items:[{held}]}}", f"setblock {x} {y + 1} {z} redstone_block"


def tables(p):
    """Stonecutter and smithing table, by the player."""
    p.stand(2.5, -60.0, 2.5)

    def made(name):
        p.wait(3)
        p.both(lambda b: b.close())
        p.wait(3)
        p.same(name, f"data get entity {NAME} Inventory")

    for what, nth in CUTS:
        p.begin()
        p.do("setblock 2 -60 4 stonecutter", f"item replace entity {NAME} container.9 with {what} 2")
        p.wait(2)
        p.both(lambda b: b.use_on(2, -60, 4))
        p.wait(4)
        p.both(lambda b: b.click(2, 0, 1))
        p.wait(2)
        p.both(lambda b: b.send(17, vi(b.window) + vi(nth)))
        p.wait(2)
        p.both(lambda b: b.click(1, 0, 1))
        made(f"cut {what} {nth}")
    for name, three in SMITHS.items():
        p.begin()
        p.do("setblock 2 -60 4 smithing_table", *(f"item replace entity {NAME} container.{9 + i} with {w}" for i, w in enumerate(three) if w))
        p.wait(2)
        p.both(lambda b: b.use_on(2, -60, 4))
        p.wait(4)
        for i, w in enumerate(three):
            if w:
                p.both(lambda b: b.click(4 + i))
                p.wait(1)
                p.both(lambda b: b.click(i))
                p.wait(1)
        p.both(lambda b: b.click(3, 0, 1))
        made(f"smith {name}")
    for what in ("stick", "oak_planks", "bowl"):
        p.begin()
        p.do("setblock 2 -60 4 campfire", f"item replace entity {NAME} weapon.mainhand with {what} 2")
        p.both(lambda b: b.send(53, b"\0\0"))
        p.wait(2)
        p.both(lambda b: b.use_on(2, -60, 4))
        p.wait(2)
        p.same(f"campfire {what}", "data get block 2 -60 4 CookingTotalTimes")
        until = [now(x) + 20 for x in p.s]
        while any(now(x) < t for x, t in zip(p.s, until)):
            p.wait(1)
        p.same(f"campfire {what} done", "data get entity @e[type=item,limit=1] Item")


def lists(data):
    """The lists of items an update_recipes packet begins with, whose order is by chance, and what
    comes after them."""
    count, i = rvi(data, 0)
    out = {}
    for _ in range(count):
        n, i = rvi(data, i)
        name, i = data[i:i + n].decode(), i + n
        n, i = rvi(data, i)
        items = []
        for _ in range(n):
            it, i = rvi(data, i)
            items.append(it)
        out[name] = sorted(items)
    return out, data[i:]


def book(p):
    """What the client is told of the recipes. Gives the number of each one's first entry."""
    told = [[], []]
    for s, out in zip(p.s, told):
        plain = s.b.on_packet

        def heard(pid, data, plain=plain, out=out):
            if pid in (76, 77, 137):
                out.append((pid, lists(bytes(data)) if pid == 137 else bytes(data)))
            plain(pid, data)
        s.b.on_packet = heard
    p.do("reload")
    p.wait(60)
    assert all(told), "the data pack did not load"
    entries = {}
    for r in RECIPES:
        before = len(told[0])
        p.do(f"recipe give {NAME} g:{r}")
        p.wait(2)
        if len(told[0]) > before:
            entries[r] = rvi(told[0][-1][1], rvi(told[0][-1][1], 0)[1])[0]
    v, f = told
    print(f"{len(v)} and {len(f)} packets about recipes, {sum(len(d[-1]) if p == 137 else len(d) for p, d in v)} and {sum(len(d[-1]) if p == 137 else len(d) for p, d in f)} bytes")
    for i, (a, b) in enumerate(zip(v, f)):
        if a != b:
            p.differ += 1
            if a[0] == b[0] == 137:
                print(f"packet {i} (137)", *(f"\n    {k}: vanilla {w}, flint {b[1][0].get(k)}" for k, w in a[1][0].items() if w != b[1][0].get(k)), "" if a[1][1] == b[1][1] else "\n    what the stonecutter makes")
                continue
            at = next((k for k, (x, y) in enumerate(zip(a[1], b[1])) if x != y), min(len(a[1]), len(b[1])))
            print(f"packet {i} ({a[0]}, {b[0]}; {len(a[1])}, {len(b[1])} bytes) differs at {at}\n    vanilla {a[1][max(0, at - 20):at + 40]}\n    flint   {b[1][max(0, at - 20):at + 40]}")
    p.differ += len(v) != len(f)
    return entries


def from_book(p, entries):
    """Recipes clicked in the book of a crafting table."""
    p.do(f"recipe give {NAME} *")
    for (recipe, *things), most in ((b, m) for b in BOOK_CLICKS for m in (0, 1)):
        p.begin()
        p.do("setblock 2 -60 4 crafting_table", *(f"item replace entity {NAME} container.{9 + i} with {t}" for i, t in enumerate(things)))
        p.wait(2)
        p.both(lambda b: b.use_on(2, -60, 4))
        p.wait(4)
        p.both(lambda b: b.send(PLACE_RECIPE, vi(b.window) + vi(entries[recipe]) + bytes([most])))
        p.wait(3)
        p.both(lambda b: b.click(0, 0, 1))
        p.wait(3)
        p.both(lambda b: b.close())
        p.wait(3)
        p.same(f"book {recipe}{' (most)' * most} of {', '.join(things)}", f"data get entity {NAME} Inventory")


def pack(world):
    root = os.path.join(world, "datapacks", "recipes")
    files = {**{f"recipe/{k}": v for k, v in RECIPES.items()}, **{f"tags/{k}": {"values": v} for k, v in TAGS.items()}}
    for name, v in files.items():
        path = os.path.join(root, "data", "g", name + ".json")
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            json.dump(v, f)
    with open(os.path.join(root, "pack.mcmeta"), "w") as f:
        json.dump({"pack": {"min_format": 82, "max_format": 200, "description": "recipes"}}, f)


def main():
    a = sys.argv[1:7]
    pack(a[2])
    pack(a[5])
    p = Kitchen(a)
    p.do("reload")
    p.wait(60)
    p.stand(2.5, -60.0, 2.5)
    p.do("gamerule spawn_mobs false", f"recipe take {NAME} *", f"gamemode survival {NAME}")
    p.wait(10)
    entries = book(p)
    from_book(p, entries)
    blocks(p, "crafter", GRIDS, crafter, [8], lambda x, y, z: f"data get block {x + 1} {y} {z} Items")
    for name, t in list(GRIDS.items()):  # (What is left in the grid.)
        i = list(GRIDS).index(name)
        p.same(f"crafter {name}, left", f"data get block {5 + 3 * (i % 8)} -60 {5 + 3 * (i // 8)} Items")
    blocks(p, "furnace", FURNACES, lambda t, x, y, z: (f"setblock {x} {y} {z} {t[0]}{{Items:[{item(t[1] + f' {t[2]}', 0)},{item('coal', 1)}]}}",), [1, 1, 5, 1, 3, 20], lambda x, y, z: f"data get block {x} {y} {z}")
    blocks(p, "brew", BREWS, lambda t, x, y, z: (f"setblock {x} {y} {z} brewing_stand{{Fuel:20b,Items:[{item(t[0], 0)},{item(t[0], 2)},{item(t[1] + ' 2' if '[' not in t[1] else t[1], 3)}]}}",), [2, 410], lambda x, y, z: f"data get block {x} {y} {z}")
    tables(p)
    p.begin()
    print(f"{p.asked} looks, {p.told} with something in them, {p.differ} differ")
    sys.exit(p.differ > 0)


if __name__ == "__main__":
    main()
