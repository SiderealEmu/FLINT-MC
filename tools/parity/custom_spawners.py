#!/usr/bin/env python3
"""The mobs that come by rules of their own, on vanilla and on Flint, in the same world: phantoms
over somebody who has not slept for long, cats in a village, zombie sieges.

usage: custom_spawners.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD WORLD_DIR [scenes=phantoms,cats,siege]
       custom_spawners.py compare VANILLA_JSON FLINT_JSON

Both servers: a normal world with the same seed, view and simulation distance 8, RCON on, nobody online. A scene takes a few minutes at most.
"""
import collections, hashlib, json, os, re, sys, time, uuid

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from beside_sweep import Sitter
from interact_sweep import save
from loot_sweep import Console

SETUP = ("gamerule advance_time false", "gamerule advance_weather false", "weather clear", "gamerule spawn_mobs true", "gamerule spawn_monsters true", "difficulty hard",
         "gamerule random_tick_speed 0", "gamerule spawn_phantoms false", "gamerule spawn_patrols false", "gamerule spawn_wandering_traders false", "gamerule mob_griefing false",
         "gamerule max_entity_cramming 0", "gamerule mob_drops false", "tick freeze", "tick rate 1000")


class Scenes:
    def __init__(self, r, game, world):
        self.r, self.world, self.found = r, world, {}
        for c in SETUP:
            r.cmd(c)
        javabot.setup("127.0.0.1", game, "/tmp/behave", {})
        self.who = None

    def join(self, name, awake):
        """Somebody who has been awake for so many ticks."""
        if self.who:
            self.who.sock.close()
            self.who.open = False
            time.sleep(1)
        digest = bytearray(hashlib.md5(f"OfflinePlayer:{name}".encode()).digest())
        digest[6], digest[8] = digest[6] & 0x0f | 0x30, digest[8] & 0x3f | 0x80
        folder = os.path.join(self.world, "players", "stats")
        os.makedirs(folder, exist_ok=True)
        json.dump({"stats": {"minecraft:custom": {"minecraft:time_since_rest": awake}}, "DataVersion": 5141}, open(os.path.join(folder, f"{uuid.UUID(bytes=bytes(digest))}.json"), "w"))
        self.who = Sitter(name, {})
        while not (self.who.pos and self.who.id):
            time.sleep(0.02)
        self.r.cmd(f"gamemode creative {name}")

    def put(self, x, y, z, block, roof):
        """The player into a cell, once everything around is there."""
        name = self.who.name
        for _ in range(3):
            self.r.cmd(f"tp {name} {x}.5 {y} {z}.5")
            time.sleep(1)
        until = time.time() + 240
        while time.time() < until and not all("assed" in self.r.cmd(f"execute if loaded {x + dx} {y} {z + dz}") for dx in (-100, 0, 100) for dz in (-100, 0, 100)):
            time.sleep(1)
        self.r.cmd(f"fill {x - 1} {y - 1} {z - 1} {x + 1} {y + 2} {z + 1} {block}")
        self.r.cmd(f"fill {x} {y} {z} {x} {y + (1 if roof else 2)} {z} air")
        self.r.cmd(f"tp {name} {x}.5 {y} {z}.5")
        self.step(40)

    def step(self, n):
        clock = lambda: int(re.search(r"\d+", self.r.cmd("time query gametime"))[0])
        until = clock() + n
        self.r.cmd(f"tick step {n}")
        while clock() < until:
            time.sleep(0.005)

    def count(self, what):
        n = re.search(r"ount: (\d+)", self.r.cmd(f"execute if entity @e[{what}]"))
        return int(n[1]) if n else 0

    def times(self, rounds, ticks, kind, area=""):
        """How many of a kind come in so many ticks, again and again."""
        got = collections.Counter()
        for _ in range(rounds):
            self.r.cmd(f"kill @e[type={kind}]")
            self.step(ticks)
            got[self.count(f"type={kind}{area}")] += 1
        return {str(k): v for k, v in sorted(got.items())}

    def phantoms(self):
        out = {}
        self.r.cmd("gamerule spawn_phantoms true")
        self.r.cmd("time set midnight")
        self.r.cmd("gamerule spawn_mobs true")
        for awake in (60_000, 90_000, 150_000, 1_000_000):
            self.join(f"Waker{awake // 1000}", awake)
            self.put(100, 200, 100, "barrier", False)
            # (At most every 1,200 to 2,380 ticks: hardly ever two in one round.)
            out[f"{awake} ticks awake"] = self.times(40, 1200, "phantom")
        self.r.cmd("time set noon")
        out["by day"] = self.times(10, 1200, "phantom")
        self.r.cmd("time set midnight")
        self.r.cmd("fill 99 206 99 101 206 101 stone")
        out["under a roof"] = self.times(10, 1200, "phantom")
        self.r.cmd("gamerule spawn_phantoms false")
        return out

    def village(self):
        """25 beds all over a meadow high up, a villager to each, the player in a cell amid them."""
        x, y, z = 104, 200, 104
        if self.who and self.who.name == "Neighbour":
            return x, y, z
        self.join("Neighbour", 0)
        self.put(x, y, z, "bedrock", True)
        self.r.cmd("kill @e[type=!player]")
        self.r.cmd(f"fill {x - 44} {y - 1} {z - 44} {x + 44} {y - 1} {z + 44} grass_block")
        for i, (dx, dz) in enumerate(((44, 0), (-44, 0), (0, 44), (0, -44))):
            wide = (0, 44) if dx else (44, 0)
            self.r.cmd(f"fill {x + dx - wide[0]} {y} {z + dz - wide[1]} {x + dx + wide[0]} {y + 2} {z + dz + wide[1]} glass")
        for i in range(25):
            bx, bz = x + (i % 5 - 2) * 16, z + (i // 5 - 2) * 16 + 4
            self.r.cmd(f"setblock {bx} {y} {bz} white_bed[part=foot,facing=east]")
            self.r.cmd(f"setblock {bx + 1} {y} {bz} white_bed[part=head,facing=east]")
            self.r.cmd(f"summon villager {bx} {y} {bz + 1}")
        self.r.cmd("time set noon")
        self.step(1200)
        for _ in range(20):
            if len(re.findall("I;", self.r.cmd("execute as @e[type=villager] run data get entity @s Brain.memories.minecraft:home"))) >= 20:
                break
            self.step(400)
        return x, y, z

    def cats(self):
        self.r.cmd("time set noon")
        self.village()
        return {"in a village": self.times(100, 1200, "cat")}

    def siege(self):
        x, y, z = self.village()
        self.r.cmd("gamerule advance_time true")
        got = collections.Counter()
        for _ in range(200):
            self.r.cmd("time set 6000")
            self.r.cmd("kill @e[type=!player,type=!villager]")
            self.step(3)
            # So many monsters that no others come by themselves.
            self.r.cmd("time set 17990")
            for i in range(90):
                self.r.cmd(f"summon creeper {x + i % 10} {y + 40} {z + i // 10} {{NoAI:1b,NoGravity:1b,Silent:1b}}")
            self.step(90)
            got[self.count("type=zombie")] += 1
        self.r.cmd("gamerule advance_time false")
        return {"zombies in the first minutes after midnight": {str(k): v for k, v in sorted(got.items())}}


def run(out, game, port, password, world, opts):
    s = Scenes(Console(port, password), game, world)
    found = json.load(open(out)) if os.path.exists(out) else {}
    for name in opts.get("scenes", "phantoms,cats,siege").split(","):
        started = time.time()
        found[name] = getattr(s, name)()
        save(out, found)
        print(f"{name}: {found[name]} ({time.time() - started:.0f} s)", flush=True)
    s.who.open = False


def compare(a, b):
    for scene in a:
        for what, va in a[scene].items():
            fl = b.get(scene, {}).get(what, {})
            print(f"{scene}, {what}: how many came, and how often")
            print("   vanilla", va, "\n   Flint  ", fl)


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], dict(a.split("=", 1) for a in sys.argv[7:]))
    else:
        compare(*(json.load(open(p)) for p in sys.argv[2:4]))
