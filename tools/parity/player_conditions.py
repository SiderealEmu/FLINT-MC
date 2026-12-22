#!/usr/bin/env python3
"""Conditions about a player, asked on a vanilla server and on Flint at the same time.

    player_conditions.py <vanilla port> <vanilla rcon> <vanilla world> <flint port> <flint rcon> <flint world> [seed] [scene...]

Both servers: flat, offline mode, rcon password `parity`, empty where the bots stand. The same
player joins both (its statistics file is written first) and does the same things there, while
`/execute if predicate` asks both servers about it: statistics, keys pressed, what it looks at,
flags, how it moves and what it stands on. Prints where the answers differ.
"""
import hashlib
import json
import math
import os
import random
import struct
import sys
import threading
import time
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import javabot  # noqa: E402
from javabot import vi  # noqa: E402
from vanilla_run import Rcon  # noqa: E402

NAME = "Zed"
STATS = {
    "minecraft:mined": {"minecraft:stone": 5, "minecraft:oak_log": 1},
    "minecraft:used": {"minecraft:stick": 12, "minecraft:stone": 2147483647},
    "minecraft:killed": {"minecraft:pig": 3},
    "minecraft:killed_by": {"minecraft:zombie": 2},
    "minecraft:crafted": {"minecraft:bread": 64},
    "minecraft:custom": {"minecraft:open_chest": 7, "minecraft:eat_cake_slice": -1},
}
KEYS = ["forward", "backward", "left", "right", "jump", "sneak", "sprint"]
FLAGS = ["is_on_ground", "is_on_fire", "is_sneaking", "is_sprinting", "is_swimming", "is_flying", "is_baby", "is_in_water", "is_fall_flying"]
THINGS = ["pig", "cow", "armor_stand", "oak_boat", "minecart", "item", "chicken", "slime", "ghast", "villager", "experience_orb", "item_frame"]
GROUND = ["stone", "oak_fence", "cobblestone_wall", "oak_slab", "white_carpet", "soul_sand", "oak_fence_gate", "farmland", "chest", "air", "glass_pane", "oak_stairs"]


class Server:
    def __init__(self, port, rcon, world, version):
        self.r = Rcon(rcon, "parity")
        who = uuid.UUID(bytes=hashlib.md5(b"OfflinePlayer:" + NAME.encode()).digest(), version=3)
        path = os.path.join(world, "players", "stats", f"{who}.json")
        os.makedirs(os.path.dirname(path), exist_ok=True)
        json.dump({"stats": STATS, "DataVersion": version}, open(path, "w"))
        javabot.setup("127.0.0.1", port, f"/tmp/player_conditions/{port}", {})
        self.b = javabot.Client(NAME, f"/tmp/player_conditions/{port}/{NAME}")
        for _ in range(100):
            self.b.pump(0.05)
            if self.b.pos and self.b.id:
                break


class Pair:
    def __init__(self, a):
        version = json.load(open(os.environ["VERSION_JSON"]))["world_version"] if "VERSION_JSON" in os.environ else 5141
        self.s = [Server(int(a[0]), int(a[1]), a[2], version), Server(int(a[3]), int(a[4]), a[5], version)]
        self.asked = self.differ = self.passed = 0

    def do(self, *cmds):
        for c in cmds:
            for s in self.s:
                s.r.cmd(c)

    def both(self, f):
        """The same on both clients."""
        for s in self.s:
            f(s.b)

    def wait(self, ticks):
        for _ in range(ticks):
            for s in self.s:
                s.b.pump(0.025)
                s.b.send(13)

    def ask(self, scene, predicate, who=NAME):
        got = [s.r.cmd("execute as %s at @s if predicate {type:entity_properties,entity:this,predicate:{%s}}" % (who, predicate)) for s in self.s]
        self.asked += 1
        self.passed += "passed" in got[0]
        if got[0] != got[1]:
            self.differ += 1
            print(f"{scene}: {predicate}\n    vanilla {got[0]!r}\n    flint   {got[1]!r}")

    def stand(self, x, y, z, yaw=0.0, pitch=0.0, ground=True):
        self.do(f"tp {NAME} {x} {y} {z} {yaw} {pitch}")
        self.wait(3)
        self.both(lambda b: (setattr(b, "pos", [x, y, z]), b.send(31, struct.pack(">dddffB", x, y, z, yaw, pitch, ground)), b.send(13)))
        self.wait(2)


def statistics(p, r):
    for ty, values in STATS.items():
        for stat, n in values.items():
            for test in ("", ",value:%d" % n, ",value:{min:%d}" % n, ",value:{max:%d}" % (n - 1 if n > -2 else n), ",value:{min:1,max:6}"):
                p.ask("statistics", "'type_specific/player':{stats:[{type:'%s',stat:'%s'%s}]}" % (ty, stat, test))
    p.ask("statistics", "'type_specific/player':{stats:[{type:mined,stat:dirt,value:0}]}")
    p.ask("statistics", "'type_specific/player':{stats:[{type:mined,stat:stone,value:5},{type:killed,stat:pig,value:4}]}")
    p.ask("statistics", "'type_specific/player':{stats:[]}")
    p.ask("statistics", "'type_specific/player':{stats:[{type:mined,stat:stick}]}")
    p.ask("statistics", "'type_specific/player':{stats:[{type:nothing,stat:stick}]}")


def keys(p, r):
    for bits in [0, 1, 2, 4, 8, 16, 32, 64, 127, 85, 42] + [r.randrange(128) for _ in range(6)]:
        p.both(lambda b: b.send(43, bytes([bits])))
        p.wait(3)
        for i, k in enumerate(KEYS):
            p.ask(f"keys {bits}", "'type_specific/player':{input:{%s:1b}}" % k)
            p.ask(f"keys {bits}", "'type_specific/player':{input:{%s:0b,%s:%db}}" % (k, KEYS[(i + 3) % 7], r.randrange(2)))
        p.ask(f"keys {bits}", "'type_specific/player':{input:{}}")
    p.both(lambda b: b.send(43, b"\0"))


def looks(p, r):
    p.do("tick freeze")
    for scene in range(14):
        p.do("kill @e[type=!player]", "kill @e[type=item]", "kill @e[type=experience_orb]", "fill -9 -60 1 9 -50 12 air")
        spots = []
        for i, t in enumerate(r.sample(THINGS, 5)):
            x, y, z = r.uniform(-5, 5), r.uniform(-60, -56), r.uniform(2.5, 11)
            spots.append((x, y, z))
            more = {"item": ",Item:{id:stone}", "slime": ",Size:%d" % r.randrange(4), "experience_orb": ",Value:1", "item_frame": ",Facing:%db,Fixed:1b" % r.randrange(6)}.get(t, "")
            p.do("summon %s %.3f %.3f %.3f {NoAI:1b,NoGravity:1b,Silent:1b,PersistenceRequired:1b,Tags:[t%d]%s}" % (t, x, y, z, i, more))
        if scene % 2:
            for _ in range(8):
                x, y, z = r.randrange(-4, 5), r.randrange(-60, -56), r.randrange(2, 8)
                p.do(f"setblock {x} {y} {z} {r.choice(GROUND + ['stone'] * 4)}")
        mode = r.choice(["creative", "survival"])
        p.do(f"gamemode {mode} {NAME}", "tick step 2")
        p.wait(6)
        for x, y, z in spots + [(0, -60, 20), (0, 0, 0)]:
            tx, ty, tz = x + r.uniform(-0.4, 0.4) - 0.5, y + r.uniform(0, 1) + 60 - 1.62, z + r.uniform(-0.4, 0.4) - 0.5
            yaw, pitch = -math.degrees(math.atan2(tx, tz)), -math.degrees(math.atan2(ty, math.hypot(tx, tz)))
            p.stand(0.5, -60.0, 0.5, yaw, pitch)
            for i in range(5):
                p.ask(f"looks {scene} at {tx:.2f} {ty:.2f} {tz:.2f}", "'type_specific/player':{looking_at:{tags:{any_of:[t%d]}}}" % i)
            p.ask(f"looks {scene}", "'type_specific/player':{looking_at:{}}")
            p.ask(f"looks {scene}", "'type_specific/player':{looking_at:{distance:{absolute:{max:6}}}}")
    p.do("tick unfreeze", "kill @e[type=!player]", "kill @e[type=item]", "kill @e[type=experience_orb]", "fill -9 -60 1 9 -50 12 air")


def flags(p, r):
    def ask(scene, who=NAME):
        for f in FLAGS:
            p.ask(scene, "flags:{%s:1b}" % f, who)
            p.ask(scene, "flags:{%s:0b}" % f, who)

    def command(action):
        p.both(lambda b: b.send(42, vi(b.id) + vi(action) + vi(0)))

    p.do(f"gamemode survival {NAME}")
    p.stand(0.5, -60.0, 0.5)
    ask("standing")
    p.both(lambda b: b.send(43, b"\x20"))
    p.wait(4)
    ask("sneaking")
    p.both(lambda b: b.send(43, b"\0"))
    command(1)
    p.wait(4)
    ask("sprinting")
    command(2)
    p.do(f"gamemode creative {NAME}")
    p.both(lambda b: b.send(40, b"\x02"))
    p.wait(4)
    ask("flying")
    p.both(lambda b: (b.send(43, b"\x20")))
    p.wait(4)
    ask("flying and sneaking")
    p.both(lambda b: (b.send(43, b"\0"), b.send(40, b"\0")))
    p.do("fill -2 -60 -2 2 -57 2 water")
    p.stand(0.5, -60.0, 0.5)
    ask("in water")
    command(1)
    p.stand(0.5, -59.5, 0.5, ground=False)
    p.wait(6)
    ask("swimming")
    command(2)
    p.stand(0.5, -57.2, 0.5, ground=False)
    ask("on top of the water")
    p.do("fill -2 -60 -2 2 -57 2 air")
    p.stand(0.5, -60.0, 0.5)
    p.do("setblock 1 -60 0 water[level=7]")
    p.stand(0.8, -60.0, 0.5)
    ask("at the edge of water")
    p.do("setblock 1 -60 0 air", f"gamemode survival {NAME}", f"effect give {NAME} fire_resistance 100", "setblock 0 -60 0 fire")
    p.stand(0.5, -60.0, 0.5)
    p.wait(12)
    ask("on fire")
    p.do("setblock 0 -60 0 water", "setblock 0 -60 0 air", f"item replace entity {NAME} armor.chest with elytra", "kill @e[type=!player]")
    p.stand(0.5, -30.0, 0.5, ground=False)
    p.both(lambda b: (setattr(b, "pos", [0.5, -30.5, 0.5]), b.send(30, struct.pack(">dddB", 0.5, -30.5, 0.5, 0)), b.send(13)))
    command(6)
    p.wait(3)
    ask("gliding")
    p.do(f"item replace entity {NAME} armor.chest with air", f"gamemode creative {NAME}")
    p.stand(0.5, -60.0, 0.5)
    p.do("tick freeze", "summon zombie 3 -60 3 {NoAI:1b,Tags:[z],IsBaby:1b,Silent:1b}", "summon item 3 -60 5 {Item:{id:stone},Tags:[i],PickupDelay:32767s}", "summon oak_boat 5 -60 5 {Tags:[b]}",
         "summon fox 3 -60 -3 {NoAI:1b,Tags:[f],Crouching:1b}", "summon armor_stand 0 -60 -4 {Small:1b,Tags:[a]}", "tick step 5")
    p.wait(8)
    for t in "zibfa":
        ask(f"entity {t}", f"@e[tag={t}]")
        p.ask(f"entity {t}", "movement:{speed:{max:0.5}}", f"@e[tag={t}]")
        for v in ([0.1, 0.0, 0.0], [0.0, -0.25, 0.1], [-1.0, 0.5, 0.2]):
            p.do("data merge entity @e[tag=%s,limit=1] {Motion:[%sd,%sd,%sd]}" % (t, *v))
            for i, k in enumerate("xyz"):
                p.ask(f"entity {t} {v}", "movement:{%s:{min:%s,max:%s}}" % (k, v[i] * 20 - 0.01, v[i] * 20 + 0.01), f"@e[tag={t}]")
            for k, n in (("speed", math.dist(v, [0, 0, 0])), ("horizontal_speed", math.hypot(v[0], v[2])), ("vertical_speed", abs(v[1]))):
                p.ask(f"entity {t} {v}", "movement:{%s:{min:%s,max:%s}}" % (k, n * 20 - 0.01, n * 20 + 0.01), f"@e[tag={t}]")
    p.do("tick unfreeze", "kill @e[type=!player]", "kill @e[type=item]")


def moves(p, r):
    """Walking and riding: the answer holds as long as the steps go on."""
    p.do(f"gamemode creative {NAME}", "fill -9 -60 -9 9 -58 30 air")
    for step in ([0.2, 0.0], [0.0, 0.1], [-0.15, 0.15], [0.0, 0.0]):
        p.stand(0.5, -60.0, 0.5)
        going = threading.Event()

        def walk(b):
            while not going.is_set():
                b.move(b.pos[0] + step[0], b.pos[1], b.pos[2] + step[1])
                b.pump(0.048)

        threads = [threading.Thread(target=walk, args=(s.b,)) for s in p.s]
        for t in threads:
            t.start()
        for k, n in (("x", step[0]), ("z", step[1]), ("speed", math.hypot(*step)), ("y", 0.0)):
            # (Two packets in one of the server's ticks or none now and then: ask until it holds.)
            got = []
            for s in p.s:
                q = "execute as %s if predicate {type:entity_properties,entity:this,predicate:{movement:{%s:{min:%s,max:%s}}}}" % (NAME, k, n * 20 - 0.01, n * 20 + 0.01)
                got.append(any("passed" in s.r.cmd(q) or time.sleep(0.03) for _ in range(12)))
            p.asked += 1
            p.passed += got[0]
            if got[0] != got[1]:
                p.differ += 1
                print(f"moves {step}: {k} vanilla {got[0]} flint {got[1]}", [s.r.cmd(f"data get entity {NAME} Pos") for s in p.s])
        going.set()
        for t in threads:
            t.join()


def stands(p, r):
    p.do(f"gamemode creative {NAME}", "kill @e[type=!player]")
    heights = {"oak_fence": 1.5, "cobblestone_wall": 1.5, "oak_fence_gate": 1.5, "oak_slab": 0.5, "white_carpet": 0.0625, "soul_sand": 0.875, "farmland": 0.9375, "chest": 0.875, "oak_stairs": 1.0, "air": 0.0}
    for scene in range(24):
        blocks = [r.choice(GROUND) for _ in range(4)]
        p.do("fill -1 -60 -1 2 -57 2 air")
        for i, b in enumerate(blocks):
            p.do(f"setblock {i % 2} -60 {i // 2} {b}")
        tops = [heights.get(b, 1.0) for b in blocks]
        x, z = 1 + r.uniform(-0.6, 0.6), 1 + r.uniform(-0.6, 0.6)
        # (Thin blocks hold up only who stands over their middle.)
        thin = [{"oak_fence": 0.375, "glass_pane": 0.4375, "cobblestone_wall": 0.25, "oak_fence_gate": 0.375}.get(b, 0.0) for b in blocks]
        over = lambda v, at, by: v + 0.3 > at + by and v - 0.3 < at + 1 - by
        under = [i for i in range(4) if over(x, i % 2, thin[i]) and over(z, i // 2, thin[i])]
        # (Stairs are high on their north half only.)
        y = -60 + max([0.5 if blocks[i] == "oak_stairs" and z - 0.3 >= i // 2 + 0.5 else tops[i] for i in under], default=0.0)
        ground = bool(under) and r.random() < 0.8
        p.stand(x, y if ground else y + 0.3, z, ground=ground)
        for b in sorted(set(blocks)) + ["grass_block"]:
            for what in ("stepping_on", "movement_affected_by"):
                p.ask(f"stands {scene} on {blocks} at {x:.2f} {y:.2f} {z:.2f} {ground}", "%s:{block:{blocks:%s}}" % (what, b))
    p.do("fill -1 -60 -1 2 -57 2 air")


def main():
    if len(sys.argv) < 7:
        sys.exit(__doc__)
    r = random.Random(int(sys.argv[7]) if len(sys.argv) > 7 else 1)
    p = Pair(sys.argv[1:7])
    p.do("gamerule spawn_mobs false", "gamerule random_tick_speed 0", "gamerule advance_time false", "time set 1000", "difficulty peaceful", "kill @e[type=!player]")
    p.wait(20)
    p.stand(0.5, -60.0, 0.5)
    for f in [f for f in (statistics, keys, flags, stands, moves, looks) if f.__name__ in sys.argv[8:] or not sys.argv[8:]]:
        before = p.asked, p.differ, p.passed
        f(p, r)
        print(f"{f.__name__}: {p.asked - before[0]} asked, {p.passed - before[2]} passed on vanilla, {p.differ - before[1]} differ", flush=True)


if __name__ == "__main__":
    main()
