#!/usr/bin/env python3
"""Play with real data packs on vanilla and on Flint, and compare what comes of it.

    pack_play.py <vanilla rcon port> <flint rcon port> <vanilla game port> <flint game port> REPORTS
                 PACK.zip [PACK.zip ...] [-n FUNCTIONS] [-s SEED] [-o FUNCTION,...] [-a] [-2] [-v] [-l LINES]
                 [-c COMMAND]... [-t WORDS]

Both servers: flat worlds of one seed, offline mode, RCON (password "parity"), pause-when-empty 0,
just started with these packs (real_packs.py fetches some); REPORTS is the folder with packets.json
and registries.json of vanilla's data generator.

Ann joins both (and with -2 Bob, who stands by). The game stands still and goes on tick by tick, so that both servers are equally far.
First she does what players do (an item in the hand, clicks, blows, sneaking, blocks put down and
broken; -a leaves that out), then the packs' functions run as and where she is, -n of them drawn by
the seed. After every one of them all that is left is compared: scores, storages, teams, boss bars,
every entity, the player, and all that the player's client was told. Packs roll dice, so with a
difference both servers go back to the start and play the same again: what differs each time counts,
unless vanilla's own answers differ from time to time in the same way.
With -c nothing but these commands is done, in this order, and with -t all is printed that Ann is told by whatever has WORDS (a
regular expression) in its name.
"""
import argparse
import collections
import concurrent.futures
import io
import json
import os
import random
import re
import struct
import sys
import threading
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import command_fuzz as cf
import java_diff
import javabot
import typed_fuzz as tf
from java_diff import rvi
from javabot import pos_long, st, vi

ID = r"[a-z0-9_.-]+:[a-z0-9_./-]+"
UUID = re.compile(r"\b[0-9a-f]{1,8}(-[0-9a-f]{1,4}){3}-[0-9a-f]{1,12}\b")
# Of what a client is told: what goes by the clock, or what `state` reads anyway.
QUIET = tf.QUIET | set("""set_time set_health set_experience entity_position_sync move_entity_pos move_entity_rot move_entity_pos_rot
rotate_head set_entity_motion update_attributes player_info_update award_stats ticking_state ticking_step teleport_entity
level_chunk_with_light light_update chunk_batch_start chunk_batch_finished forget_level_chunk set_chunk_cache_center custom_payload
keep_alive update_recipes commands update_tags""".split())
FLOOR = ["fill -16 -60 -16 15 -45 15 air", "fill -16 -61 -16 15 -61 15 grass_block", "fill -16 -63 -16 15 -62 15 dirt"]


SPAWNER = 'minecraft:mob_spawner {"Delay": 20.0, "MaxNearbyEntities": 6.0, "MaxSpawnDelay": 800.0, "MinSpawnDelay": 200.0, "RequiredPlayerRange": 16.0, "SpawnCount": 4.0, "SpawnRange": 4.0}'


class Pack:
    """What the files of some packs name."""

    def __init__(self, paths):
        self.functions, self.storages, text = {}, set(), []
        for p in paths:
            with zipfile.ZipFile(p) as z:
                for n in z.namelist():
                    m = re.search(r"(?:^|/)data/([^/]+)/function/(.+)\.mcfunction$", n)
                    if m and re.fullmatch(ID, f"{m[1]}:{m[2]}"):
                        t = z.read(n).decode(errors="replace")
                        text.append(t)
                        self.functions.setdefault(f"{m[1]}:{m[2]}", t)
        for t in text:
            self.storages |= set(re.findall(rf"\bstorage\s+({ID})", t))

    def arguments(self, f):
        """Something for each `$(name)` of a function."""
        names = sorted(set(re.findall(r"\$\((\w+)\)", "\n".join(x for x in self.functions[f].split("\n") if x.lstrip().startswith("$")))))
        return " {" + ",".join(f"{n}:1" for n in names) + "}" if names else ""


SEEN = {}


def unordered(x):
    """Effects and enchantments lie in tables by address in vanilla, another order in each run: the
    particles of a mob's effects (17: how many, each 1c and a colour) are put in order here. A display that is not turned (13,
    14) says so if it was summoned otherwise and changed at once: Flint tells only what it is."""
    in_order = lambda m, size: m[1] + "".join(sorted(m[2][i:i + size] for i in range(0, len(m[2]), size)))
    x = re.sub(r" ?1[34]:t40=0{24}3f800000", "", x)
    x = re.sub(r"(t17=0[2-9])((?:1cff[0-9a-f]{6}){2,})", lambda m: in_order(m, 10), x)
    # (What lies in a compound or on an item, enchantments too, has an order of its own on each
    # side: of the same bytes in another order, the first seen stands for all.)
    least = 4 if x.startswith("set_equipment") else 30
    return re.sub(rf"\b(?:[0-9a-f]{{2}}){{{least},}}\b", lambda m: SEEN.setdefault(bytes(sorted(bytes.fromhex(m[0]))), m[0]), x)


class Watcher(tf.Bot):
    """Keeps what it hears of each entity together: what is left of it counts, not in which order
    the entities were told, nor what came and went at once, nor what was told before (vanilla
    tells the same swirls again whenever an effect changes)."""

    def __init__(self, name):
        self.now, self.held, self.known, self.lost, self.window = {}, {}, set(), set(), 0
        super().__init__(name)

    def norm(self, name, d):
        said = super().norm(name, d)
        if name in ("open_screen", "container_close"):
            self.window = rvi(d, 0)[0] if name == "open_screen" else 0
        if name == "respawn":  # (The client forgets them all; vanilla takes each away first.)
            self.now.clear()
            self.held.clear()
            # (Flint leaves them to the client. Vanilla tells of them again once the client moves,
            # which a bot that only stands there does not.)
            self.lost, self.known = self.known, set()
        # (What a client writes there by itself as it gets on something: Flint says it for a seat that the
        # client is only told of at the end of the tick.)
        if name == "system_chat" and "mount.onboard" in str(said):
            return []
        if self.lost:
            if name == "add_entity":
                self.lost.discard(rvi(d, 0)[0])
            elif name == "entity_event" and int.from_bytes(d[:4], "big") in self.lost:
                return []
            elif name in ("set_entity_data", "update_attributes", "damage_event") and rvi(d, 0)[0] in self.lost:
                return []
        if name not in ("add_entity", "set_entity_data", "remove_entities"):
            return said
        if name == "remove_entities":
            n, j = rvi(d, 0)
            for x in said:
                e, j = rvi(d, j)
                self.known.discard(e)
                if e in self.lost:
                    self.lost.discard(e)
                    continue
                self.now.setdefault(e, {})["gone"] = x
                self.held.pop(e, None)
            return []
        e = self.now.setdefault(rvi(d, 0)[0], {})
        if name == "add_entity":
            e.clear()
            e["new"] = said
            self.held.pop(rvi(d, 0)[0], None)
            self.known.add(rvi(d, 0)[0])
        for x in said if name == "set_entity_data" else ():
            m = re.match(r"(\S+) (\d+)(.*)", x, re.S)
            if m[1] == "tnt" and m[2] == "8":
                continue  # (Its fuse: vanilla tells it every tick, Flint leaves the counting to the client.)
            e[int(m[2])] = (m[1], m[3])
        return []

    def heard(self):
        now, self.now = self.now, {}
        for i, e in list(now.items()):  # (The listener may just be at its last word.)
            gone, new = e.pop("gone", None), e.pop("new", None)
            if gone and new:
                continue
            if new:
                yield "add_entity", f"{new} " + " ".join(f"{k}{v[1]}" for k, v in sorted(e.items()))
            elif gone:
                yield "remove_entities", gone
            else:
                held = self.held.setdefault(i, {})
                yield from (("set_entity_data", f"{v[0]} {k}{v[1]}") for k, v in sorted(e.items()) if held.get(k) != v)
            if not gone:
                self.held.setdefault(i, {}).update(e)


class Side:
    def __init__(self, name, rcon, game, pack, names=("Ann",), far=0):
        self.far = far
        self.name, self.r, self.pack, self.long, self.away, self.names = name, cf.Rcon(rcon), pack, {}, False, names
        for c in ("tick unfreeze", "tick rate 20", "gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false", "gamerule random_tick_speed 0", "gamerule respawn_radius 0", "gamerule immediate_respawn true",
                  "gamerule natural_health_regeneration false", "gamerule spawn_phantoms false", "gamerule max_command_sequence_length 20000", "time set 18000", "weather clear 1000000", "difficulty normal", "setworldspawn 0 -60 0", "forceload add -16 -16 15 15"):
            self.r.cmd(c)
        self.game, self.seq = game, 0
        self.hand = 0  # (1: clicks come from the other hand.)
        self.join()
        for n in names:
            self.r.cmd(f"op {n}")
        time.sleep(1.5)
        for c in ("tick freeze", "tick rate 200"):
            self.r.cmd(c)
        time.sleep(0.3)
        self.seen = [len(b.log) for b in self.bots]

    def join(self):
        self.bots = tf.join(self.game, self.names, Watcher)
        self.bot, self.seen = self.bots[0], [0] * len(self.bots)

    def leave(self):
        """Everybody goes. (Vanilla tells them first, and takes them off its list a tick later.)"""
        for n in self.names:
            self.r.cmd(f"kick {n}")
        for _ in range(200):
            if all(b.gone for b in self.bots) and not any(n in self.r.cmd("list") for n in self.names):
                break
            time.sleep(0.01)

    def back(self):
        for b in self.bots:
            if b.died:
                b.back()
                time.sleep(0.15)

    def now(self):
        # (Vanilla puts what RCON asks while a function waits for land into that function's queue, says
        # nothing, and gives all the answers at once later.)
        return int((re.findall(r"is (\d+) tick", self.r.cmd("time query gametime")) or [0])[-1])

    def step(self, n):
        """So many ticks."""
        goal = self.now() + n
        self.r.cmd(f"tick step {n}")
        for _ in range(400 + n):
            time.sleep(0.004)
            if self.now() >= goal:
                break
        self.back()

    def do(self, act):
        """One thing: a command, or something Ann's client sends."""
        b = self.bot
        self.seq += 1
        if isinstance(act, str):
            if len(act) > 1400:  # (Vanilla's RCON takes no longer ones: by way of a storage.)
                line, given = act[:-1].split(" {", 1)
                given = given.split(",")
                for i in range(0, len(given), 40):
                    self.r.cmd("data merge storage play:arguments {" + ",".join(given[i:i + 40]) + "}")
                act = line + " with storage play:arguments"
            return self.r.cmd(act)
        if b.gone:
            return ""
        what, *more = act
        if what == "rest":  # (Players' ticks go on in a frozen game.)
            time.sleep(more[0])
            b.send(13)  # (`client_tick_end`: it stands still by now.)
        elif what == "hold":
            b.send(54, struct.pack(">h", more[0]))
        elif what == "use":
            b.send(67, vi(self.hand) + vi(self.seq) + struct.pack(">ff", 0.0, 30.0))
        elif what == "release":
            b.send(41, vi(6) + pos_long(0, 0, 0) + b"\0" + vi(0))
        elif what == "click":
            b.send(66, vi(self.hand) + pos_long(*more[0]) + vi(more[1]) + struct.pack(">fff", 0.5, 1.0, 0.5) + b"\0\0" + vi(self.seq))
        elif what == "dig":
            b.send(41, vi(0) + pos_long(*more[0]) + bytes([1]) + vi(self.seq))
        elif what == "drop":
            b.send(41, vi(5) + pos_long(0, 0, 0) + b"\0" + vi(0))
        elif what == "swap":
            b.send(41, vi(8) + pos_long(0, 0, 0) + b"\0" + vi(0))
        elif what == "sneak":
            b.send(43, bytes([32 if more[0] else 0]))
        elif what == "sprint":
            b.send(42, vi(b.id) + vi(1 if more[0] else 2) + vi(0))
        elif what in ("hit", "touch"):
            e = next((i for i, k in reversed(b.ents.items()) if k == more[0]), 0)
            if what == "hit":
                b.send(1, vi(e))
                b.send(46)
            else:
                b.send(26, vi(e) + vi(self.hand) + b"\0\0")
        elif what == "menu":  # (In a screen: clicks as (slot, button, mode), or a word and what goes with it; `bedrock_side.py` takes the second list.)
            for m in more[0]:
                w = vi(b.window)
                if m[0] == "rest":
                    time.sleep(m[1])
                elif m[0] == "button":
                    b.send(17, w + vi(m[1]))
                elif m[0] == "name":
                    b.send(49, st(m[1]))
                elif m[0] == "trade":
                    b.send(52, vi(m[1]))
                elif m[0] == "creative":  # (Slot, item number, how many.)
                    b.send(57, struct.pack(">h", m[1]) + (vi(m[3]) + vi(m[2]) + b"\0\0" if m[3] else b"\0"))
                elif m[0] == "beacon":
                    b.send(53, b"".join(b"\0" if e is None else b"\1" + vi(e) for e in m[1:]))
                else:
                    b.send(18, w + vi(1 << 14) + struct.pack(">h", m[0]) + bytes([m[1]]) + vi(m[2]) + vi(0) + b"\0")
                time.sleep(0.03)
        elif what == "close":
            b.send(19, vi(b.window or 1))
            b.window = 0
        elif what == "walk":
            x, y, z = more
            b.send(30, struct.pack(">ddd", x, y, z) + b"\x01")
        b.send(13)
        b.send(38, struct.pack(">q", self.seq))
        time.sleep(0.02)
        return ""

    def look(self):
        """All there is to see, by name."""
        r = self.r.cmd
        out = {"objectives": r("scoreboard objectives list")}
        holders = r("scoreboard players list")
        names = holders.split(": ", 1)[1].split(", ") if ": " in holders else []
        own = [n for n in names if UUID.fullmatch(n)]
        out["holders"] = ", ".join(sorted(n for n in names if n not in own)) + f" and {len(own)} entities"
        for n in names[:300]:
            said = cf.plain(r(f"scoreboard players list {n}"), "scoreboard players list x")
            if n in own:
                out.setdefault("scores of entities", []).append(re.sub(r"^.*? has", "somebody has", said))
            else:
                out[f"scores of {n}"] = said
        for s in sorted(self.pack.storages):
            # (Vanilla's text ends after 65,536 pieces, Flint's does not. Tables that long are not looked at every time.)
            wait, said = self.long.get(s, (0, ""))
            if wait == 0:
                said = r(f"data get storage {s}")[:65000]
                wait = 30 if len(said) > 20000 else 0
            self.long[s] = (max(wait - 1, 0), said)
            out[f"storage {s}"] = said
        for kind in ("bossbar", "team"):
            listed = r(f"{kind} list")
            out[kind] = listed.split(": ")[0] + ": " + ", ".join(sorted(re.findall(r"\[[^\]]*\]", listed)))
        everyone = r("execute as @e[type=!player] run data get entity @s")
        for one in re.split(r"(?<=\})\n?(?=[^\n{}\[\],]+ has the following entity data: \{)", everyone):
            if one.strip():
                out.setdefault("entities", []).append(self.entity(one))
        out["entities"] = sorted(out.get("entities", []))
        out["scores of entities"] = sorted(out.get("scores of entities", []))
        time.sleep(0.03)
        for i, n in enumerate(self.names):
            of = f" {n}" if i else ""
            out["player" + of], out["tags" + of] = self.entity(r(f"data get entity {n}")), r(f"tag {n} list")
            out["thrown out" + of] = str(self.bots[i].gone)
            out["told" + of] = self.told(i)
        return {k: "\n".join(v) if isinstance(v, list) else self.nameless(v) for k, v in out.items()}

    def told(self, i):
        """What one of the clients heard since the last look."""
        bot = self.bots[i]
        log, self.seen[i] = bot.log[self.seen[i]:], len(bot.log)
        # (Her own slots are read above, and by the hundred told again; pitches are chance.)
        log = [("", n, re.sub(r" pitch \S+$", "", x)) for _, n, x in log if n not in QUIET and not (n.startswith("container_set_") and x.startswith("window own"))]
        # (Far away water may still flow from when the world was made.)
        log = [x for x in log if not ((m := re.match(r"\((-?\d+), -?\d+, (-?\d+)\)", x[2])) and max(abs(int(m[1])), abs(int(m[2]))) > 20)]
        # (A new spawner is as the client makes it; recipes come in packets of any size.)
        log = [x for x in log if not (x[1] == "block_entity_data" and x[2].endswith(SPAWNER))]
        new = bytes.fromhex("".join(x for _, n, x in log if n == "recipe_book_add"))
        log = [x for x in log if x[1] != "recipe_book_add"] + [("", "recipe_book_add", f"{len(new)} bytes, sum {sum(new)}")] * bool(new)
        log += [("", *x) for x in bot.heard()]
        told = sorted(f"{n} {x}" for n, x in java_diff.heard([x for x in log if x[1] != "set_entity_data"], "")) + sorted(f"{n} {x}" for _, n, x in log if n == "set_entity_data")
        return [unordered(x) for x in told]

    def nameless(self, x):
        x = re.sub(r"\[I; ?-?\d+, ?-?\d+, ?-?\d+, ?-?\d+\]", "[some uuid]", x)
        return UUID.sub(lambda m: m[0] if m[0] in cf.UUIDS.values() else "(a uuid)", x)

    def entity(self, said):
        try:
            v = cf.fields(said)
        except (IndexError, ValueError):
            return self.nameless(said)
        left = ("UUID", "Age", "PortalCooldown", "Air", "fall_distance", "TicksFrozen", "foodExhaustionLevel", "foodTickTimer", "DataVersion", "seenCredits", "SleepTimer", "LastDeathLocation", "recipeBook", "LastGossipDecay", "LastRestock")
        v = {k: x for k, x in v.items() if k.split(".")[0] not in left and not k.startswith("attributes[") and "Lookup" not in k}
        if "Item.id" in v and "PickupDelay" in v:  # (Thrown any way.)
            v = {k: x for k, x in v.items() if k not in ("Pos", "Rotation", "OnGround")}
        if "Pos" in v:
            v["Pos"] = [round(float(str(x).rstrip("d")), 2) + 0.0 for x in v["Pos"]]
        return self.nameless(said[:said.index(" has the")] + " " + json.dumps(v, sort_keys=True))

    def reset(self):
        """Back to how it was, with the packs' own `load` once more."""
        self.long.clear()
        r = self.r.cmd
        if any(b.gone for b in self.bots):
            self.leave()
            self.join()
        for c in (*(x for n in self.names for x in (f"gamemode survival {n}", f"execute as {n} run ride @s dismount")), "execute as @e[type=!player] run data merge entity @s {DeathTime:19s}", "kill @e[type=!player]"):
            r(c)
        self.step(2)
        for n in self.names:
            r(f"clear {n}")  # (What falls from somebody far away may be out of sight before it is taken away.)
            r(f"kill {n}")  # (A new body.)
        time.sleep(0.1)
        self.back()
        self.r.cmd("kill @e[type=!player]")
        self.step(1)
        own = [x.replace("Ann", n) for n in self.names for x in ("clear Ann", "effect clear Ann", "xp set Ann 0 levels", "xp set Ann 0 points", "advancement revoke Ann everything", "title Ann reset", "title Ann clear", f"tp Ann {0.5 - 3 * self.names.index(n)} -60 0.5 0 0")]
        for c in ("kill @e[type=!player]", "scoreboard players reset *", *own, "random reset *",
                  "gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false", "gamerule random_tick_speed 0", "time set 18000", "difficulty normal", *FLOOR):
            r(c)
        if self.far:
            r(f"tp Bob {self.far} -60 0.5 0 0")
        for n in self.names:
            for t in re.findall(r"tag\(s\): (.*)", r(f"tag {n} list")):
                for name in t.split(", "):
                    r(f"tag {n} remove {name}")
        if self.away:
            self.leave()
            self.step(2)
            r("scoreboard players reset *")
        for s in self.pack.storages:
            said = r(f"data get storage {s}")
            if "{" in said:
                for k in top_keys(said[said.index("{"):]):
                    r(f"data remove storage {s} {json.dumps(k)}")
        for b in re.findall(r"\[([^\]]+)\]", r("bossbar list")):
            r(f"bossbar remove {b}")
        r("function #minecraft:load")
        r("gamerule max_command_sequence_length 20000")  # (Some take the limit away, and have loops without an end.)
        if self.away:
            self.join()
            for n in self.names:
                r(f"advancement revoke {n} everything")
        self.do(("hold", 0))
        self.step(20)
        self.look()

    def play(self, acts):
        said = [self.do(a) for a in acts]
        self.step(3)
        seen = self.look()
        seen["said"] = self.nameless("\n".join(cf.plain(x, a) for a, x in zip(acts, said) if isinstance(a, str)))
        return seen


def top_keys(snbt):
    """The names at the top of printed data."""
    out, depth, i, at = [], 0, 0, None
    while i < len(snbt):
        c = snbt[i]
        if c in "\"'":
            j = i + 1
            while j < len(snbt) and snbt[j] != c:  # (A very long answer ends anywhere.)
                j += 2 if snbt[j] == "\\" else 1
            if depth == 1 and at is not None and snbt[j + 1:j + 2] == ":":
                out.append(snbt[i + 1:j])
                at = None
            i = j
        elif c in "{[":
            depth += 1
            at = i + 1 if depth == 1 else at
        elif c in "}]":
            depth -= 1
        elif c == ":" and depth == 1 and at is not None:
            out.append(snbt[at:i].strip())
            at = None
        elif c == "," and depth == 1:
            at = i + 1
        i += 1
    return [k for k in out if k]


ITEMS = """carrot_on_a_stick warped_fungus_on_a_stick stick bow apple ender_eye snowball writable_book iron_axe iron_pickaxe diamond_hoe shears
flint_and_steel water_bucket spyglass goat_horn clock compass paper feather blaze_rod nether_star totem_of_undying armor_stand item_frame oak_sign chest crafting_table barrel
torch lever red_bed white_shulker_box ender_chest anvil lodestone player_head sponge""".split()


def scenes(r):
    """What players do."""
    yield "wait", []
    for i in r.sample(ITEMS, 14):
        yield f"{i} in the air", [f"item replace entity Ann weapon.mainhand with {i}", ("use",)]
        yield f"{i} let go", [("release",)]
        yield f"{i} on the ground", [("click", (0, -61, 2), 1)]
        yield f"{i}: on what is there now", [("click", (0, -60, 2), 1), ("close",)]
        yield f"{i} cleared", ["clear Ann", "setblock 0 -60 2 air"]
    yield "sneaking", [("sneak", True)]
    yield "standing up", [("sneak", False)]
    for kind in ("zombie", "cow", "villager", "sheep", "armor_stand"):
        yield f"a {kind}", [f"summon {kind} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,Health:4f}}"]
        yield f"a hand on the {kind}", [("touch", kind)]
        yield "strength for a blow", ["item replace entity Ann weapon.mainhand with iron_sword", ("rest", 0.7)]
        yield f"a blow to the {kind}", [("hit", kind)]
        yield f"the {kind} killed", [f"execute as @e[type={kind}] run damage @s 100 player_attack by Ann"]
        yield f"the {kind} gone", ["execute as @e[type=!player,type=!marker] run kill @s"]
    for block in ("oak_log", "stone", "diamond_ore", "wheat[age=7]", "spawner", "oak_leaves"):
        yield f"{block} there", ["gamemode creative Ann", f"setblock 1 -60 1 {block}"]
        yield f"{block} broken", [("dig", (1, -60, 1))]
        yield f"{block} there again", ["gamemode survival Ann", "item replace entity Ann weapon.mainhand with netherite_pickaxe[enchantments={efficiency:255}]", f"setblock 1 -60 1 {block}"]
        yield f"{block} mined", [("dig", (1, -60, 1))]
    yield "things dropped", ["give Ann diamond 3", ("hold", 1), ("drop",)]
    yield "hands swapped", [("swap",)]
    yield "a jump", [("walk", 0.5, -59.6, 0.5)]
    yield "a walk", [("walk", 0.7, -60, 0.9)]
    yield "hurt", ["damage Ann 5 generic"]
    yield "dead", ["damage Ann 1000 generic"]
    yield "alive again", []


LOOSE = set()  # what vanilla itself has another number for each time (counts of players' own ticks)


def differing(a, b):
    same = lambda k, x, y: x == y or k in LOOSE and masked(x) == masked(y)  # noqa: E731
    return {k: (a.get(k, ""), b.get(k, "")) for k in sorted(a.keys() | b.keys()) if not same(k, a.get(k, ""), b.get(k, ""))}


def chance(line):
    """What dead mobs and players leave behind, and how it flies, is chance in vanilla itself."""
    return re.match(r"(remove_entities|set_entity_data|take_item_entity|add_entity) (item|experience_orb)\b|set_entity_data me 18=|Experience Orb ", line)


def orbs(name, line):
    """How much of the experience of something killed or mined Ann has by now: players pick orbs up
    in a frozen game too, so that hangs on how long each server took over the last commands. (Some of
    it only while the next one stands there already.)"""
    return re.search(r"blow|killed|gone|mined|broken|there|^a (hand on the )?(cow|villager|sheep|armor_stand)$", name) and re.match(r'\W*(Score|XpTotal|XpLevel|XpP)\b', line)


def masked(x):
    return re.sub(r"-?\d+(\.\d+)?(E-?\d+)?", "#", x)


def lines_apart(k, v, f):
    if k == "player" or "\n" not in v + f and v.startswith("{"):
        v, f = (re.sub(r', "', '\n"', x) for x in (v, f))
    v, f = v.split("\n"), f.split("\n")
    cv, cf_ = collections.Counter(v), collections.Counter(f)
    return list((cv - cf_).elements()), list((cf_ - cv).elements())


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("ports", nargs=4, type=int)
    p.add_argument("reports")
    p.add_argument("packs", nargs="+")
    p.add_argument("-n", type=int, default=60)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-o", default="", help="only these functions")
    p.add_argument("-w", default="", help="without these functions (those that never end)")
    p.add_argument("-a", action="store_true", help="only functions")
    p.add_argument("-2", dest="two", action="store_true", help="with a second player, who stands by")
    p.add_argument("-f", dest="far", type=int, default=0, help="with a second player so many blocks away, who runs half of the functions (Flint ticks such places side by side)")
    p.add_argument("-x", default="", help="storages not to look at (too large to be printed at every step)")
    p.add_argument("-l", type=int, default=4, help="so many lines of each difference")
    p.add_argument("-v", action="store_true")
    p.add_argument("-c", action="append", default=[], help="only these commands")
    p.add_argument("-t", help="print all that is told by what has this in its name")
    a = p.parse_args()
    global LINES
    LINES = a.l
    # (A bot that is thrown out is no news here.)
    threading.excepthook = lambda e: issubclass(e.exc_type, (EOFError, OSError)) or sys.excepthook(e.exc_type, e.exc_value, e.exc_traceback)
    sys.stdout.reconfigure(line_buffering=True)
    tf.Bot.names = {v["protocol_id"]: k.removeprefix("minecraft:") for k, v in json.load(open(f"{a.reports}/packets.json"))["play"]["clientbound"].items()}
    for reg, v in json.load(open(f"{a.reports}/registries.json")).items():
        tf.Bot.kinds[reg.removeprefix("minecraft:")] = {e["protocol_id"]: n for n, e in v["entries"].items()}
    javabot.HOST = "127.0.0.1"
    pack = Pack(a.packs)
    pack.storages -= set(a.x.split(","))
    pool = concurrent.futures.ThreadPoolExecutor(2)
    sides = list(pool.map(lambda i: Side(("vanilla", "flint")[i], a.ports[i], a.ports[i + 2], pack, ("Ann", "Bob")[:1 + (a.two or a.far > 0)], a.far), (0, 1)))
    both = lambda f: list(pool.map(f, sides))  # noqa: E731
    # The worlds were not made at the same moment: the younger one catches up, for packs that count.
    # (And then some: packs begin a few seconds after they see a player.)
    ages = both(lambda s: s.now())
    both(lambda s: s.step(max(ages) + 130 - ages[sides.index(s)]))
    r = random.Random(a.s)
    todo = [] if a.a or a.o else list(scenes(r))
    names = sorted(pack.functions)
    names = [n for n in names if n not in a.w.split(",")]
    names = [n for n in names if n in a.o.split(",")] if a.o else r.sample(names, min(a.n, len(names)))
    for n in names:
        bob = a.far and r.random() < 0.5
        todo.append((f"function {n}" + " as Bob" * bob, [f"execute as {'Bob' if bob else 'Ann'} at @s run function {n}{pack.arguments(n)}"]))
    if a.c:
        todo = [(c, [c]) for c in a.c]
    both(lambda s: s.reset())
    began, told, count = time.time(), collections.Counter(), 0
    # (Players' ticks go on while the storages are emptied one by one: once more, then.)
    for _ in range(3):
        at_start = differing(*both(lambda s: s.play([])))
        if not at_start:
            break
        for s in sides:  # (From now on with nobody there.)
            s.away = True
        both(lambda s: s.reset())
    if at_start:
        report("at the start", at_start, told)
    before = []
    for name, acts in todo:
        count += 1
        now = both(lambda s: s.play(acts))
        found = differing(*now)
        for s, x in zip(sides, now) if a.t and re.search(a.t, name) else ():
            print(name, "|", s.name, *(f"  {y[:200]}" for y in x["told"].split("\n")), sep="\n")
        if a.v:
            print(name, "|", now[0]["said"][:150].replace("\n", " / "), "|", ", ".join(found))
        if not found:
            before.append(acts)
            continue
        first = found
        # From the start: alone, or else with what was done before it.
        for past in ([], before[-12:]):
            mine, theirs = collections.defaultdict(set), []
            for _ in range(5):
                both(lambda s: s.reset())
                for x in past:
                    both(lambda s: s.play(x))
                now = both(lambda s: s.play(acts))
                for k, x in now[0].items():
                    mine[k].add(x)
                d = differing(*now)
                theirs.append(d)
                if not set.intersection(*(set(d) for d in theirs)):
                    break
            steady = set.intersection(*(set(d) for d in theirs))
            LOOSE.update(k for k in found if k.startswith(("scores of ", "storage ")) and len(mine[k]) > 1)
            kept = {k: theirs[-1][k] for k in steady if not (len(mine[k]) > 1 and masked(theirs[-1][k][1]) in {masked(x) for x in mine[k]})}
            kept = {k: x for k, x in kept.items() if not all(chance(y) or orbs(name, y) for z in lines_apart(k, *x) for y in z)}
            if kept or not past and not before:
                break
        if kept:
            report(name + ("" if all(len(mine[k]) == 1 for k in kept) else " (vanilla's own answers differ too)"), kept, told)
        elif a.v:
            print("  (not again)")
            report("", first, collections.Counter())
        both(lambda s: s.reset())
        before = []
    print(f"{count} things done in {time.time() - began:.0f} s, {sum(told.values())} differences of {len(told)} kinds")
    os._exit(bool(told))


def report(name, found, told):
    fresh = False
    for k, (v, f) in found.items():
        v, f = lines_apart(k, v, f)
        key = (re.sub(r"\S*:\S*|\d+", "", k), masked(" ".join(v))[:80], masked(" ".join(f))[:80])
        told[key] += 1
        if told[key] > 1:
            continue
        if not fresh:
            print(f"--- {name}")
            fresh = True
        print(f"  {k}")
        # (Of a long line where they come apart.)
        apart = next((i for i, (x, y) in enumerate(zip(v[0], f[0])) if x != y), 0) if len(v) == len(f) == 1 and max(len(v[0]), len(f[0])) > 400 else 0
        if apart > 200:
            v, f = ([f"{x[0][:60]} ... {x[0][apart - 100:]}"] for x in (v, f))
        for who, x in (("V", v), ("F", f)):
            for line in x[:LINES]:
                print(f"    {who} {line[:400]}")
            if len(x) > LINES:
                print(f"    {who} ... {len(x)} lines")
    sys.stdout.flush()


if __name__ == "__main__":
    main()
