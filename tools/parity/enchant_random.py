#!/usr/bin/env python3
"""Random enchantments: do they do the same on Flint and on vanilla?

    enchant_random.py pack <world folder> [-n ENCHANTMENTS] [-s SEED]
    enchant_random.py play <vanilla port> <its rcon> <flint port> <its rcon> [-n N] [-s SEED] [-m HOW MANY TO PRINT] [-o ENCHANTMENT] [-v]

`pack` writes the data pack "enchrand": N enchantments with random effects of nearly every
kind, numbers that go by the level in every way, and random conditions about who is hurt, who
hurts them, how and where. It has to be there when the world is made (`initial-enabled-packs`).

`play` (the same -n and -s): a client on each server, and for each enchantment a scene in a
world that stands still. A mob wears it, or the player has it on their weapon, or both. The mob
is looked at, hurt in several ways, struck by the player, who then
starts to dig, and shot; then the player wears the thing and is hurt; last the mob is killed.
After each step everything about the mob, the player's health and tool, the blocks and
entities around and the functions that ran is compared. A scene that differs is played once
more: only what differs twice counts. (Those with an own say in chance are left to
tools/enchantfx_bot.py.)

Both servers: flat worlds, RCON (password "parity"), online mode off, pause when empty off.
"""

import argparse
import concurrent.futures
import json
import os
import random
import re
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot  # noqa: E402
from javabot import pos_long, rvi, vi  # noqa: E402
from loot_fuzz import in_order  # noqa: E402
from predicate_fuzz import Predicates  # noqa: E402
from vanilla_run import Rcon  # noqa: E402

NAME = "Ann"
BLOCKS = "stone dirt grass_block gold_block oak_log[axis=y] furnace[lit=false,facing=north] redstone_lamp[lit=false]".split()
MADE = "gold_block moss_block glass".split()
WEAPONS = "iron_sword diamond_axe trident iron_pickaxe stick mace golden_hoe".split()
WORN = {"head": "iron_helmet", "chest": "diamond_chestplate", "legs": "golden_leggings", "feet": "leather_boots", "mainhand": "iron_shovel", "offhand": "shield"}
VICTIMS = "zombie husk skeleton pig cow iron_golem spider villager piglin".split()
HARMS = "generic fall on_fire mob_attack magic arrow freeze lightning_bolt thorns cactus explosion lava out_of_world wither".split()
ATTRIBUTES = "max_health armor armor_toughness attack_damage movement_speed knockback_resistance scale luck step_height explosion_knockback_resistance".split()


class Enchantments:
    """One random enchantment; `self.p` makes conditions about entities and places."""

    def __init__(self, rng, notes):
        self.r, self.p, self.notes = rng, Predicates(rng), notes

    def pick(self, *options):
        return self.r.choice(options)

    # ----- numbers by the level

    def per(self, *values, deep=2):
        r = self.r
        values = values or (0, 0.5, 1, 2, -1, 3, 0.1)
        if not deep or r.random() < 0.4:
            return r.choice(values)
        sub = lambda: self.per(*values, deep=deep - 1)  # noqa: E731
        return self.pick(
            lambda: {"type": "linear", "base": r.choice(values), "per_level_above_first": r.choice((0, 0.5, 1, -0.25, 1.3))},
            lambda: {"type": "clamped", "value": sub(), "min": 0.5, "max": self.pick(1, 2.5, 4)},
            lambda: {"type": "fraction", "numerator": sub(), "denominator": sub()},
            lambda: {"type": "levels_squared", "added": r.choice(values)},
            lambda: {"type": "exponent", "base": self.pick(0.5, 2, 1.1), "power": sub()},
            lambda: {"type": "lookup", "values": [r.choice(values) for _ in range(r.randint(0, 3))], "fallback": sub()},
        )()

    def near(self, *values):
        """The same for a radius: vanilla's server stands still for 20 seconds over a disk of a thousand blocks."""
        return {"type": "clamped", "value": self.per(*values), "min": 0, "max": 6}

    def change(self, deep=1):
        """`EnchantmentValueEffect`."""
        kinds = [
            lambda: {"type": "add", "value": self.per()},
            lambda: {"type": "multiply", "factor": self.per(0, 0.5, 1, 1.5, 2)},
            lambda: {"type": "set", "value": self.per(0, 1, 2.5, 7)},
            lambda: {"type": "remove_binomial", "chance": self.pick(0, 1)},
            lambda: {"type": "exponential", "base": self.pick(0.5, 1.2, 2), "exponent": self.per(0, 1, -1, 2)},
        ]
        if deep:
            kinds.append(lambda: {"type": "all_of", "effects": [self.change(0) for _ in range(self.r.randint(1, 3))]})
        return self.r.choice(kinds)()

    # ----- conditions

    def when(self, about, deep=1):
        """`about`: who there is to ask about."""
        r, p = self.r, self.p
        ways = [
            lambda: {"type": "random_chance", "chance": {"type": "enchantment_level", "amount": self.pick(0, 1, {"type": "linear", "base": 0, "per_level_above_first": 1})}},
            lambda: {"type": "float_value_check", "value": {"type": "enchantment_level", "amount": self.per()}, "test": self.pick({"min": 1}, {"max": 1.5}, 2)},
        ]
        if "item" in about:
            ways.append(lambda: {"type": "match_tool", "predicate": p.item()})
        else:
            who = self.pick(*about)
            ways += [
                lambda: {"type": "entity_properties", "entity": who, "predicate": p.entity(1)},
                lambda: {"type": "entity_properties", "entity": who, "predicate": {"minecraft:entity_type": self.pick(*VICTIMS, "player", "#minecraft:undead", ["player", "pig", "zombie"])}},
                lambda: {"type": "entity_properties", "entity": who, "predicate": {"minecraft:equipment": {self.pick("mainhand", "chest", "head"): {"items": self.pick(*["minecraft:" + w for w in WEAPONS], "#minecraft:swords")}}}},
                lambda: {"type": "location_check", "predicate": p.place()},
                lambda: {"type": "location_check", "offsetY": -1, "predicate": {"block": {"blocks": self.pick("stone", ["stone", "dirt", "grass_block"], "#minecraft:logs")}}},
                lambda: {"type": "weather_check", "raining": p.yes()},
            ]
        if "attacker" in about:
            tag = lambda: {"id": "#minecraft:" + self.pick("bypasses_armor", "is_fire", "is_fall", "is_player_attack", "is_projectile", "bypasses_enchantments", "no_knockback"), "expected": p.yes()}  # noqa: E731
            harm = lambda: {"type": "damage_source_properties", "predicate": p.some({"tags": lambda: [tag() for _ in range(r.randint(1, 2))], "is_direct": p.yes, "source_entity": lambda: p.entity(0), "direct_entity": lambda: {"minecraft:entity_type": self.pick("player", "arrow", "zombie")}})}  # noqa: E731
            ways += [harm, harm, harm]
        if deep and r.random() < 0.25:
            return self.pick(
                lambda: {"type": "any_of", "terms": [self.when(about, 0) for _ in range(r.randint(1, 2))]},
                lambda: {"type": "all_of", "terms": [self.when(about, 0) for _ in range(r.randint(0, 2))]},
                lambda: {"type": "inverted", "term": self.when(about, 0)},
            )()
        return r.choice(ways)()

    def with_condition(self, effect, about):
        return {"effect": effect, **({"requirements": self.when(about)} if self.r.random() < 0.6 else {})}

    # ----- what happens

    def note(self):
        self.notes.append(None)
        return {"type": "run_function", "function": f"enchrand:l{len(self.notes) - 1}"}

    def attribute(self, i):
        return {"id": f"enchrand:a{i}", "attribute": self.pick(*ATTRIBUTES), "amount": self.per(), "operation": self.pick("add_value", "add_multiplied_base", "add_multiplied_total")}

    def act(self, here=False, deep=1):
        """`EnchantmentEntityEffect`, or one of a place."""
        r = self.r
        same = lambda k, v: {f"min_{k}": v, f"max_{k}": v}  # noqa: E731
        offset = lambda: [r.randint(-1, 1), r.randint(-1, 1), r.randint(-1, 1)]  # noqa: E731
        state = lambda: {"id": "minecraft:" + self.pick(*MADE)}  # noqa: E731
        only = lambda: {"predicate": self.pick({"type": "matching_blocks", "blocks": ["minecraft:air", "minecraft:stone"]}, {"type": "matching_blocks", "blocks": "minecraft:dirt", "offset": [0, -1, 0]}, {"type": "replaceable"}, {"type": "solid"})} if r.random() < 0.6 else {}  # noqa: E731
        kinds = [
            self.note, self.note,
            lambda: {"type": "apply_mob_effect", "to_apply": self.pick("speed", "glowing", "absorption", "wither"), **same("duration", self.per(1, 5, 0.5, 30)), **same("amplifier", self.per(0, 1, 2, 0.5))},
            lambda: {"type": "damage_entity", **same("damage", self.per(1, 2.5, 4)), "damage_type": "minecraft:" + self.pick("magic", "thorns", "generic", "on_fire")},
            lambda: {"type": "ignite", "duration": self.per(0, 1, 4, 2.5)},
            lambda: {"type": "change_item_damage", "amount": self.per(1, 3, -2, 0.5)},
            lambda: {"type": "apply_exhaustion", "amount": self.per(0.5, 1, 0)},
            lambda: {"type": "apply_impulse", "direction": [r.choice((0, 1, -0.5)) for _ in range(3)], "coordinate_scale": [r.choice((0, 1, 2)) for _ in range(3)], "magnitude": self.per(0.5, 1, -0.2)},
            lambda: {"type": "replace_block", "block_state": state(), "offset": offset(), **only()},
            lambda: {"type": "replace_disk", "block_state": state(), "offset": offset(), "radius": self.near(1, 2, 0), "height": self.per(1, 0, 2), **only()},
            lambda: {"type": "set_block_properties", "offset": self.pick([0, -1, 0], offset()), "properties": self.pick({"lit": "true"}, {"axis": "x"}, {"facing": "south", "lit": "true"}, {"snowy": "true"})},
            lambda: {"type": "summon_entity", "entity": "minecraft:" + self.pick("armor_stand", "marker", "minecart"), "join_team": self.p.yes()},
            lambda: {"type": "play_sound", "sound": "minecraft:block.anvil.land", "volume": 1.0, "pitch": 1.0},
            lambda: {"type": "explode", "attribute_to_user": self.p.yes(), "radius": self.near(1, 2, 0.5), "offset": offset(), "block_interaction": self.pick("none", "trigger"), "small_particle": {"type": "minecraft:explosion"},
                     "large_particle": {"type": "minecraft:explosion_emitter"}, "sound": "minecraft:entity.generic.explode", **({"damage_type": "minecraft:explosion"} if r.random() < 0.7 else {}), **({"knockback_multiplier": self.per(0, 1, 2)} if r.random() < 0.5 else {})},
        ]
        if deep:
            kinds.append(lambda: {"type": "all_of", "effects": [self.act(here, 0) for _ in range(r.randint(0, 3))]})
        if here:
            kinds += [lambda: {"type": "attribute", **self.attribute(f"h{r.randint(0, 2)}")}] * 3
        return r.choice(kinds)()

    def enchantment(self):
        r = self.r
        hurt, one = ("this", "this", "attacker", "direct_attacker"), ("this",)
        some = lambda f, most=2: [f() for _ in range(r.randint(1, most))]  # noqa: E731
        value = lambda about: lambda: some(lambda: self.with_condition(self.change(), about))  # noqa: E731
        sides = [("attacker", "victim"), ("attacker", "attacker"), ("attacker", "damaging_entity"), ("victim", "victim"), ("victim", "attacker"), ("victim", "damaging_entity")]

        def strike():
            a, b = r.choice(sides)
            return {"enchanted": a, "affected": b, **self.with_condition(self.act(), hurt)}

        parts = {
            "damage_protection": value(hurt), "damage": value(hurt), "knockback": value(hurt), "armor_effectiveness": value(hurt), "item_damage": value(("item",)),
            "damage_immunity": lambda: [{"effect": {}, "requirements": self.when(hurt)}],
            "post_attack": lambda: some(strike, 3),
            "attributes": lambda: [self.attribute(i) for i in range(r.randint(1, 3))],
            "tick": lambda: some(lambda: self.with_condition(self.act(), one)),
            "location_changed": lambda: some(lambda: self.with_condition(self.act(True), one)),
            "hit_block": lambda: some(lambda: self.with_condition(self.act(), one)),
            "prevent_equipment_drop": dict,
        }
        weights = [3, 3, 2, 2, 1, 1, 8, 2, 2, 3, 2, 1]
        names = {k for k in r.choices(list(parts), weights, k=r.randint(1, 3))}
        return {
            "description": "random", "supported_items": "#minecraft:enchantable/durability", "weight": 1, "max_level": 5, "anvil_cost": 1,
            "min_cost": {"base": 1, "per_level_above_first": 1}, "max_cost": {"base": 50, "per_level_above_first": 1},
            "slots": self.pick(["any"], ["any"], ["any"], ["mainhand"], ["hand"], ["armor"], ["chest", "offhand"]),
            "effects": {"minecraft:" + k: parts[k]() for k in parts if k in names},
        }


def made(seed, n):
    notes = []
    return [Enchantments(random.Random(f"{seed} {i}"), notes).enchantment() for i in range(n)], len(notes)


def write_pack(world, seed, n):
    all_, notes = made(seed, n)
    root = os.path.join(world, "datapacks", "enchrand")

    def put(path, text):
        p = os.path.join(root, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text if isinstance(text, str) else json.dumps(text))

    put("pack.mcmeta", {"pack": {"min_format": 100, "max_format": 9999, "description": "enchant_random.py"}})
    for i, e in enumerate(all_):
        put(f"data/enchrand/enchantment/r{i}.json", e)
    for k in range(notes):
        who = "".join(f"execute if entity @s[{q}] run data modify storage enchrand:log l append value '  {t}'\n" for q, t in (("tag=victim", "the mob"), ("type=player", "the player"), ("type=arrow", "the arrow")))
        put(f"data/enchrand/function/l{k}.mcfunction", f"data modify storage enchrand:log l append value 'l{k}'\n{who}execute summon marker run function enchrand:where\n")
    put("data/enchrand/function/where.mcfunction", "data modify storage enchrand:log l append from entity @s Pos\nkill @s\n")
    # (What makes somebody immune saves them from /kill as well.)
    put("data/enchrand/function/end.mcfunction", "".join(f"item replace entity @s {'weapon' if 'hand' in w else 'armor'}.{w} with air\n" for w in WORN) + "kill @s\n")
    scan = ["data modify storage enchrand:log b set value []"]
    changed = MADE + ["fire", "oak_log[axis=x]", "furnace[lit=true]", "furnace[facing=south]", "redstone_lamp[lit=true]", "grass_block[snowy=true]", "air"]
    for x in range(-3, 4):
        for y in range(-62, -56):
            for z in range(-1, 6):
                scan += [f"execute if block {x} {y} {z} {b} run data modify storage enchrand:log b append value '{x} {y} {z} {b}'" for b in changed if b != "air" or y < -60]
    put("data/enchrand/function/scan.mcfunction", "\n".join(scan) + "\n")


class Bot(javabot.Client):
    def __init__(self):
        super().__init__(NAME, "/tmp/enchrand")
        self.ids = {}

    def on_packet(self, pid, data):
        if self.state == "play" and pid == 1:
            eid, j = rvi(data, 0)
            self.ids[data[j:j + 16]] = eid
        if self.state != "play" or pid in (1, 46, 51, 74, 12):
            super().on_packet(pid, data)

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            try:
                d = self.sock.recv(1 << 16)
                if not d:
                    raise EOFError
                self.buf += d
            except TimeoutError:
                pass
            for pid, data in self.frames():
                self.on_packet(pid, data)


FIRST = int(time.time()) % 60000 * 1000  # number of the first scene: no victim has the name of one of another run


class Server:
    def __init__(self, port, rcon):
        javabot.setup("127.0.0.1", port, "/tmp/enchrand", {})
        self.r, self.scenes = Rcon(rcon, "parity"), FIRST
        for c in ("spawn_mobs false", "natural_health_regeneration false", "advance_time false", "advance_weather false", "random_tick_speed 0", "respawn_radius 0", "mob_griefing true"):
            self.cmd("gamerule " + c)
        self.cmd("tick unfreeze", "tick rate 20", "time set midnight", "weather clear", "difficulty normal", "setworldspawn 0 -60 0", "team add pred", "team add pblue", "scoreboard objectives add pa dummy", "scoreboard objectives add pb dummy")
        self.b = Bot()
        for _ in range(200):
            self.b.pump(0.05)
            if self.b.pos and self.b.id:
                break
        self.b.send(44)
        self.cmd("fill -8 -63 -8 8 -61 12 stone")
        self.b.pump(1.5)
        self.cmd("tick freeze", "tick rate 200", f"gamemode survival {NAME}", f"attribute {NAME} attack_speed base set 1000", f"attribute {NAME} max_health base set 1000")

    def cmd(self, *lines):
        said = ""
        for c in lines:
            said = self.r.cmd(c)
        return said

    def step(self, n):
        self.cmd(f"tick step {n}")
        self.b.pump(0.02 + n * 0.006)

    def look(self, what):
        t = self.cmd("data get " + what)
        return in_order(re.sub(r"^.*?(entity|block|storage \S+) data: |^.*contents: ", "", t, count=1))

    def state(self, uuid, ticking=False):
        """What there is to see, by name. `ticking`: the player has an enchantment that does something each
        tick, and players have ticks while everything else stands still."""
        mob = self.look(f"entity {uuid}")
        # (Effects are listed in an order of chance, too.)
        mob = re.sub(r"active_effects: \[(.*?)\](?=[,}])", lambda m: "active_effects: " + "; ".join(sorted(re.split(r"(?<=\}), (?=\{)", m[1]))), mob)
        # (Attributes stand in an order of chance.)
        by_name = lambda t: re.sub(r"\{base: [^{}]*?(modifiers: \[.*?\])?[^{}]*?\}(, \{base: [^{}]*?(modifiers: \[.*?\])?[^{}]*?\})+", lambda m: "; ".join(sorted(re.split(r"(?<=\}), (?=\{base)", m[0]))), t)  # noqa: E731
        mob = re.sub(r"(UUID|angry_at): \[I;[^\]]*\](, )?|(\w*_?[hH]urt_?\w*|\w*Timestamp|anger_end_time|angry_at|LastGossipDecay): [^,{}\[\]]+(, )?", "", by_name(mob))
        others = re.findall(r"([A-Z][\w ]*?) has the following entity data: ", self.cmd("execute as @e[type=!player,tag=!victim] run data get entity @s Pos"))
        self.cmd("function enchrand:scan")
        out = {"mob": mob, "attributes": by_name(self.look(f"entity {uuid} attributes")), "others": " | ".join(sorted(o for o in others if o != "Experience Orb")),
               "log": self.look("storage enchrand:log l"), "blocks": self.look("storage enchrand:log b")}
        for k in ("Health", "SelectedItem", "equipment", "active_effects", "foodExhaustionLevel"):
            out["player's " + k] = self.look(f"entity {NAME} {k}")
        # (Told from the scene's start; four points of it are a point of food.)
        tired = float(out.pop("player's foodExhaustionLevel")[:-1])
        out["player's exhaustion"] = str(round((tired - self.tired) % 4, 3) % 4)
        # (The player's effects run down, whatever stands still.)
        out["player's active_effects"] = re.sub(r"duration: \d+", "duration", out["player's active_effects"])
        out["player burns"] = str(int(re.sub(r"\D", "", self.look(f"entity {NAME} Fire").replace("-", "x-")[:6].split("x")[0]) or 0) > 0)
        if out["player burns"] != "False" or "id:" in out["player's active_effects"]:
            out["player's Health"] = "by the clock"
        self.cmd("data modify storage enchrand:log l set value []")
        if ticking:
            out = {k: v for k, v in out.items() if k in ("mob", "attributes")}
        return out

    def play(self, i, r, effects):
        """All steps of one scene: (name, state)."""
        b = self.b
        self.scenes += 1
        self.cmd("execute as @e[type=!player] run function enchrand:end")
        self.step(21)
        self.cmd("execute as @e[type=!player] run function enchrand:end", "data modify storage enchrand:log l set value []", f"clear {NAME}", f"effect clear {NAME}", f"tp {NAME} 0.5 -60 0.5 0 0", f"effect give {NAME} instant_health 1 20 true", f"effect give {NAME} saturation 1 20 true",
                 "fill -8 -62 -8 8 -50 12 air", "fill -8 -63 -8 8 -62 12 stone")
        self.cmd(*[f"setblock {x} -61 {z} {r.choice(BLOCKS)}" for x in range(-3, 4) for z in range(-1, 6)])
        self.tired = float(self.look(f"entity {NAME} foodExhaustionLevel")[:-1])
        level = r.randint(1, 4)
        with_it = lambda item, on: f"{item}[enchantments={{'enchrand:r{i}':{level}}}]" if on else item  # noqa: E731
        # (Harm without a source pushes nobody knows where; what the player's own time does, nobody knows how often:
        # they shove who has grown into them, too.)
        loose = "damage_entity" in str(effects) or "'scale'" in str(effects) or "explode" in str(effects.get("minecraft:tick", ""))

        def still(seen, always=False):
            if loose or always:
                seen["mob"] = re.sub(r"(Motion|Pos): \[[^\]]*\]", "", seen["mob"])
                self.cmd(f"data modify entity {uuid} Motion set value [0d,0d,0d]")
            return seen

        whose = r.choice(("weapon", "weapon", "mob", "mob", "both"))
        slot = r.choice(list(WORN))
        ticking = whose != "mob" and "minecraft:tick" in effects
        kind = r.choice(VICTIMS)
        uuid = f"00000007-0000-0000-{self.scenes >> 16:04x}-{self.scenes & 0xffff:04x}00000001"
        self.cmd(f"summon {kind} 0.5 -60 2.5 {{Tags:[victim],UUID:[I;7,0,{self.scenes},1],NoAI:1b,PersistenceRequired:1b,Silent:1b,Health:400f,variant:temperate,attributes:[{{id:max_health,base:400}},{{id:armor,base:{r.choice((0, 0, 8))}}}],equipment:{{}},drop_chances:{{head:1f,chest:1f,legs:1f,feet:1f,mainhand:1f,offhand:1f}},DeathLootTable:empty}}")
        self.cmd(f"item replace entity {uuid} {'weapon' if 'hand' in slot else 'armor'}.{slot} with {with_it(WORN[slot], whose != 'weapon')}", f"item replace entity {NAME} weapon.mainhand with {with_it(r.choice(WEAPONS), whose != 'mob')}",
                 f"scoreboard players set {uuid} pa {r.randint(0, 5)}")
        self.step(4)
        b.send(13)
        yield "at rest", still(self.state(uuid, ticking))
        amount = 0
        for harm in r.sample(HARMS, 3):
            amount += r.choice((6, 15, 40))
            by = r.choice(("", "", f" by {NAME}"))
            self.cmd(f"damage {uuid} {amount} {harm}{by}")
            yield f"{harm} {amount}{by}", still(self.state(uuid, ticking), not by)
        self.step(20)
        b.send(1, vi(b.ids.get(struct.pack(">iiii", 7, 0, self.scenes, 1), 0)))
        b.send(46)
        b.pump(0.06)
        yield "struck", still(self.state(uuid, ticking))
        for action in (0, 1):
            b.send(41, vi(action) + pos_long(0, -61, 1) + bytes([1]) + vi(self.scenes * 2 + action))
        b.pump(0.05)
        yield "dug", still(self.state(uuid, ticking))
        # Arrows of the player's from such a bow: one into the mob, one into the ground.
        self.step(20)
        owner = self.look(f"entity {NAME} UUID")
        for name, at, way in (("shot", "0.5 -59 1.2", "0d,0d,1.5d"), ("shot down", "0.5 -58.5 4.5", "0d,-1.5d,0d")):
            self.cmd(f"summon arrow {at} {{Motion:[{way}],Owner:{owner},damage:2d,weapon:{{id:bow,count:1,components:{{enchantments:{{'enchrand:r{i}':{level}}}}}}}}}")
            self.step(3)
            yield name, still(self.state(uuid, ticking))
        # The player wears it and is hurt.
        self.cmd(f"clear {NAME}", f"effect clear {NAME}", f"item replace entity {NAME} {'weapon' if 'hand' in slot else 'armor'}.{slot} with {with_it(WORN[slot], True)}")
        b.pump(0.15)
        for harm in r.sample(HARMS, 2):
            by = r.choice(("", f" by {uuid}"))
            self.cmd(f"damage {NAME} {r.choice((3, 20))} {harm}{by}")
            yield f"player: {harm}{by and ' by the mob'}", still(self.state(uuid, "minecraft:tick" in effects))
            b.pump(0.15)
        self.cmd(f"damage {uuid} 1000000 player_attack by {NAME}")
        self.step(1)
        yield "killed", still(self.state(uuid, "minecraft:tick" in effects))


def differs(k, v, f):
    """Whether it counts: what a player's own time does to them is a matter of the moment."""
    return v != f and not (k == "player's Health" and "by the clock" in (v, f)) and not (k == "player's active_effects" and "Found no" in v[:8] + f[:8])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("what", choices=("pack", "play"))
    p.add_argument("where", nargs="+")
    p.add_argument("-n", type=int, default=100)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-m", type=int, default=8)
    p.add_argument("-o", type=int, default=-1, help="only this enchantment")
    p.add_argument("-v", action="store_true")
    a = p.parse_args()
    if a.what == "pack":
        return write_pack(a.where[0], a.s, a.n)
    ports = [int(x) for x in a.where]
    all_, _ = made(a.s, a.n)
    servers = [Server(*ports[k:k + 2]) for k in (0, 2)]
    pool = concurrent.futures.ThreadPoolExecutor(2)
    differ, steps, began = 0, 0, time.time()
    for i, e in enumerate(all_):
        if a.o not in (-1, i):
            continue
        found = {}
        for again in range(4):  # (What is chance or a matter of the moment seldom stays.)
            both = list(pool.map(lambda s: list(s.play(i, random.Random(f"{a.s} {i} play"), e["effects"])), servers))
            now = {(name, k): (v[k], f[k]) for (name, v), (_, f) in zip(*both) for k in v if differs(k, v[k], f[k])}
            steps += len(both[0]) if not again else 0
            if a.v:
                for (name, v), (_, f) in zip(*both):
                    for k in v:
                        print(i, name, k, "DIFFERS" if differs(k, v[k], f[k]) else "", *(["", v[k], f[k]] if v[k] != f[k] else [v[k]]), sep="\n    " if v[k] != f[k] else " ")
            found = now if not again else {k: x for k, x in now.items() if k in found}
            if not found:
                break
        if found:
            differ += 1
            if differ <= a.m:
                print(f"--- r{i} {json.dumps(e['effects'])} slots {e['slots']}")
                for (name, k), (v, f) in list(found.items())[:3]:
                    at = next((n for n, (x, y) in enumerate(zip(v, f)) if x != y), min(len(v), len(f)))
                    at = max(0, at - 60)
                    print(f"  {name}: {k}\n    vanilla: {v[at:at + 160]}\n    flint:   {f[at:at + 160]}")
    print(f"{len(all_) if a.o < 0 else 1} enchantments, {steps} steps in {time.time() - began:.0f} s, {differ} with another result")
    sys.exit(differ > 0)


if __name__ == "__main__":
    main()
