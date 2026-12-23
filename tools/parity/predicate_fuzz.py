#!/usr/bin/env python3
"""Random predicates: do Flint and vanilla find the same entities by them?

    predicate_fuzz.py <vanilla rcon port> <vanilla world folder> <flint rcon port> <flint world folder>
                      [-n PREDICATES] [-s SEED] [-m HOW MANY TO PRINT] [-o PREDICATE] [-v]

Both servers run flat worlds with RCON (password "parity"). About fifty entities of many kinds
are set up on both, each on, in or under blocks of its own, with random equipment, effects,
passengers, variants and data. Then a data pack with random predicates goes into both worlds:
conditions about the entity, what it wears, holds and carries, where it stands, what it rides,
numbers, all of them nested. For each the server is asked which of the entities it holds for.
The clock and the world stand still meanwhile. (Predicates about players: player_conditions.py.)
"""

import argparse
import json
import pathlib
import random
import re
import shutil
import sys
import time

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from vanilla_run import Rcon  # noqa: E402

UNDER = "stone gold_block oak_log[axis=x] soul_sand magma_block furnace{CustomName:'f',Items:[{id:coal,count:3,Slot:1b}]} barrel{Items:[{id:apple,count:2,Slot:0b}]} ice farmland[moisture=7] campfire[lit=true] oak_stairs[half=top] slime_block white_wool honey_block".split()
IN = "air air air cobweb short_grass light[level=7] light[level=12] water water[level=3] lava candle[lit=true,candles=3] oak_slab[type=bottom] oak_slab[waterlogged=true] redstone_torch powder_snow snow[layers=3] rail[shape=east_west] cake[bites=2]".split()
MOBS = "pig cow sheep zombie husk skeleton pillager vindicator witch slime magma_cube horse wolf cat villager zombie_villager rabbit fox axolotl parrot armor_stand bogged iron_golem copper_golem snow_golem mooshroom frog chicken llama strider nautilus".split()
OTHERS = "item chest_minecart minecart oak_boat item_frame marker block_display tnt falling_block end_crystal interaction area_effect_cloud arrow experience_orb".split()
EFFECTS = "speed slowness strength invisibility glowing regeneration water_breathing fire_resistance luck".split()
ITEMS = """diamond_sword{damage:100} diamond_sword{enchantments:{sharpness:3,looting:1}} iron_sword stick{custom_name:"n"} stick{custom_data:{a:1,b:[1,2]}} apple bow{enchantments:{power:5},damage:20}
leather_helmet{dyed_color:255} iron_chestplate{trim:{material:"gold",pattern:"coast"}} diamond_boots{enchantments:{protection:2},damage:5,repair_cost:3} shield{banner_patterns:[{pattern:"creeper",color:"red"}]}
potion{potion_contents:{potion:"swiftness"}} potion{potion_contents:{custom_effects:[{id:"speed",duration:100,amplifier:2}]}} enchanted_book{stored_enchantments:{mending:1}}
firework_rocket{fireworks:{flight_duration:2,explosions:[{shape:"star",colors:[I;255],has_trail:true},{shape:"burst"}]}} firework_star{firework_explosion:{shape:"creeper",has_twinkle:true}}
written_book{written_book_content:{title:"t",author:"a",pages:["1","2"],generation:1}} writable_book{writable_book_content:{pages:["w","w","x"]}} goat_horn{instrument:"ponder_goat_horn"} music_disc_cat
bundle{bundle_contents:[{id:"stick",count:3},{id:"apple",count:2},{id:"stick",count:1}]} white_shulker_box{container:[{slot:0,item:{id:"egg",count:9}},{slot:5,item:{id:"stick",count:1}}]}
iron_sword{attribute_modifiers:[{type:"luck",id:"a:b",amount:2.5,operation:"add_value",slot:"mainhand"},{type:"armor",id:"a:c",amount:-1,operation:"add_value"}]} dirt{max_stack_size:5,rarity:"epic"} stick{unbreakable:{},lore:["l"]}""".split()
ENCHANTS = "sharpness looting power protection mending".split()


class Zoo:
    """What stands about: the commands that make it."""

    def __init__(self, rng):
        self.r = r = rng
        self.lines = []
        for i in range(52):
            x, z = (i % 13) * 4 - 24, (i // 13) * 4 + 8
            self.lines.append(f"fill {x - 1} -62 {z - 1} {x + 1} -57 {z + 1} air")
            self.lines.append(f"fill {x - 1} -62 {z - 1} {x + 1} -61 {z + 1} stone")
            self.lines.append(f"fill {x - 1} -60 {z - 1} {x + 1} -59 {z + 1} glass")
            under, inside = r.choice(UNDER), r.choice(IN)
            self.lines += [f"setblock {x} -61 {z} {under}", f"setblock {x} -60 {z} air", f"setblock {x} -59 {z} air", f"setblock {x} -60 {z} {inside} strict"]
            if r.random() < 0.2:
                self.lines.append(f"setblock {x} -57 {z} stone")
            kind = r.choice(MOBS) if i % 4 else r.choice(OTHERS)
            up = r.choice([0, 0, 0, 0.0625, 0.5, 1.25])
            self.lines.append(f"summon {kind} {x + 0.5} {-60 + up} {z + 0.5} {self.body(kind, i)}")
            tag = f"@e[tag=n{i},limit=1]"
            for o in ("pa", "pb"):
                if r.random() < 0.6:
                    self.lines.append(f"scoreboard players set {tag} {o} {r.randint(-3, 9)}")
            if r.random() < 0.4:
                self.lines.append(f"team join {r.choice(['pred', 'pblue'])} {tag}")

    def item(self):
        name, _, data = self.r.choice(ITEMS).partition("{")
        return "{id:%s,count:%d%s}" % (name, self.r.choice([1, 1, 2, 5]), ",components:{" + data if data else "")

    def body(self, kind, i, deep=1):
        r = self.r
        out = ["NoAI:1b", "NoGravity:1b", "Invulnerable:1b", "PersistenceRequired:1b", "Silent:1b", f"Rotation:[{r.choice([0, 90, 45])}f,0f]"]
        out.append("Tags:[%s]" % ",".join([f'"n{i}{"" if deep else "r"}"', "zoo"] + [t for t in ("a", "b", "c") if r.random() < 0.4]))
        if r.random() < 0.3:
            out.append(f"CustomName:{r.choice(['Bob', 'Ann'])}")
        if r.random() < 0.15:
            out.append("Glowing:1b")
        if r.random() < 0.15:
            out.append("HasVisualFire:1b")
        if kind in MOBS:
            if r.random() < 0.6:
                slots = r.sample("head chest legs feet mainhand offhand body saddle".split(), r.randint(1, 4))
                out.append("equipment:{%s}" % ",".join(f"{s}:{self.item()}" for s in slots))
            if r.random() < 0.4:
                out.append("active_effects:[%s]" % ",".join(
                    "{id:%s,duration:%d,amplifier:%db%s}" % (e, r.choice([-1, -1, 100000]), r.randint(0, 3), r.choice(["", ",ambient:1b", ",show_particles:0b"])) for e in r.sample(EFFECTS, r.randint(1, 3))))
            if r.random() < 0.3:
                out.append("Age:-10000" if kind not in ("zombie", "husk", "zombie_villager") else "IsBaby:1b")
        out += {
            "slime": [f"Size:{r.randint(0, 3)}"], "magma_cube": [f"Size:{r.randint(0, 3)}"], "sheep": [f"Sheared:{r.randint(0, 1)}b", f"Color:{r.randint(0, 15)}b"],
            "pillager": [f"PatrolLeader:{r.randint(0, 1)}b"], "horse": [f"Variant:{r.choice([0, 1, 258, 1030])}"], "snow_golem": [f"Pumpkin:{r.randint(0, 1)}b"], "bogged": [f"sheared:{r.randint(0, 1)}b"],
            "villager": ['VillagerData:{type:"%s",profession:"%s",level:%d}' % (r.choice(["plains", "desert"]), r.choice(["none", "farmer"]), r.randint(1, 3))],
            "zombie_villager": ['VillagerData:{type:"snow",profession:"cleric",level:2}'],
            "wolf": [f"CollarColor:{r.randint(0, 15)}b", f'variant:"{r.choice(["pale", "ashen"])}"'], "cat": [f'variant:"{r.choice(["tabby", "siamese"])}"'], "rabbit": [f"RabbitType:{r.randint(0, 5)}"],
            "fox": [f"Type:{r.choice(['red', 'snow'])}"], "axolotl": [f"Variant:{r.randint(0, 4)}"], "parrot": [f"Variant:{r.randint(0, 4)}"], "mooshroom": [f"Type:{r.choice(['red', 'brown'])}"],
            "pig": [f'variant:"{r.choice(["cold", "warm"])}"'], "cow": [f'variant:"{r.choice(["cold", "temperate"])}"'], "chicken": [f'variant:"{r.choice(["cold", "warm"])}"'], "frog": [f'variant:"{r.choice(["cold", "warm"])}"'],
            "llama": [f"Variant:{r.randint(0, 3)}", "Strength:3"], "copper_golem": ["weather_state:exposed"],
            "item": [f"Item:{self.item()}", "Age:-32768"], "chest_minecart": ["Items:[%s]" % ",".join(f"{{Slot:{s}b,{self.item()[1:]}" for s in r.sample(range(27), r.randint(0, 5)))],
            "item_frame": [f"Item:{self.item()}", "Fixed:1b", "Facing:1b"], "tnt": ["fuse:20000"], "falling_block": ["Time:1", "BlockState:{id:sand}", "CancelDrop:1b"], "interaction": ["width:1f"],
            "area_effect_cloud": ["Duration:1000000", "Radius:2f"], "arrow": ["pickup:0b"], "experience_orb": ["Value:5", "Age:-32768"], "armor_stand": [f"Small:{r.randint(0, 1)}b"],
        }.get(kind, [])
        if deep and r.random() < 0.25 and kind not in ("item_frame", "area_effect_cloud", "marker"):
            rider = r.choice(MOBS)
            out.append("Passengers:[{id:%s,%s]" % (rider, self.body(rider, i, 0)[1:]))
        return "{%s}" % ",".join(out)


class Predicates:
    def __init__(self, rng):
        self.r = rng

    def pick(self, *options):
        return self.r.choice(options)

    def some(self, parts, most=2):
        """A few of the named parts, each made only if it is taken."""
        n = min(self.r.randint(1, most), len(parts))
        return {k: parts[k]() for k in self.r.sample(list(parts), n)}

    def span(self, *values):
        a, b = sorted(self.r.choices(values, k=2))
        return self.pick(a, {"min": a}, {"max": b}, {"min": a, "max": b}, {})

    def yes(self):
        return self.r.random() < 0.5

    def listed(self, test, *sizes):
        """`CollectionPredicate`."""
        return self.some({
            "contains": lambda: [test() for _ in range(self.r.randint(0, 2))],
            "count": lambda: [{"test": test(), "count": self.span(0, 1, 2)} for _ in range(self.r.randint(0, 2))],
            "size": lambda: self.span(*(sizes or (0, 1, 2, 3))),
        })

    def effect(self):
        return self.some({"amplifier": lambda: self.span(0, 1, 2, 3), "duration": lambda: self.span(-1, 0, 50, 200000), "ambient": self.yes, "visible": self.yes})

    def data(self):
        return self.pick("{a:1}", {"a": 1}, "{b:[1]}", {"b": []}, "{}", "{a:1b}")

    def tests(self):
        """`predicates` of an item or an entity: what is asked of its components."""
        p = self.pick
        boom = lambda: self.some({"shape": lambda: p("star", "burst", "creeper"), "has_trail": self.yes, "has_twinkle": self.yes})  # noqa: E731
        return self.some({
            "damage": lambda: self.some({"durability": lambda: self.span(100, 1000, 1461), "damage": lambda: self.span(0, 5, 20, 100)}),
            "enchantments": lambda: [self.some({"enchantments": lambda: p(*ENCHANTS, ["sharpness", "power"], "#minecraft:tradeable"), "levels": lambda: self.span(1, 2, 3, 5)}) for _ in range(p(0, 1, 1, 2))],
            "stored_enchantments": lambda: [{"enchantments": p("mending", "sharpness")}],
            "potion_contents": lambda: self.some({"potions": lambda: p("swiftness", ["awkward", "swiftness"]), "effects": lambda: self.listed(lambda: {"speed": self.effect()})}),
            "custom_data": self.data,
            "container": lambda: {"items": self.listed(self.item)},
            "bundle_contents": lambda: {"items": self.listed(self.item)},
            "firework_explosion": boom,
            "fireworks": lambda: self.some({"explosions": lambda: self.listed(boom), "flight_duration": lambda: self.span(1, 2, 3)}),
            "writable_book_content": lambda: {"pages": self.listed(lambda: p("w", "x", "y"))},
            "written_book_content": lambda: self.some({"pages": lambda: self.listed(lambda: p("1", "3")), "author": lambda: p("a", "b"), "title": lambda: "t", "generation": lambda: self.span(0, 1, 2), "resolved": self.yes}),
            "attribute_modifiers": lambda: {"modifiers": self.listed(lambda: self.some({"attribute": lambda: p("luck", "armor"), "id": lambda: p("a:b", "a:c"), "amount": lambda: self.span(-1, 0, 2.5), "operation": lambda: "add_value", "slot": lambda: p("any", "mainhand")}))},
            "trim": lambda: self.some({"material": lambda: p("gold", "iron"), "pattern": lambda: p("coast", ["coast", "wild"])}),
            "jukebox_playable": lambda: p({}, {"song": "cat"}, {"song": "13"}),
            "villager/variant": lambda: p("plains", ["desert", "snow"]),
            "max_stack_size": dict, "custom_name": dict, "unbreakable": dict, "food": dict, "dyed_color": dict,
        })

    def exact(self):
        """`components`: values that have to be the same."""
        p = self.pick
        return self.some({
            "damage": lambda: p(0, 5, 100), "max_stack_size": lambda: p(1, 5, 64), "rarity": lambda: p("common", "epic"), "custom_name": lambda: p("n", {"text": "n"}, "Bob"), "dyed_color": lambda: p(255, 1),
            "enchantments": lambda: p({}, {"sharpness": 3, "looting": 1}, {"power": 5}), "custom_data": lambda: p("{a:1,b:[1,2]}", {"a": 1, "b": [1, 2]}), "repair_cost": lambda: p(0, 3), "lore": lambda: p([], ["l"]),
            "unbreakable": dict, "potion_contents": lambda: {"potion": "swiftness"}, "instrument": lambda: "ponder_goat_horn",
        })

    def of_body(self):
        """Components of entities: their variants."""
        p = self.pick
        return self.some({
            "villager/variant": lambda: p("plains", "desert", "snow"), "wolf/variant": lambda: p("pale", "ashen"), "wolf/collar": lambda: p("red", "blue", "white"), "cat/variant": lambda: p("tabby", "siamese"),
            "fox/variant": lambda: p("red", "snow"), "pig/variant": lambda: p("cold", "warm"), "cow/variant": lambda: p("cold", "temperate"), "chicken/variant": lambda: "cold", "frog/variant": lambda: p("cold", "warm"),
            "sheep/color": lambda: p("white", "red", "black", "lime"), "horse/variant": lambda: p("white", "creamy"), "llama/variant": lambda: p("creamy", "brown"), "parrot/variant": lambda: p("red_blue", "blue"),
            "axolotl/variant": lambda: p("lucy", "wild"), "mooshroom/variant": lambda: p("red", "brown"), "rabbit/variant": lambda: p("brown", "white"), "custom_name": lambda: p("Bob", "Ann"),
        }, 1)

    def item(self):
        p = self.pick
        return self.some({
            "items": lambda: p("minecraft:stick", "minecraft:diamond_sword", "#minecraft:swords", ["minecraft:stick", "minecraft:apple"], "#minecraft:foot_armor"), "count": lambda: self.span(0, 1, 2, 5),
            "predicates": self.tests, "components": self.exact,
        })

    def place(self):
        p, axis = self.pick, lambda *v: (lambda: self.span(*v))
        return self.some({
            "position": lambda: self.some({"x": axis(-24, -8, 0.5, 8), "y": axis(-61, -60, -59.5, -59), "z": axis(8, 12.5, 16, 24)}),
            "biomes": lambda: p("plains", "#minecraft:is_forest", ["plains", "desert"]), "dimension": lambda: p("overworld", "the_nether"), "smokey": self.yes, "light": lambda: {"light": self.span(0, 7, 12, 14, 15)},
            "block": lambda: self.some({
                "blocks": lambda: p("air", "light", "furnace", "#minecraft:logs", ["candle", "water", "oak_slab"], "campfire", "snow"),
                "state": lambda: self.some({"level": lambda: p("7", "3", {"min": "3", "max": "12"}), "lit": lambda: p("true", "false"), "axis": lambda: "x", "layers": lambda: {"max": "3"}, "half": lambda: "top", "waterlogged": lambda: "true"}, 1),
                "nbt": lambda: p("{CustomName:'f'}", "{Items:[{id:'minecraft:apple'}]}", "{}"),
                "components": lambda: p({"custom_name": "f"}, {"max_stack_size": 64}), "predicates": lambda: {"container": {"items": self.listed(self.item)}},
            }),
            "fluid": lambda: self.some({"fluids": lambda: p("water", "lava", "#minecraft:water", ["lava", "empty"], "empty"), "state": lambda: p({"falling": "false"}, {"level": "5"}, {"level": {"min": "1"}}, {"level": "8"})}),
            "can_see_sky": self.yes,
        })

    def entity(self, deep=2):
        p = self.pick
        parts = {
            "entity_type": lambda: p(*MOBS, "#minecraft:raiders", "#minecraft:undead", ["pig", "cow", "sheep"], "#minecraft:skeletons"),
            "location": self.place, "stepping_on": self.place, "movement_affected_by": self.place,
            "distance": lambda: self.some({k: lambda: self.span(0, 1, 5, 20) for k in ("x", "y", "z", "horizontal", "absolute")}),
            "movement": lambda: self.some({k: lambda: self.span(-1, 0, 0.1, 1) for k in ("x", "y", "z", "speed", "horizontal_speed", "vertical_speed", "fall_distance")}),
            "effects": lambda: {e: self.effect() if self.r.random() < 0.7 else {} for e in self.r.sample(EFFECTS, p(1, 1, 2))},
            "nbt": lambda: p("{NoAI:1b}", "{Tags:['a']}", {"Tags": ["b", "c"]}, "{CustomName:'Bob'}", "{Items:[]}", "{Size:1}", {"Size": 1}, "{equipment:{mainhand:{id:'minecraft:stick'}}}", "{active_effects:[{id:'minecraft:speed'}]}"),
            "flags": lambda: self.some({"is_" + k: self.yes for k in "on_ground on_fire sneaking sprinting swimming flying baby in_water fall_flying".split()}),
            "equipment": lambda: self.some({k: self.item for k in "head chest legs feet body saddle mainhand offhand".split()}),
            "slots": lambda: {p("weapon.mainhand", "weapon.*", "armor.*", "container.*", "contents", "armor.chest", "saddle", "container.3", "mob.inventory.*"): self.item()},
            "team": lambda: p("pred", "pblue", "none"),
            "entity_tags": lambda: self.some({k: lambda: self.r.sample(["a", "b", "c", "zoo"], self.r.randint(0, 2)) for k in ("any_of", "all_of", "none_of")}),
            "components": lambda: self.of_body() if self.r.random() < 0.8 else self.exact(),
            "predicates": self.tests,
            "type_specific/cube_mob": lambda: {"size": self.span(1, 2, 3, 4)},
            "type_specific/raider": lambda: self.some({"has_raid": self.yes, "is_captain": self.yes}),
            "type_specific/sheep": lambda: {"sheared": self.yes()},
        }
        if deep:
            for k in ("vehicle", "passenger", "targeted_entity"):
                parts[k] = lambda: self.entity(deep - 1)
        return {"minecraft:" + k: v for k, v in self.some(parts, 3 if deep == 1 else 2).items()}

    def number(self):
        r = self.r
        return self.pick(
            r.randint(-3, 9),
            {"type": "score", "target": "this", "score": "pa", "fallback": r.randint(-3, 3)},
            {"type": "score", "target": "this", "score": "pb"},
            {"type": "add", "inputs": [{"type": "score", "target": "this", "score": "pa", "fallback": 1}, r.randint(-2, 2)]},
            {"type": "conditional", "condition": self.condition(0), "on_true": r.randint(0, 5), "on_false": r.randint(-3, 3)},
        )

    def condition(self, deep=2):
        r = self.r
        if deep and r.random() < 0.3:
            return self.pick(
                lambda: {"type": "any_of", "terms": [self.condition(deep - 1) for _ in range(r.randint(0, 3))]},
                lambda: {"type": "all_of", "terms": [self.condition(deep - 1) for _ in range(r.randint(0, 3))]},
                lambda: {"type": "inverted", "term": self.condition(deep - 1)},
            )()
        way = r.random()
        if way < 0.72:
            return {"type": "entity_properties", "entity": "this", "predicate": self.entity()}
        if way < 0.88:
            return {"type": "location_check", "predicate": self.place(), **{k: r.randint(-1, 1) for k in ("offsetX", "offsetY", "offsetZ") if r.random() < 0.3}}
        if way < 0.94:
            return {"type": "entity_scores", "entity": "this", "scores": {self.pick("pa", "pb"): self.pick({"min": self.number()}, {"max": self.number()}, r.randint(-3, 9))}}
        return {"type": "int_value_check", "value": self.number() if deep else 1, "test": self.pick({"min": r.randint(-2, 4)}, {"max": r.randint(0, 5)})}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("vanilla", type=int)
    p.add_argument("vanilla_world")
    p.add_argument("flint", type=int)
    p.add_argument("flint_world")
    p.add_argument("-n", type=int, default=400)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-m", type=int, default=8)
    p.add_argument("-o", type=int, default=-1, help="only this predicate")
    p.add_argument("-v", action="store_true")
    a = p.parse_args()
    zoo = Zoo(random.Random(f"zoo {a.s}"))
    asked = [Predicates(random.Random(f"{a.s} {i}")).condition() for i in range(a.n)]
    for world in (a.vanilla_world, a.flint_world):
        d = pathlib.Path(world) / "datapacks" / "predfuzz"
        if d.exists():
            shutil.rmtree(d)
        f = d / "data" / "predfuzz" / "predicate"
        f.mkdir(parents=True)
        (d / "pack.mcmeta").write_text(json.dumps({"pack": {"description": "predicate_fuzz.py", "min_format": 100, "max_format": 9999}}))
        for i, t in enumerate(asked):
            (f / f"p{i}.json").write_text(json.dumps(t))
    servers = [Rcon(a.vanilla, "parity"), Rcon(a.flint, "parity")]
    for s in servers:
        for c in ("tick unfreeze", "forceload add -32 0 31 31", "execute as @e[tag=zoo,type=slime] run data merge entity @s {Size:0}", "execute as @e[tag=zoo,type=magma_cube] run data merge entity @s {Size:0}", "kill @e[tag=zoo]", "time set midnight", "weather clear", "gamerule random_tick_speed 0", "gamerule mob_griefing false",
                  "scoreboard objectives add pa dummy", "scoreboard objectives add pb dummy", "team add pred", "team add pblue", "reload"):
            s.cmd(c)
    time.sleep(3)
    for s in servers:
        s.cmd('datapack enable "file/predfuzz"')
        s.cmd("kill @e[type=item]")
        for c in zoo.lines:
            said = s.cmd(c)
            if a.v and s is servers[0] and re.search("<--|Unable|Could not|No entity", said):
                print(c, "\n  ", said)
    time.sleep(1.5)
    for s in servers:
        s.cmd("tick freeze")
    time.sleep(0.5)
    there = [s.cmd("execute if entity @e[tag=zoo]") for s in servers]
    differ = telling = 0
    for i, t in enumerate(asked):
        if a.o not in (-1, i):
            continue
        said = []
        for s in servers:
            found = s.cmd(f"execute as @e[tag=zoo,predicate=predfuzz:p{i}] run data get entity @s Tags[0]")
            said.append(sorted(re.findall(r'"(n\d+r?)"', found)) or [found[:200]])
        telling += said[0][0].startswith("n") and len(said[0]) < 50
        if a.v:
            print(i, said[0])
        if said[0] != said[1]:
            differ += 1
            if differ <= a.m:
                v, f = map(set, said)
                if v == f:
                    print(said)
                print(f"--- p{i} {json.dumps(t)}\n  only vanilla: {' '.join(sorted(v - f))}\n  only flint:   {' '.join(sorted(f - v))}")
                one = sorted(v ^ f or v)[0]
                line = next((x for x in zoo.lines if f'"{one}"' in x and x.startswith("summon")), "")
                print(f"  {one}: {line}\n      on {next((x for n, x in enumerate(zoo.lines) if line and zoo.lines.index(line) - n in (2, 3, 4, 5) and '-61' in x and x.startswith('setblock')), '')}")
    for s in servers:
        s.cmd("tick unfreeze")
    print(f"{' / '.join(there)}. {len(asked)} predicates ({telling} of them hold for some), {differ} with another result")
    sys.exit(differ > 0)


if __name__ == "__main__":
    main()
