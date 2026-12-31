#!/usr/bin/env python3
"""Type random commands on vanilla and on Flint and compare the answers.

    command_fuzz.py <vanilla rcon port> <flint rcon port> <vanilla game port> <flint game port>
                    [-n BATCHES] [-s SEED] [-c COMMAND,...] [-k LENGTH] [-m SHARE] [-v]
    command_fuzz.py --pack <world folder>          writes the data pack the commands use

Both servers: flat worlds of one seed, offline mode, RCON (password "parity"), pause-when-empty 0,
spawn protection off, with the pack in the world before the start. Two scripted players join each.

The commands are made from vanilla's command tree (src/assets/commands.json.z): a random way through it
with random values for the arguments, most of them good, some at the edge and some wrong; one in
five (-m) is then broken by a random change of its text. They run in batches of 40 (-k) that begin
from the same prepared world. After each batch questions are asked about what is left. A batch with
a difference is run again from the start, so that only what happens twice counts, and the shortest
end of the batch that still shows it is printed.
Left out: commands that stop, kick, save, load or measure, /test, /place, and what is by chance.
"""

import argparse
import difflib
import json
import os
import random
import re
import socket
import struct
import sys
import threading
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]

from mob_sweep import snbt  # noqa: E402

LEFT_OUT = set("""stop transfer kick ban ban-ip perf jfr debug fetchprofile save-all save-off save-on test place reload
datapack setidletimeout tick random spreadplayers spectate stopwatch schedule""".split())


class Rcon:
    """One command after the other; long answers come in several packets."""

    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port))
        self.s.settimeout(60)
        self.id = 0
        self.send("parity", 3)
        self.read()

    def send(self, text, kind):
        self.id += 1
        body = text.encode() + b"\0\0"
        self.s.sendall(struct.pack("<iii", len(body) + 8, self.id, kind) + body)
        return self.id

    def read(self):
        def take(n):
            b = b""
            while len(b) < n:
                c = self.s.recv(n - len(b))
                if not c:
                    raise EOFError("rcon closed")
                b += c
            return b

        data = take(struct.unpack("<i", take(4))[0])
        return struct.unpack("<i", data[:4])[0], data[8:-2]

    def cmd(self, text):
        # Vanilla hangs up when two requests come at once, so ask for the end only when it is unclear.
        self.send(text, 2)
        out, asked = b"", False
        while True:
            i, data = self.read()
            if i == -1:
                raise RuntimeError("not logged in")
            if asked and data.startswith(b"Unknown request"):
                return out.decode(errors="replace")
            out += data
            if not asked and len(data) < 4096:
                return out.decode(errors="replace")
            if not asked:
                self.send("", 100)
                asked = True


# ---------- the pack ----------

PACK = {
    "function/say.mcfunction": "say hello\nscoreboard players add n o1 1\n",
    "function/seven.mcfunction": "return 7\n",
    "function/fail.mcfunction": "return fail\n",
    "function/run.mcfunction": "return run data get storage s:a n\n",
    "function/macro.mcfunction": "$scoreboard players set $(name) o1 $(n)\n$return $(n)\n",
    "function/nothing.mcfunction": "\n",
    "function/deep/er.mcfunction": "scoreboard players set deep o1 3\n",
    "tags/function/all.json": {"values": ["f:say", "f:seven", "f:deep/er"]},
    "tags/function/none.json": {"values": []},
    "tags/item/some.json": {"values": ["minecraft:stone", "minecraft:diamond_sword"]},
    "tags/block/some.json": {"values": ["minecraft:stone", "minecraft:chest"]},
    "tags/entity_type/some.json": {"values": ["minecraft:pig", "minecraft:marker"]},
    "predicate/yes.json": {"type": "minecraft:random_chance", "chance": 1.0},
    "predicate/no.json": {"type": "minecraft:random_chance", "chance": 0.0},
    "predicate/pig.json": {"type": "minecraft:entity_properties", "entity": "this", "predicate": {"minecraft:entity_type": "minecraft:pig"}},
    "item_modifier/two.json": {"type": "minecraft:set_count", "count": 2},
    "item_modifier/name.json": {"type": "minecraft:set_name", "name": "Named", "target": "item_name"},
    "loot_table/three.json": {"type": "minecraft:generic", "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:emerald", "modifier": {"type": "minecraft:set_count", "count": 3}}]}]},
    "loot_table/empty.json": {"type": "minecraft:generic"},
    "loot_table/two.json": {"type": "minecraft:generic", "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": n}]} for n in ("minecraft:apple", "minecraft:iron_sword")]},
    "advancement/one.json": {"criteria": {"a": {"trigger": "minecraft:impossible"}, "b": {"trigger": "minecraft:impossible"}}},
    "advancement/child.json": {"parent": "f:one", "criteria": {"c": {"trigger": "minecraft:impossible"}}},
}


def write_pack(world):
    root = os.path.join(world, "datapacks", "fuzz")
    for name, content in PACK.items():
        kind = os.path.join(root, "data", "f", name)
        os.makedirs(os.path.dirname(kind), exist_ok=True)
        with open(kind, "w") as f:
            f.write(content if isinstance(content, str) else json.dumps(content))
    with open(os.path.join(root, "pack.mcmeta"), "w") as f:
        json.dump({"pack": {"description": "fuzz", "min_format": 107, "max_format": 107}}, f)


# ---------- the prepared world ----------

UUIDS = {n: "00000000-0000-00%02x-0000-0000000000%02x" % (i, i) for i, n in enumerate(["stand", "pig", "gem", "mark", "cow", "text"], 1)}


def ints(u):
    h = u.replace("-", "")
    return "[I;" + ",".join(str(struct.unpack(">i", bytes.fromhex(h[i:i + 8]))[0]) for i in range(0, 32, 8)) + "]"


GROUND = ["fill -24 -63 -24 24 -62 24 dirt", "fill -24 -61 -24 24 -61 24 grass_block", "fill -24 -60 -24 24 -50 24 air", "fill -24 -49 -24 24 -39 24 air"]
# (Water from high up comes down later.)
SKY = [f"fill -24 {y} -24 24 {y + 10} 24 air" for y in range(-38, 28, 11)]


def prepare():
    yield from ("gamerule %s" % r for r in ["advance_time false", "advance_weather false", "spawn_mobs false", "random_tick_speed 0", "respawn_radius 0", "immediate_respawn true",
                "keep_inventory true", "natural_health_regeneration false", "send_command_feedback true", "max_command_forks 65536", "max_command_sequence_length 65536", "mob_griefing true", "fall_damage false"])
    yield from ["difficulty normal", "weather clear 1000000", "time set 6000", "time of minecraft:the_end set 0", "defaultgamemode survival", "worldborder center 0 0", "worldborder set 1000", "worldborder damage buffer 5",
                "worldborder damage amount 0.2", "worldborder warning distance 5", "worldborder warning time 15", "forceload remove all", "forceload add 0 0", "setworldspawn 0 -60 0", "whitelist off"]
    yield "execute as @a at @s run ride @s dismount"
    yield "gamemode survival @a"
    yield "kill @a"  # (A new body: no attributes, effects or screens of the last batch.)
    # What lives would die for a second (nor does `@e` find the dying); what it drops comes after.
    yield "execute as @e[type=!player] run data merge entity @s {DeathTime:19s}"
    yield "kill @e[type=!player]"
    yield "wait gone"
    yield "kill @e[type=!player]"
    for o in ("o1", "o2", "o3", "o4", "new"):
        yield f"scoreboard objectives remove {o}"
    for t in ("t1", "t2", "new"):
        yield f"team remove {t}"
    for b in ("b:one", "b:two", "b:new"):
        yield f"bossbar remove {b}"
    yield "scoreboard players reset *"
    yield "random reset *"
    yield from ["scoreboard objectives add o1 dummy", 'scoreboard objectives add o2 dummy {text:"Two",color:red}', "scoreboard objectives add o3 trigger", "scoreboard objectives add o4 health"]
    yield from ["scoreboard players set Ann o1 5", "scoreboard players set n o1 -3", "scoreboard players set big o1 2147483647", "scoreboard players set Bob o2 7", "scoreboard players enable @a o3"]
    yield from ['team add t1', 'team add t2 {text:"Team",bold:true}', "team modify t1 color red", "team join t1 Ann n"]
    yield from ['bossbar add b:one "One"', 'bossbar add b:two {text:"Two",color:blue}', "bossbar set b:one players @a", "bossbar set b:one value 30"]
    yield from (f"data remove storage s:{s} {k}" for s in "ab" for k in ("n", "l", "o", "s", "t", "new", "a", "b", "c", "i", "k"))
    yield "data merge storage s:b {i:1}"
    yield "data remove storage s:b i"
    yield "data merge storage s:a {n:4,l:[1,2,3],o:{a:1b,b:'x',c:[{i:1},{i:2,k:5s}]},s:'text',t:[I;1,2,3]}"
    yield from GROUND + SKY
    yield from ["setblock 2 -60 2 chest[facing=north]{Items:[{Slot:0b,id:stone,count:5},{Slot:4b,id:diamond_sword,count:1,components:{damage:7}}]}", "setblock 3 -60 2 oak_sign[rotation=4]{front_text:{messages:['a','','','']}}",
                "setblock 4 -60 2 stone", "setblock 5 -60 2 oak_stairs[facing=east,half=top]", "setblock 6 -60 2 jukebox", "setblock 2 -60 4 decorated_pot", "setblock 3 -60 4 furnace"]
    for (name, u), (kind, data) in zip(UUIDS.items(), [("armor_stand", "NoGravity:1b,ShowArms:1b"), ("pig", "NoAI:1b,Silent:1b,PersistenceRequired:1b,NoGravity:1b,Age:0"), ("item", "NoGravity:1b,Age:-32768s,PickupDelay:32767s,Item:{id:emerald,count:3}"),
                                      ("marker", "data:{a:1}"), ("cow", "NoAI:1b,Silent:1b,PersistenceRequired:1b,NoGravity:1b"), ("text_display", "text:'hi'")]):
        i = list(UUIDS).index(name)
        yield f"summon {kind} {i - 3}.5 -60 -3.5 {{{data},UUID:{ints(u)},Tags:[\"{name}\",\"every\"],CustomName:\"{name}\",Rotation:[{i * 30}f,{i * 5}f]}}"
    yield "team join t2 @e[tag=pig]"
    yield "scoreboard players set @e[tag=every] o1 10"
    yield from ["gamemode creative @a", "effect clear @a", "clear @a", "xp set @a 5 levels", "xp set @a 3 points", "recipe take @a *", "advancement revoke @a everything", "tag Ann remove new", "tag Bob remove new",
                "tp Ann 0.5 -60 0.5 0 0", "tp Bob 3.5 -60 0.5 90 10", "give Ann stone 3", "item replace entity Bob weapon.mainhand with diamond_sword[damage=3]", "damage Ann 0", "spawnpoint @a 0 -60 0", "title @a clear", "attribute Ann max_health base reset",
                "attribute Ann max_health modifier remove f:new", "attribute Ann max_health modifier remove f:mod", "dialog clear @a", "posteffect clear @a", "waypoint list"]


PROBES = [
    "scoreboard objectives list", "scoreboard players list", "scoreboard players list Ann", "scoreboard players list Bob", "scoreboard players list n", "scoreboard players list deep", "team list", "team list t1", "team list t2", "bossbar list",
    "bossbar get b:one value", "bossbar get b:one max", "bossbar get b:one players", "bossbar get b:one visible", "data get storage s:a", "data get storage s:b", "data get block 2 -60 2", "data get block 3 -60 2", "data get block 6 -60 2",
    "data get entity @e[tag=stand,limit=1] equipment", "data get entity @e[tag=pig,limit=1] Pos", "data get entity @e[tag=pig,limit=1] Rotation", "data get entity @e[tag=pig,limit=1] Tags", "data get entity @e[tag=pig,limit=1] Health",
    "data get entity @e[tag=gem,limit=1] Item", "data get entity @e[tag=mark,limit=1] data", "data get entity Ann Inventory", "data get entity Bob Inventory", "data get entity Ann Pos", "data get entity Bob Rotation", "data get entity Ann equipment",
    "execute as Ann run attribute @s max_health get", "xp query Ann levels", "xp query Ann points", "tag Ann list", "tag @e[type=pig] list", "worldborder get", "difficulty", "time query daytime", "forceload query", "effect give Ann luck 1 0",
    "execute if blocks -9 -61 -9 9 -50 9 -9 -61 -9 all", "execute if entity @e[type=!item]", "execute if entity @e[type=!item,distance=..20]", "gamerule keep_inventory", "gamerule max_command_forks", "clear Ann * 0", "clear Bob * 0", "advancement grant Ann only f:one a",
    "recipe give Ann stick", "attribute Ann max_health get", "attribute Ann attack_damage get", "data get entity Ann active_effects",
    # All that is saved of them.
    *(f"data get entity {who}" for who in ("Ann", "Bob", *UUIDS.values())),
    # Whatever else was built or broken.
    *GROUND, *SKY,
]


# ---------- values ----------

class Values:
    def __init__(self, rng):
        self.r = rng

    def pick(self, *a):
        return self.r.choice(a)

    def of(self, good, odd=(), bad=()):
        """Mostly a good value, sometimes an odd one, now and then a wrong one."""
        x = self.r.random()
        if bad and x < 0.06:
            return self.r.choice(bad)
        if odd and x < 0.25:
            return self.r.choice(odd)
        return self.r.choice(good)

    def selector(self, players=False, single=False, depth=0):
        r = self.r
        if r.random() < 0.3:
            return self.of(["Ann", "Bob"], ["Nobody", UUIDS["pig"], UUIDS["stand"], "0-0-2-0-2", "*", "ann"], ["Ann,", "@", "@x", "@e[", "@a[]x", "", '"Ann"'])
        kind = r.choice("aaspn" if players else "eeeesapn")
        opts = []
        for _ in range(r.choice([0, 0, 1, 1, 1, 2, 2, 3])):
            opts.append(self.option(depth))
        if single and kind in "ea" and r.random() < 0.8:
            opts.append("limit=1")
        if kind == "e" and not any("type" in o or "tag" in o for o in opts) and r.random() < 0.7:
            opts.append(self.pick("tag=pig", "type=pig", "tag=every", "type=marker", "type=!player", "tag=stand"))
        body = ",".join(opts)
        return f"@{kind}" + (f"[{body}]" if opts or r.random() < 0.1 else "")

    def option(self, depth=0):
        r, p = self.r, self.pick
        k = r.choice("type type tag tag name distance limit sort scores nbt gamemode level team x_rotation y_rotation predicate advancements pos box odd".split())
        no = "!" if r.random() < 0.25 else ""
        if k == "type":
            return "type=" + no + self.of(["pig", "minecraft:armor_stand", "marker", "player", "item", "#f:some", "cow", "#minecraft:undead"], ["text_display", "zombie", "#f:nothing"], ["nothing", "x:y", "#", ""])
        if k == "tag":
            return "tag=" + no + self.of(["pig", "stand", "every", "gem", "mark", "cow"], ["", "nothing"], ["a b", "'x"])
        if k == "name":
            return "name=" + no + self.of(["Ann", "pig", '"cow"', "stand"], ["Nobody", '""', "'gem'"], ["", "a b"])
        if k == "distance":
            return "distance=" + self.range(True)
        if k == "limit":
            return "limit=" + self.of(["1", "2", "5"], ["100"], ["0", "-1", "a", "1.5", ""])
        if k == "sort":
            return "sort=" + self.of(["nearest", "furthest", "arbitrary"], [], ["near", "", "Nearest"])
        if k == "scores":
            inner = ",".join(f"{p('o1', 'o2', 'nothing')}={self.range(False)}" for _ in range(r.choice([0, 1, 1, 2])))
            return "scores={" + inner + "}"
        if k == "nbt":
            some = ["{Silent:1b}", "{NoGravity:1b}", '{Tags:["pig"]}', "{Item:{id:'minecraft:emerald'}}", "{}", "{OnGround:0b}", "{OnGround:1b}", "{HurtTime:0s}", "{Age:0}", "{Age:-32768s}", "{Small:0b}", "{Invisible:0b}",
                    "{UUID:" + ints(p(*UUIDS.values())) + "}", "{Fixed:0b,OnGround:0b}"]
            return "nbt=" + no + self.of(some, ["{Tags:[]}", "{data:{a:1}}", "{data:{}}", "{Health:10.0f}", "{OnGround:0}", "{Small:1b}", "{Age:0s}", "{UUID:[1,2]}", "{PickupDelay:1s}"], ["{", "x", "[]", "{a}"])
        if k == "gamemode":
            return "gamemode=" + no + self.of(["creative", "survival"], ["spectator"], ["x", "1", ""])
        if k == "level":
            return "level=" + self.range(False)
        if k == "team":
            return "team=" + no + self.of(["t1", "t2", ""], ["nothing"], ["a b"])
        if k in ("x_rotation", "y_rotation"):
            return k + "=" + self.range(True)
        if k == "predicate":
            return "predicate=" + no + self.of(["f:yes", "f:no", "f:pig"], ["f:nothing"], ["F:x", "", '{type:"minecraft:random_chance",chance:1}'])
        if k == "advancements":
            return "advancements={" + self.of(["f:one=true", "f:one=false", "f:one={a=true}", "f:one={a=false,b=false}", "f:one=true,f:child=false"], ["", "f:nothing=true"], ["f:one", "f:one=x", "f:one={"]) + "}"
        if k == "pos":
            return p("x", "y", "z") + "=" + self.of(["0", "0.5", "-3", "-60"], ["1e2", ".5", "1000"], ["a", "", "~"])
        if k == "box":
            return p("dx", "dy", "dz") + "=" + self.of(["1", "5", "0", "-4"], ["100.5"], ["a", ""])
        return p("nothing=1", "type", "limit=1,limit=2", "sort=nearest,sort=nearest", "name=Ann,name=Bob", "gamemode=creative,gamemode=creative", " tag = pig ", "=", "TYPE=pig", "type=pig,type=!cow", "distance=..5,distance=..6", "tag=pig,", "level=1,level=1")

    def range(self, decimals):
        f = ["5", "..5", "3..", "0..10", "1..20", "..100"] + (["0.5..3.5", "..2.5"] if decimals else [])
        return self.of(f, ["0", "-5..5", "..0", "0..0", "10..", "-90..90"], ["5..1", "..", "", "a", "1...3", "-1..", "1.5.5"] + ([] if decimals else ["0.5..3"]))

    def number(self, lo, hi, whole):
        a = lo if lo is not None else -(1 << 31) if whole else -1e6
        b = hi if hi is not None else (1 << 31) - 1 if whole else 1e6
        near = [x for x in (0, 1, 2, 3, 5, 10, 30, 64, 100, -1, -5) if a <= x <= b] or [a]
        x = self.r.random()
        if x < 0.75:
            v = self.r.choice(near)
            return str(v) if whole or self.r.random() < 0.5 else str(self.r.choice([v + 0.5, v + 0.25, float(v)]) if a <= v + 0.5 <= b else v)
        if x < 0.9:
            return str(int(self.r.choice([a, b])) if whole else self.r.choice([a, b, 0.1]) if abs(a) < 1e5 else self.r.choice([0.1, 1e5]))
        return self.pick(str(int(a) - 1), str(int(b) + 1), "a", "1.5.5", "--1", "1e3", "", "0x10", "1,5", "NaN", "2147483648", "+1", ".5", "1.")

    def coordinate(self, axis, whole):
        base = -60 if axis == "y" else self.r.randint(-6, 6)
        x = self.r.random()
        if x < 0.55:
            return str(base) if whole or self.r.random() < 0.5 else f"{base}.5"
        if x < 0.85:
            return self.pick("~", "~1", "~-2", "~0") if whole or self.r.random() < 0.7 else self.pick("~.5", "~-1.5")
        if x < 0.93:
            return self.pick("0", "-0", "300" if axis == "y" else "15")
        return self.pick("~a", "", "1.5", "30000001", "-30000001", "^1", "a", "~ ~", "1e2")

    def position(self, whole=False, axes="xyz"):
        if self.r.random() < 0.12:
            return " ".join(self.pick("^", "^1", "^-1", "^0.5") for _ in axes)
        return " ".join(self.coordinate(a, whole) for a in axes)

    def text(self):
        return self.of(['"x"', "{text:'a',color:red}", "['a',{text:b}]", "{translate:'item.minecraft.stone'}", "{selector:'@e[tag=pig]'}", "{score:{name:'Ann',objective:'o1'}}", "{storage:'s:a',nbt:'n'}", "word", "''",
                        "{text:a,hover_event:{action:show_text,value:'b'}}", "{text:a,click_event:{action:run_command,command:'say hi'}}"],
                       ["{selector:'@e[tag=nothing]'}", "{keybind:'key.jump'}", "{score:{name:'nobody',objective:'o1'}}", "{entity:'@e[tag=pig,limit=1]',nbt:'Tags[0]'}", "{block:'2 -60 2',nbt:'Items[0].id'}", "{score:{name:'*',objective:'o1'}}", "5", "{storage:'s:a',nbt:'o',interpret:true}"],
                       ["{", "{text:}", "[]", "{a:b}", "{text:a,color:nothing}", "'", "", "{selector:'@'}", "a b"])

    def tag_value(self):
        return self.of(["1", "1b", "2.5f", "'text'", "{a:1}", "[1,2]", "[I;1,2]", "true", "word", "{a:{b:[{c:1}]}}", "3L", "[]", "{}"], ["[B;1b]", "0x1F", "1e3", "[{a:1},{a:2}]", "[1,'a']", "bool(1)", "uuid('0-0-0-0-1')", '"\\u0041"', "1_000"],
                       ["{", "[1,", "{a}", "", "[I;1.5]", "1bb", "'a", "{a:1,}x", "[L;1,'a']"])

    def compound(self):
        return self.of(["{}", "{a:1}", "{n:9}", "{CustomName:'x'}", "{Silent:0b}", "{o:{a:2b,z:1}}", "{Tags:['new']}", "{l:[4]}"], ["{Health:3f}", "{Pos:[0.5d,-60d,0.5d]}", "{Items:[]}", "{Items:[{Slot:1b,id:apple,count:2}]}", "{text:'other'}"], ["{", "[]", "1", "{a:}", "x"])

    def path(self):
        return self.of(["n", "l", "o", "o.a", "l[0]", "l[-1]", "o.c[0].i", "o.c[{i:2}].k", "s", "t[1]", "o.c[]", "Tags", "Tags[0]", "Items", "Items[0].id", "Items[{Slot:4b}].components", "Pos", "Pos[1]", "Item.id", "Health", "Inventory[0].id", "{}", "new", "new.a.b"],
                       ["l[9]", "o{a:1b}", '"n"', "l[]", "nothing", "o.c[{i:9}]", "{n:4}", "Items[]", "front_text.messages[0]", "Rotation", "data.a", "s[1:3]", "t[]", "new[0]", "new[{a:1}]", "'Pos'"], ["l[", "a..b", "", ".a", "[", "l[a]", "o{", "a b", "l[1", "n."])

    def item(self, pred=False):
        base = self.of(["stone", "minecraft:diamond_sword", "apple", "emerald", "chest", "written_book", "potion", "stick"], ["air", "bundle", "player_head", "filled_map"], ["nothing", "", "Stone", "a:b", "stone:1"])
        if pred:
            base = self.of([base, "*", "#f:some", "#minecraft:swords", base], ["#minecraft:planks"], ["#f:nothing", "#", "**"])
            comps = ["damage=7", "damage", "count=1", "count~{min:2}", "!damage", "damage~{durability:{min:5}}", "custom_data~{a:1}", "enchantments~[{enchantments:sharpness}]", "damage=7|damage=3", "max_stack_size=64", "custom_name='a'"]
            bad = ["nothing=1", "damage=a", "count~x", "damage~", "=", "damage=7,", "!"]
        else:
            comps = ["damage=5", "custom_name='N'", "enchantments={sharpness:2}", "custom_data={a:1}", "!damage", "max_stack_size=16", "unbreakable={}", "lore=['a','b']", "rarity=epic", "container=[{slot:0,item:{id:stone}}]", "attribute_modifiers=[]"]
            bad = ["nothing=1", "damage=-1", "damage=a", "max_stack_size=100", "damage=1,damage=2", "=", "enchantments={nothing:1}", "!damage=1", "damage", "container=[{slot:300,item:{id:stone}}]"]
        x = self.r.random()
        if x < 0.6:
            return base
        return base + "[" + ",".join(self.of(comps, [], bad) for _ in range(self.r.choice([0, 1, 1, 2]))) + "]"

    def block(self, pred=False):
        base = self.of(["stone", "minecraft:oak_stairs", "chest", "air", "oak_sign", "jukebox", "furnace", "glass", "oak_log"], ["water", "cave_air", "oak_door", "oak_slab"], ["nothing", "", "Stone", "a:b"])
        if pred:
            base = self.of([base, "#f:some", "#minecraft:stairs", base], ["#minecraft:logs"], ["#f:nothing", "#"])
        s = base
        if self.r.random() < 0.35:
            s += "[" + ",".join(self.of(["facing=north", "facing=east", "half=top", "waterlogged=true", "axis=x", "type=double", "rotation=4", "lit=false"], [], ["facing=up", "nothing=1", "facing", "facing=", "half=top,half=top", "="]) for _ in range(self.r.choice([0, 1, 1, 2]))) + "]"
        if self.r.random() < 0.25:
            s += self.of(["{Items:[{Slot:0b,id:stone,count:1}]}", "{Items:[]}", "{}", "{front_text:{messages:['z','','','']}}", "{CustomName:'x'}"], [], ["{", "{a}"])
        return s

    def provider(self, whole):
        c = self.pick
        a = [str(self.r.randint(-5, 20)), "{type:constant,value:3}", "{type:score,target:{type:fixed,name:Ann},score:o1}", "{type:storage,storage:'s:a',path:n}", "{type:uniform,min:4,max:4}"]
        odd = ["{type:score,target:this,score:o1,scale:2}", "{type:storage,storage:'s:a',path:nothing}", "{type:binomial,n:3,p:1}", "{type:sum,summands:[1,2]}", "{type:environment_attribute,attribute:'minecraft:visual/fog_start_distance'}"]
        return self.of(a, odd, ["{type:nothing}", "{", "a", "", "{type:constant}", "{type:uniform,min:1}", "'x'"]) if c(0, 1, 1) else ("4" if whole else "2.5")

    def modifier(self):
        return self.of(["f:two", "f:name", "{type:set_count,count:4}", "{type:set_name,name:'M'}", "[{type:set_count,count:2},{type:set_damage,damage:0.5}]"], ["{type:set_components,components:{damage:3}}", "f:nothing", "[]"], ["{type:nothing}", "{", "", "F:x", "{type:set_count}"])

    def predicate(self):
        return self.of(["f:yes", "f:no", "f:pig", "{type:random_chance,chance:1}", "{type:entity_properties,entity:this,predicate:{entity_type:pig}}", "{type:inverted,term:{type:random_chance,chance:1}}"],
                       ["{type:weather_check,raining:false}", "{type:location_check,predicate:{block:{blocks:air}}}", "f:nothing", "{type:any_of,terms:[]}", "{type:entity_scores,entity:this,scores:{o1:{min:1}}}"], ["{type:nothing}", "{", "", "[]", "{type:random_chance}"])

    def slot_source(self):
        return self.of(["container.0", "weapon.mainhand", "armor.head", "container.*", "hotbar.*", "weapon.*", "inventory.3", "enderchest.*", "contents"], ["{type:slot_range,source:this,slots:'container.*'}", "{type:empty}", "armor.*", "villager.0", "player.cursor", "horse.*", "container.60"], ["container", "nothing", "", "container.-1", "{type:nothing}", "{"])

    def argument(self, spec, name, path):
        t = spec["type"].split(":")[-1]
        of, pick, lo, hi = self.of, self.pick, spec.get("min"), spec.get("max")
        cmd = path[0]
        if t == "entity":
            return self.selector(spec["players_only"], spec["single_result"])
        if t == "block_pos":
            return self.position(True) if self.r.random() < 0.6 else of(["2 -60 2", "3 -60 2", "4 -60 2", "5 -60 2", "6 -60 2", "2 -60 4", "3 -60 4"])
        if t == "column_pos":
            return self.position(True, "xz")
        if t == "vec2":
            return self.position(False, "xz")
        if t == "vec3":
            return self.position()
        if t == "rotation":
            return of(["0 0", "90 45", "~ ~", "~10 ~-5", "-179.5 10"], ["400 100", "~ 0"], ["0", "a b", "^ ^", ""])
        if t == "integer":
            return self.number(lo, hi, True)
        if t in ("float", "double"):
            return self.number(lo, hi, False)
        if t == "bool":
            return of(["true", "false"], [], ["True", "1", ""])
        if t in ("component",):
            return self.text()
        if t == "style":
            return of(["{color:red}", "{bold:true}", "{}"], ["{color:'#00ff00',italic:true}", "red"], ["{color:x}", "{", "'a'"])
        if t == "message":
            return of(["hello", "a b c", "hi @s", "@e[tag=pig] x", "it's"], ["@", "@e[tag=every]", "a  b ", "@e[", "§cred"], [""])
        if t == "greedy_string":
            return of({"advancement": ["a", "b", "c"], "help": ["give", "execute", "time set", "msg"]}.get(cmd, ["x"]), ["nothing", "a b"], [""])
        if t == "quoted_string":
            return of(["x", '"a b"'], [], ['"', ""])
        if t == "word":
            return of({"scoreboard": ["new"], "tag": ["new", "pig", "every"], "team": ["new"], "pardon-ip": ["1.2.3.4"]}.get(cmd, ["x"]), ["o1", "t1", "a.b-c_d+e"], ["a:b", "", "é", "x" * 17])
        if t == "nbt_compound_tag":
            if cmd == "summon":
                return of(["{}", "{Tags:['new'],NoAI:1b}", "{NoGravity:1b,NoAI:1b,CustomName:'n'}", "{Invisible:1b}", "{Passengers:[{id:marker}]}"], ["{Tags:[a,b,b]}", "{Pos:[1d,2d,3d]}", "{Rotation:[10f,20f],NoAI:1b}", "{Health:5f,NoAI:1b}", "{Motion:[0d,0d,0d]}"], ["{", "[]", "{a}"])
            if cmd == "function":
                return of(["{name:'Ann',n:3}", "{name:'n',n:-5}"], ["{name:'Ann'}", "{}", "{name:'Ann',n:'x'}", "{name:'a b',n:1}"], ["{", "1"])
            return self.compound()
        if t == "nbt_path":
            return self.path()
        if t == "nbt_tag":
            return self.tag_value()
        if t == "item_stack":
            return self.item()
        if t == "item_predicate":
            return self.item(True)
        if t == "block_state":
            return self.block()
        if t == "block_predicate":
            return self.block(True)
        if t == "item_slot":
            return of(["container.0", "container.4", "weapon.mainhand", "armor.chest", "hotbar.2", "weapon.offhand"], ["container.30", "player.crafting.0", "saddle", "container.*", "contents"], ["container", "x.1", "", "container.a"])
        if t == "slot_source":
            return self.slot_source()
        if t == "loot_modifier":
            return self.modifier()
        if t == "loot_predicate":
            return self.predicate()
        if t == "loot_table":
            return of(["f:three", "f:two", "f:empty"], ["f:nothing", "{pools:[{rolls:1,entries:[{type:item,name:apple}]}]}", "{}"], ["F:x", "", "{pools:1}", "{"])
        if t in ("context_int_provider", "context_float_provider"):
            return self.provider(t == "context_int_provider")
        if t == "function":
            return of(["f:say", "f:seven", "f:fail", "f:macro", "f:run", "#f:all", "f:nothing", "f:deep/er"], ["#f:none", "#f:unknown", "f:gone"], ["F:x", "", "f:", "#"])
        if t == "game_profile":
            return of(["Ann", "Bob", "@a"], ["@p", "Nobody"], ["@e", "", "a b"])
        if t == "gamemode":
            return of(["creative", "survival", "adventure"], ["spectator"], ["0", "x", "c", ""])
        if t == "heightmap":
            return of(["world_surface", "ocean_floor", "motion_blocking", "motion_blocking_no_leaves"], [], ["x", "", "WORLD_SURFACE"])
        if t == "entity_anchor":
            return of(["eyes", "feet"], [], ["x", ""])
        if t == "swizzle":
            return of(["x", "xyz", "zy", "y"], [], ["xx", "a", "", "xyzx"])
        if t in ("int_range", "float_range"):
            return self.range(t == "float_range")
        if t == "objective":
            return of(["o1", "o1", "o2", "o3", "new"], ["o4", "nothing"], ["", "a b", "é"])
        if t == "objective_criteria":
            return of(["dummy", "trigger", "health", "minecraft.custom:minecraft.jump", "killed_by:pig" if False else "deathCount"], ["minecraft.mined:minecraft.stone", "teamkill.red", "xp", "level", "air"], ["nothing", "", "minecraft.mined:x", "minecraft.custom:minecraft.x", "teamkill.x"])
        if t == "operation":
            return of(["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"], [], ["x", "==", "", "=>"])
        if t == "score_holder":
            return of(["Ann", "n", "big", "Bob", "deep", "@e[tag=every]", "@a", "@s", "#x"], ["*", "nobody", UUIDS["pig"], "@e[tag=nothing]", "@e[limit=1,tag=pig]", '"q"'], ["", "@", "@e["])
        if t == "scoreboard_slot":
            return of(["list", "sidebar", "below_name", "sidebar.team.red"], ["sidebar.team.gold"], ["x", "belowName", "", "sidebar.team.x"])
        if t == "particle":
            return of(["flame", "minecraft:heart", "dust{color:[1,0,0],scale:1}", "block{block_state:stone}", "item{item:apple}"], ["dust{color:16711680,scale:2}", "block{block_state:{Name:stone}}", "vibration{destination:{type:block,pos:[I;1,2,3]},arrival_in_ticks:5}"], ["nothing", "dust", "", "dust{}", "block{block_state:x}", "flame{", "dust{color:[1,0,0],scale:9}"])
        if t == "resource" or t == "resource_or_tag":
            return self.resource(spec["registry"].split(":")[1], t == "resource_or_tag", cmd)
        if t == "resource_location":
            return self.location(name, path)
        if t == "team":
            return of(["t1", "t2", "new"], ["nothing"], ["", "a b"])
        if t == "team_color":
            return of(["red", "blue", "reset", "dark_aqua"], ["gold"], ["x", "", "Red"])
        if t == "hex_color":
            return of(["ff0000", "00FF00"], ["fff", "abc"], ["x", "", "12345", "#ff0000"])
        if t == "time":
            return of(["10", "1d", "2s", "100t", "0", "0.5d"], ["1.5s", "6000", "3t"], ["-1", "a", "1x", "", "1.d", "5 d"])
        if t == "uuid":
            return of(["0-0-0-0-1", UUIDS["pig"]], [], ["x", "0-0-0-0"])
        if t == "dimension":
            return of(["overworld", "minecraft:the_nether", "the_end"], [], ["x", "a:b", "", "Overworld"])
        if t == "dialog":
            return of(["minecraft:server_links", "{type:notice,title:'a'}", "minecraft:quick_actions"], [], ["nothing", "{type:x}", "", "{"])
        if t == "swing_animation":
            return of(["whack", "stab", "none"], [], ["x", "", "WHACK"])
        if t in ("template_mirror", "template_rotation"):
            return of(["none"], [], ["x"])
        raise KeyError(t)

    def resource(self, reg, tag, cmd):
        of = self.of
        good, odd, bad = {
            "advancement": (["f:one", "f:child", "story/root"], ["minecraft:story/mine_stone", "f:nothing"], ["", "F:x"]),
            "attribute": (["max_health", "minecraft:attack_damage", "scale", "movement_speed", "armor"], ["luck", "burning_time", "spawn_reinforcements"], ["nothing", "", "generic.max_health"]),
            "damage_type": (["generic", "minecraft:magic", "fall", "player_attack"], ["out_of_world", "in_fire", "arrow"], ["nothing", ""]),
            "enchantment": (["sharpness", "unbreaking", "minecraft:mending"], ["protection", "silk_touch"], ["nothing", ""]),
            "entity_type": (["marker", "minecraft:pig", "armor_stand", "cow", "text_display", "interaction", "item_display"], ["item", "chest_minecart", "player", "arrow", "experience_orb", "fishing_bobber", "oak_boat", "painting"], ["nothing", "", "x:y"]),
            "recipe": (["stick", "minecraft:chest", "iron_ingot_from_nuggets"], ["bread"], ["nothing", ""]),
            "timeline": (["minecraft:day", "moon"], [], ["nothing", ""]),
            "world_clock": (["overworld", "minecraft:the_end"], [], ["nothing", ""]),
            "worldgen/biome": (["plains", "minecraft:desert", "the_void"], ["badlands"], ["nothing", ""]),
            "mob_effect": (["speed", "minecraft:luck", "regeneration", "glowing"], ["instant_health", "invisibility", "absorption"], ["nothing", ""]),
            "point_of_interest_type": (["home", "minecraft:meeting"], ["lodestone"], ["nothing", ""]),
            "worldgen/structure": (["village_plains", "minecraft:fortress"], ["mansion"], ["nothing", ""]),
        }[reg]
        if tag:
            good, bad = good + ["#minecraft:is_forest" if "biome" in reg else "#minecraft:village" if "poi" in reg or "interest" in reg or "structure" in reg else good[0]], bad + ["#nothing", "#"]
        return of(good, odd, bad)

    def location(self, name, path):
        of, cmd, parent = self.of, path[0], path[-2] if len(path) > 1 else ""
        if cmd == "bossbar" or parent == "bossbar":
            return of(["b:one", "b:two", "b:new"], ["one"], ["B:x", "", "b:"])
        if cmd == "attribute":
            return of(["f:mod", "f:new"], ["x"], ["A", ""])
        if parent == "storage" or name in ("source", "target") and cmd in ("data", "execute", "function"):
            return of(["s:a", "s:a", "s:b"], ["a"], ["S:a", ""])
        if cmd == "playsound" or cmd == "stopsound":
            return of(["entity.pig.ambient", "minecraft:block.stone.break"], ["x:y"], ["", "X"])
        if cmd == "posteffect":
            return of(["minecraft:blur", "minecraft:invert"], ["x:y"], ["", "X"])
        return of(["f:x", "x"], [], ["", "X"])


class Maker:
    """Random ways through vanilla's command tree."""

    def __init__(self, rng, only):
        self.r, self.v = rng, Values(rng)
        with open(os.path.join(HERE, "../../src/assets/commands.json.z"), "rb") as f:
            self.root = json.loads(zlib.decompress(f.read(), 15))
        names = [n for n, _ in self.root["children"]]
        self.first = [n for n in names if n not in LEFT_OUT and (not only or n in only)]

    def node(self, path):
        n = self.root
        for p in path:
            n = dict((a, b) for a, b in n["children"])[p]
        return n

    def command(self, first=None, depth=0):
        name = first or self.r.choice(self.first)
        words, path, node = [name], [name], self.node([name])
        while True:
            if "redirect" in node:
                if not node["redirect"]:
                    # `execute ... run`: any other command.
                    return " ".join(words) + " " + self.command(self.r.choice(self.first if self.first != ["execute"] else ["data", "scoreboard", "say", "tag", "setblock", "tp", "summon", "return"]), depth + 1)
                node, path = self.node(node["redirect"]), list(node["redirect"])
                # Do not go on for ever.
                if len(words) > 16 or depth > 2:
                    return " ".join(words) + " run data get storage s:a n"
            kids = node.get("children", [])
            if not kids or node.get("executable") and self.r.random() < 0.35:
                return " ".join(words)
            name, node = self.r.choice(kids)
            if path == ["execute"] and name == "run" and len(words) < 4 and self.r.random() < 0.6:
                name, node = self.r.choice(kids)
            path = path + [name]
            words.append(name if node["type"] == "literal" else self.v.argument(node["argument"], name, path))

    def broken(self, s):
        """The same with a small mistake somewhere."""
        r = self.r
        i = r.randrange(len(s) + 1)
        k = r.randrange(7)
        if k == 0:
            return s[:i]
        if k == 1:
            return s[:i] + s[i + 1:]
        if k == 2:
            return s[:i] + r.choice(" []{}=,:\"'~^.!#@-0aZ") + s[i:]
        w = s.split(" ")
        j = r.randrange(len(w))
        if k == 3:
            del w[j]
        elif k == 4:
            w.insert(j, w[r.randrange(len(w))])
        elif k == 5:
            w[j] = w[j].upper()
        else:
            w.insert(j, "")
        return " ".join(w)


# ---------- running ----------

HASHES = re.compile(r"@[0-9a-f]{6,8}\b")


# By chance, or as old as the server is; and of players what their client last said.
CHANCE = {"XpSeed", "warden_spawn_tracker.ticks_since_last_warning", "HurtTime", "DeathTime", "Motion"}
SAID = {"OnGround", "Rotation"}


def fields(answer):
    """Everything saved of an entity by the way to it, lists that are sets in order."""
    def walk(v, way):
        if isinstance(v, dict) and v:
            for k, w in v.items():
                yield from walk(w, f"{way}.{k}" if way else k)
        elif way in ("attributes", "active_effects") or way.endswith(".modifiers"):
            for w in v:
                yield from walk({k: x for k, x in w.items() if k != "id"}, f"{way}[{w.get('id')}]")
        else:
            yield way, sorted(v) if way.startswith("recipeBook") and isinstance(v, list) else v

    left = CHANCE | SAID if answer.startswith(("Ann ", "Bob ")) else CHANCE
    return {k: v for k, v in walk(snbt(answer[answer.index("{"):]), "") if k not in left and not k.endswith(".duration")}


def whole(answer):
    return " has the following entity data: {" in answer


def plain(answer, line):
    """Without what differs from run to run in vanilla too."""
    s = HASHES.sub("@", answer)
    if whole(s) and line.startswith("data get entity"):
        try:
            return s[:s.index("{")] + json.dumps(fields(s), sort_keys=True)
        except (IndexError, ValueError):
            pass
    if "scoreboard players list" in line:
        # In the order of a map keyed by addresses.
        head, _, rest = s.partition(":")
        s = head + "|".join(sorted(re.findall(r"\[[^\[]*", rest))) if "[" in rest else s
    if line.startswith("scoreboard players list ") or " score(s):" in s:
        # (By the addresses of the objectives.)
        s = re.sub(r"score\(s\):(.*)", lambda m: "|".join(sorted(re.findall(r"\[.*?\]: -?\d+", m[1]))), s, flags=re.S)
    s = re.sub(r"(duration: |The game time is )\d+", r"\1", s)
    if line.startswith("bossbar get") or line.startswith("waypoint list"):
        # (Lists by entity id or address.)
        s = re.sub(r": (\w+(?:, \w+)+)$", lambda m: ": " + ", ".join(sorted(m[1].split(", "))), s)
    # (Recipes a player knows are a set by address.)
    s = re.sub(r"(recipes|toBeDisplayed): \[(.*?)\]", lambda m: m[1] + "|".join(sorted(m[2].split(", "))), s)
    if "active_effects" in s or line.endswith("active_effects"):
        # In the order of a map keyed by addresses too.
        s = re.sub(r"\[(\{.*?\})\]", lambda m: "[" + ", ".join(sorted(re.findall(r"\{.*?\}", m[1]))) + "]", s)
    if re.search(r"(^|run )/?help", line) or "build_time" in s:
        s = re.sub(r"\((\w[^()]*)\)", lambda m: "|".join(sorted(m[1].split("|"))), re.sub("build_time = .*?(pack|stable)", "\\1", s))
    return s


def same(a, b, line=""):
    return plain(a, line) == plain(b, line)


class Side:
    def __init__(self, rcon, game, name, bots=()):
        self.rcon, self.name, self.game, self.bots = Rcon(rcon), name, game, bots

    def run(self, lines):
        # What an earlier batch made and `prepare` does not know of.
        for kind, listed in (("scoreboard objectives", "scoreboard objectives list"), ("team", "team list"), ("bossbar", "bossbar list")):
            for name in re.findall(r"\[([^\]]+)\]", self.rcon.cmd(listed)):
                self.rcon.cmd(f"{kind} remove {name}")
        for c in prepare():
            self.cmd(c)
        # Rules that `prepare` does not set are as they were, afterwards.
        rules = {r: self.rcon.cmd(f"gamerule {r}") for r in sorted(set(re.findall(r"gamerule (\w+) ", " ".join(lines), re.I)))}
        time.sleep(0.15)
        self.begin()
        out = [self.say(c) for c in lines]
        for r, was in rules.items():
            if " set to " in was:
                self.rcon.cmd(f"gamerule {r} {was.split(' set to ')[1]}")
        return out

    def begin(self):
        """The world is prepared."""

    def say(self, c):
        """One of the random commands."""
        return self.cmd(c)

    def cmd(self, c):
        """Run a command. Who dies of it is back before the next one, on both servers."""
        if c == "wait gone":
            for _ in range(60):
                time.sleep(0.05)
                if all(self.rcon.cmd(f"execute if entity {u}").startswith("Test failed") for u in UUIDS.values()):
                    break
            answer = ""
        elif c.startswith("wait"):
            time.sleep(float(c[4:] or 5) / 20)
            answer = ""
        else:
            answer = self.rcon.cmd(c)
            if DEADLY.search(c):
                time.sleep(0.12)
        dead = [b for b in self.bots if b.died]
        if dead:
            for b in dead:  # (one after the other: it is their order from then on)
                b.back()
                time.sleep(0.06)
            time.sleep(0.15)
        return answer


DEADLY = re.compile(r"\b(kill|damage)\b")


def both(sides, lines):
    out = [None, None]

    def one(i):
        try:
            out[i] = sides[i].run(lines)
        except Exception as e:
            out[i] = e

    ts = [threading.Thread(target=one, args=(i,)) for i in (0, 1)]
    [t.start() for t in ts]
    [t.join() for t in ts]
    for i, o in enumerate(out):
        if isinstance(o, Exception):
            raise RuntimeError(f"{sides[i].name}: {o!r} while running {lines}")
    return out


def apart(v, f, line=""):
    """Of answers of many lines only those that are not in both."""
    if "\n" not in v + f:
        return v, f
    out = [[], []]
    for line in difflib.ndiff(v.split("\n"), f.split("\n")):
        if line[0] in "-+":
            out[line[0] == "+"].append(line[2:])
    return ("\n    ".join(out[0]), "\n    ".join(out[1])) if out != [[], []] else (v, f)


def differing(sides, lines):
    v, f = both(sides, lines)
    return [(i, v[i], f[i]) for i in range(len(lines)) if not same(v[i], f[i], lines[i])]


def shorten(sides, lines, at):
    """The fewest lines before `at` that still make its answers differ."""
    want = lines[at]
    keep = lines[:at]
    # Alone, then with halves left out.
    if differing(sides, [want]):
        return [want]
    step, tries = max(1, len(keep) // 2), 16
    while step >= 1 and keep:
        i = 0
        while i < len(keep):
            tries -= 1
            if tries < 0:
                return keep + [want]
            fewer = keep[:i] + keep[i + step:]
            d = differing(sides, fewer + [want])
            if d and d[-1][0] == len(fewer):
                keep = fewer
            else:
                i += step
        if step == 1:
            break
        step //= 2
    return keep + [want]


def nbt_end(d, i):
    """The strings of a nameless NBT value, and where it ends."""
    def value(kind, i):
        if kind == 8:
            n = struct.unpack(">H", d[i:i + 2])[0]
            return [d[i + 2:i + 2 + n].decode()], i + 2 + n
        if kind in (1, 2, 3, 4, 5, 6):
            return [], i + (0, 1, 2, 4, 8, 4, 8)[kind]
        if kind in (7, 11, 12):
            return [], i + 4 + struct.unpack(">i", d[i:i + 4])[0] * {7: 1, 11: 4, 12: 8}[kind]
        out = []
        if kind == 9:
            of, n = d[i], struct.unpack(">i", d[i + 1:i + 5])[0]
            i += 5
            for _ in range(n):
                got, i = value(of, i)
                out += got
            return out, i
        while d[i]:
            of, n = d[i], struct.unpack(">H", d[i + 1:i + 3])[0]
            i += 3 + n
            got, i = value(of, i)
            out += got
        return out, i + 1
    out, i = value(d[i], i + 1)
    return " ".join(out), i


def players(ports, tabs=False):
    """Two players on each server who do nothing but answer."""
    import javabot

    class Quiet(javabot.Client):
        died = False
        told = None
        heard = None

        def back(self):
            self.died = False
            self.send(12, javabot.vi(0))

        def on_packet(self, pid, data):
            if self.state != "play" or pid in (12, 46, 74):
                super().on_packet(pid, data)
            elif pid == 16 and tabs:
                (_, i), out = javabot.rvi(data, 0), []
                (start, i) = javabot.rvi(data, i)
                (size, i) = javabot.rvi(data, i)
                (n, i) = javabot.rvi(data, i)
                for _ in range(n):
                    (k, i) = javabot.rvi(data, i)
                    text, i = data[i:i + k].decode(), i + k
                    if data[i]:  # (the note: text as NBT)
                        note, i = nbt_end(data, i + 1)
                        text = (text, note)
                    else:
                        i += 1
                    out.append(text)
                self.told = (start, size, out)
                self.heard.set()
            elif pid == 107:
                self.died = struct.unpack(">f", data[:4])[0] <= 0

        def pump(self, secs):
            end = time.time() + secs
            while time.time() < end:
                try:
                    d = self.sock.recv(1 << 16)
                    if not d:
                        raise EOFError(self.name)
                    self.buf += d
                except (socket.timeout, TimeoutError):
                    pass
                for pid, data in self.frames():
                    self.on_packet(pid, data)

    crowd = []
    for p in ports:
        javabot.setup("127.0.0.1", p, "/tmp/cap_fuzz", {})
        for n in ("Ann", "Bob"):
            c = Quiet(n, "/tmp/cap_fuzz")
            c.heard = threading.Event()
            for _ in range(200):
                c.pump(0.05)
                if c.pos:
                    break
            crowd.append(c)

    def pump(c):
        while True:
            c.pump(1)

    for c in crowd:
        threading.Thread(target=pump, args=(c,), daemon=True).start()
    return crowd


# ---------- tab completion ----------

# What clients ask the server about, and what may be typed there.
SELECTORS = ["@a", "@e[type=pig,limit=1]", "@e[tag=every,sort=nearest,gamemode=!creative]", "@s[scores={o1=1..},level=..5,x=1,team=!t1,name=\"Ann\"]", "@n[type=!#minecraft:undead,type=!cow,distance=..5]", "@p[gamemode=!survival,gamemode=!creative,limit=2]",
             "@e[advancements={f:one=true},nbt={a:1},predicate=f:yes,x_rotation=1..3,dx=2]", "Ann", "bo", "@r[sort=random,sort=nearest]", "@e[ type = pig , limit = 1 ] ", "@s[limit=1]", "@q", "00000000-0000-0001-0000-000000000001"]
ASKED = [
    ("advancement grant @a only f:one ", ["a", "b"]), ("advancement revoke Ann only minecraft:adventure/kill_a_mob ", ["minecraft:zombie", "wither", "cre"]), ("advancement grant @s through ", ["minecraft:story/root", "f:one", "adventure/kill", "end"]),
    ("attribute Ann attack_damage modifier remove ", ["f:mod", "f:", "base"]), ("attribute @n[tag=pig] max_health modifier value get ", ["f:mod", "x"]), ("bossbar get ", ["b:one ", "on", "b:"]), ("bossbar set b:one players ", SELECTORS), ("data get storage ", ["s:a ", "b", "s:"]),
    ("data modify storage s:a new set from storage ", ["s:b", "s"]), ("datapack disable ", ["vanilla", "file/fuzz", '"file/fuzz" ', '"f']), ("datapack enable ", ["fuzz2", '"file/off"', "min", "trade"]), ("datapack enable x after ", ["van", '"file']),
    ("deop ", SELECTORS + ["An"]), ("op ", SELECTORS + ["Bo"]), ("ban ", SELECTORS), ("kick ", SELECTORS), ("pardon ", ["Griefer", "gr", "@"]), ("pardon-ip ", ["1.2.3.4", "1."]), ("whitelist add ", SELECTORS + ["B"]), ("whitelist remove ", ["Carl", "c", "@a"]),
    ("execute if function ", ["f:one", "#f:all", "#", "tw"]), ("function ", ["f:three {a:1}", "#f:a", "f:", "#a"]), ("execute if score ", SELECTORS), ("execute if score Ann o1 = ", SELECTORS), ("execute store result score ", SELECTORS), ("execute store success bossbar ", ["b:two value", "tw"]),
    ("execute store result storage ", ["s:a x int 1", "s:"]), ("execute as @a at @s run scoreboard players get ", SELECTORS), ("schedule clear ", ["f:one", "f"]), ("schedule function ", ["f:one 5t", "f:two 1d replace", "#f:all 3"]), ("place template ", ["minecraft:igloo/top 0 0 0 none left_right 0.5 1", "igloo", "village/plains/houses", "bot"]),
    ("random reset ", ["*", "minecraft:chests/simple_dungeon", "ent"]), ("random value 1..5 ", ["f:x", "min"]), ("recipe give @a ", ["*", "minecraft:oak_planks", "f:r", "wool", "firework"]), ("scoreboard players enable @a ", ["o3", "o"]), ("scoreboard players enable @e[tag=pig] ", ["o3"]),
    ("scoreboard players set ", SELECTORS), ("scoreboard players get ", SELECTORS), ("scoreboard players reset ", SELECTORS + ["*"]), ("scoreboard players operation Ann o1 += ", SELECTORS), ("scoreboard players set Ann ", ["o1 5", "o", "one"]), ("team join t1 ", SELECTORS), ("team join ", ["t1 Ann", "t", "x"]),
    ("tag Ann remove ", ["new", "t"]), ("tag @e[tag=every] remove ", ["every", "pig", "g"]), ("trigger ", ["o3 set 5", "o"]), ("stopwatch query ", ["w:a", "w"]), ("stopwatch remove ", ["w:a"]), ("execute if stopwatch ", ["w:a 1..", "a"]), ("time set ", ["day", "minecraft:noon", "5t", "12d", "mid"]),
    ("time query ", ["day", "gametime", "minecraft:day", "moon"]), ("time of minecraft:overworld set ", ["day", "nig"]), ("time of minecraft:the_end query ", ["x", "min"]), ("loot give @a loot ", ["minecraft:chests/simple_dungeon", "sheep", "entities/s"]), ("execute if predicate ", ["f:yes", "f:"]),
    ("item modify entity @s hotbar.0 ", ["f:mod", "f"]), ("test run ", ["always_pass", "min"]), ("place structure ", ["minecraft:village_plains", "vil", "pyr"]), ("place jigsaw ", ["minecraft:village/plains/houses", "bas"]), ("place feature ", ["minecraft:oak", "tre"]), ("locate structure ", ["#minecraft:village", "#v", "man"]), ("locate poi ", ["#a", "me"]),
    ("execute positioned ", ["~ ~ ~", "1 2", "^ ^", "over world", "as @s", ""]), ("execute in ", ["minecraft:the_nether", "ov"]), ("execute anchored ", ["eyes", "f"]), ("gamemode ", ["creative @a", "sp"]), ("spreadplayers ", ["~ ~ 5 5 false @a", "1", "^"]), ("scoreboard objectives setdisplay ", ["sidebar.team.red", "bel", "blue"]),
    ("scoreboard objectives add x ", ["dummy", "minecraft.mined:minecraft.stone", "teamkill.red", "stone", "level"]), ("item replace entity @s ", ["container.5 with stone", "armor.head", "chest", "horse.1"]), ("team modify t1 color ", ["dark_red", "red", "g"]), ("execute summon ", ["pig", "min"]), ("tick step ", ["1t", ""]), ("tick rate ", ["2"]),
    ("execute as ", SELECTORS), ("", ["scoreboard", "e", "tp", "whitelist", "msg", "xp"]), ("execute run ", ["scoreboard players set An", "sum", "data get storage s:"]), ("tellraw ", SELECTORS), ("msg ", SELECTORS), ("dialog show @a ", ["minecraft:quick_actions", "ser"]), ("debug function ", ["f:one", "#"]),
]


def tab(a):
    """Half-typed commands: what each server suggests."""
    import javabot
    crowd = players(a.ports[2:], tabs=True)
    sides = [Side(a.ports[0], a.ports[2], "vanilla", crowd[:2]), Side(a.ports[1], a.ports[3], "flint", crowd[2:])]
    more = ["op Ann", "ban Griefer", "ban-ip 1.2.3.4", "whitelist add Carl", "stopwatch remove w:a", "stopwatch create w:a", "schedule function f:one 1000s replace", "op Bob" if a.s % 2 else "deop Bob", "gamemode creative @a", "attribute Ann attack_damage modifier add f:mod 1 add_value",
            "attribute @e[tag=pig,limit=1] max_health modifier add f:x 1 add_value", "tag Ann add new", "tag Ann add t1", "random value 1..5 f:x", "random reset f:x"]
    both(sides, more)
    r = random.Random(a.s)
    m = Maker(r, set(filter(None, a.c.split(","))))
    texts = []
    while len(texts) < a.n * a.k:
        if r.random() < 0.7 and not a.c:
            head, tails = r.choice(ASKED)
            c = head + r.choice(tails)
            cut = r.randint(max(0, len(head) - 1), len(c))
        else:
            c = m.command()
            cut = r.randint(0, len(c))
        c = c[:cut]
        if r.random() < 0.05:
            c = c.swapcase()
        texts.append(("" if r.random() < 0.05 else "/") + c)
    answers = [{}, {}]

    def ask(i, j):
        bot = sides[i].bots[j]
        for n in range(j, len(texts), 2):
            bot.told = None
            bot.send(15, javabot.vi(n) + javabot.st(texts[n]))
            end = time.time() + 5
            while bot.told is None and time.time() < end:
                bot.heard.wait(0.5)
                bot.heard.clear()
            answers[i][n] = bot.told

    ts = [threading.Thread(target=ask, args=(i, j)) for i in (0, 1) for j in (0, 1)]
    [t.start() for t in ts]
    [t.join() for t in ts]
    seen, own = {}, []
    for n, c in enumerate(texts):
        v, f = answers[0].get(n), answers[1].get(n)
        if v == f:
            continue
        if v and f and n % 2 and not a.s % 2 and not re.match(r"/?\S+ (?!value \S+ $)", c):
            # Vanilla's server also names the commands somebody may not use (their client, which
            # knows its own, never asks for them). Flint's does not.
            continue
        if v and v[2] and f and not f[2]:
            # Clients complete items, blocks, particles and written-out data by themselves: there
            # Flint's server says nothing.
            own.append((f"{c} ({sides[0].bots[n % 2].name}, {n})", v[2]))
            continue
        gone = [x for x in (v or (0, 0, []))[2] if x not in (f or (0, 0, []))[2]]
        new = [x for x in (f or (0, 0, []))[2] if x not in (v or (0, 0, []))[2]]
        key = (re.sub(r"\d+", "", str(gone[:2])), re.sub(r"\d+", "", str(new[:2])))
        seen[key] = seen.get(key, 0) + 1
        if seen[key] > 1:
            continue
        print(f"--- {c!r} ({sides[0].bots[n % 2].name}, {n})")
        print("  V", str(v and v[:2]), len(v[2]) if v else None, "only there:", str(gone[:6])[:300])
        print("  F", str(f and f[:2]), len(f[2]) if f else None, "only there:", str(new[:6])[:300])
    shown = set()
    for c, there in own:
        key = " ".join(re.sub(r"[^a-z ].*", "", w) for w in c.split(" ")[:3])
        if key not in shown or a.v:
            shown.add(key)
            print("left to clients:", repr(c)[-150:], [x[0] if isinstance(x, tuple) else x for x in there[:3]])
    print(f"{len(own)} left to clients, {len(texts)} questions, {sum(seen.values())} answers differ, {len(seen)} kinds; {sum(1 for x in answers[0].values() if x and x[2])} with an answer")


def main():
    if sys.argv[1:2] == ["--pack"]:
        return write_pack(sys.argv[2])
    p = argparse.ArgumentParser()
    p.add_argument("ports", nargs=4, type=int)
    p.add_argument("-n", type=int, default=20)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-c", default="")
    p.add_argument("-k", type=int, default=40)
    p.add_argument("-m", type=float, default=0.2)
    p.add_argument("-b", default="", help="only these batches: 3,8")
    p.add_argument("--tab", action="store_true", help="compare tab completion")
    p.add_argument("-v", action="store_true")
    p.add_argument("--show", type=int, default=0, help="only print so many commands")
    a = p.parse_args()
    only = set(filter(None, a.c.split(",")))
    if a.show:
        m = Maker(random.Random(a.s), only)
        for _ in range(a.show):
            print(m.command())
        return
    for port in a.ports[:2]:  # (an earlier run's last batch may have left it on)
        Rcon(port).cmd("whitelist off")
    if a.tab:
        return tab(a)
    crowd = players(a.ports[2:])
    batches(a, [Side(a.ports[0], a.ports[2], "vanilla", crowd[:2]), Side(a.ports[1], a.ports[3], "flint", crowd[2:])], PROBES)
    del crowd


def batches(a, sides, probes, left_out=LEFT_OUT):
    """Batches of random commands on both sides, and what differs of their answers and of `probes`."""
    only = set(filter(None, a.c.split(",")))
    total, seen = 0, set()
    for n in map(int, a.b.split(",")) if a.b else range(a.n):
        m = Maker(random.Random(a.s * 100000 + n), only)
        lines = []
        while len(lines) < a.k:
            c = m.command()
            if m.r.random() < a.m:
                c = m.broken(c)
            if re.search(r"random_tick_speed \d{5}", c, re.I):  # (vanilla would be at it for hours)
                continue
            if len(c.encode()) < 1300 and "\n" not in c and c.split(" ")[0].lstrip("/") not in left_out:
                lines.append(c)
        # (A border on its way is read at some moment.)
        moving = any(re.search(r"worldborder (set|add) \S+ \S", c) for c in lines)
        lines += [c for c in probes if not (moving and c == "worldborder get")]
        total += a.k
        if a.v:
            print("\n".join(lines[: a.k]))
        first = differing(sides, lines)
        if not first:
            continue
        again = {i for i, _, _ in differing(sides, lines)}
        first = [d for d in first if d[0] in again]
        told = 0
        for i, v, f in first:
            v, f = apart(v, f, lines[i])
            key = (re.sub(r"[^a-zA-Z ]+", "", v)[:60], re.sub(r"[^a-zA-Z ]+", "", f)[:60], lines[i].split(" ")[0])
            if key in seen or told >= 12:
                continue
            seen.add(key)
            told += 1
            short = shorten(sides, lines, i)
            again = both(sides, short)
            if not same(again[0][-1], again[1][-1], short[-1]):
                v, f = again[0][-1], again[1][-1]
            print(f"--- batch {n}")
            for c in short:
                print("  ", c)
            if whole(v) and whole(f) and short[-1].startswith("data get entity"):
                a_v, a_f = fields(v), fields(f)
                for k in sorted(k for k in a_v.keys() | a_f.keys() if a_v.get(k) != a_f.get(k)):
                    print(f"  {k}: V {json.dumps(a_v.get(k))[:300]}  F {json.dumps(a_f.get(k))[:300]}")
                continue
            v, f = apart(v, f, short[-1])
            print("  V", v[:5000])
            print("  F", f[:5000])
            sys.stdout.flush()
    print(f"{total} commands, {len(seen)} kinds of differences")


if __name__ == "__main__":
    main()
