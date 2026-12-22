#!/usr/bin/env python3
"""Which mobs turn up by themselves in structures (Nether fortresses, ocean monuments, pillager
outposts, swamp huts, ancient cities, trial chambers), on vanilla and on Flint, in the same world.
A player sits in a cell 45 blocks away; everything is removed, some ticks pass, and what stands in
the structure and around it is counted, many times over.

usage: structure_spawns.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD [places=a,b] [rounds=N] [ticks=N]
       structure_spawns.py compare VANILLA_JSON FLINT_JSON

Both servers: a normal world with the same seed, view and simulation distance 8, RCON on, nobody
online. A place takes one to two minutes.
"""
import collections, json, math, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from beside_sweep import Sitter
from interact_sweep import save
from loot_sweep import Console
from mob_sweep import types

PLACES = {
    "fortress": ("the_nether", "fortress"), "monument": ("overworld", "monument"), "outpost": ("overworld", "pillager_outpost"),
    "hut": ("overworld", "swamp_hut"), "city": ("overworld", "ancient_city"), "chambers": ("overworld", "trial_chambers"),
}
HEIGHTS = {"fortress": 64, "monument": 50, "outpost": 80, "hut": 64, "city": -45, "chambers": -30}


class Place:
    def __init__(self, r, sitter, name, ticks):
        self.r, self.sitter, self.name, self.ticks, self.rounds = r, sitter, name, ticks, 0
        self.dim, self.structure = PLACES[name]
        said = self.at("locate structure minecraft:" + self.structure)
        x, _, z = re.search(r"\[(-?\d+), ([^,]+), (-?\d+)\]", said).groups()
        self.x, self.z = int(x), int(z)
        cx, y, cz = self.x + 45, HEIGHTS[name], self.z
        self.at(f"forceload add {self.x - 32} {self.z - 32} {self.x + 48} {self.z + 48}")
        r.cmd(f"gamemode creative {sitter.name}")
        for _ in range(3):
            # (Vanilla reads chunks while it waits for the player.)
            self.at(f"tp {sitter.name} {cx}.5 {y} {cz}.5")
            time.sleep(1)
        until = time.time() + 240
        while time.time() < until and not all("passed" in self.at(f"execute if loaded {cx + dx} {y} {cz + dz}") for dx in (-100, 0, 100) for dz in (-100, 0, 100)):
            time.sleep(1)
        self.at(f"fill {cx - 1} {y - 1} {cz - 1} {cx + 1} {y + 2} {cz + 1} bedrock")
        self.at(f"fill {cx} {y} {cz} {cx} {y + 1} {cz} air")
        self.at(f"tp {sitter.name} {cx}.5 {y} {cz}.5")
        self.at("forceload remove all")
        self.kinds = [t for t, living in types() if living and t != "player"]

    def at(self, command):
        return self.r.cmd(f"execute in minecraft:{self.dim} run {command}")

    def step(self, n):
        clock = lambda: int(re.search(r"\d+", self.r.cmd("time query gametime"))[0])
        until = clock() + n
        self.r.cmd(f"tick step {n}")
        while clock() < until:
            time.sleep(0.01)

    def round(self, seen):
        r = self.r
        # (Once more for what slimes leave.)
        for _ in range(3):
            r.cmd("kill @e[type=!player]")
        self.step(self.ticks)
        inside = json.dumps({"type": "minecraft:location_check", "predicate": {"structures": "minecraft:" + self.structure}})
        said = r.cmd(f"execute as @e[type=!player] at @s if predicate {inside} run tag @s add inside")
        assert "HERE" not in said, said
        # (Around it there are always plenty: every tenth look will do.)
        self.rounds += 1
        looks = [("inside", "tag=inside", 1)] if "assed" in r.cmd("execute if entity @e[tag=inside]") else []
        looks += [("near", "tag=!inside", 10)] if self.rounds % 10 == 0 else []
        for where, tag, times in looks:
            for kind in self.kinds:
                n = re.search(r"[Cc]ount: (\d+)", self.at(f"execute positioned {self.x} 0 {self.z} if entity @e[type={kind},{tag},distance=..200]"))
                if n:
                    seen[where][kind] += times * int(n[1])


def run(out, game, port, password, opts):
    r = Console(port, password)
    for c in ("gamerule advance_time false", "time set midnight", "gamerule advance_weather false", "weather clear", "gamerule spawn_mobs true", "gamerule spawn_monsters true",
              "difficulty hard", "gamerule random_tick_speed 0", "gamerule spawn_phantoms false", "gamerule spawn_patrols false", "gamerule spawn_wandering_traders false",
              "gamerule mob_griefing false", "gamerule mob_drops false", "tick freeze", "tick rate 1000"):
        r.cmd(c)
    javabot.setup("127.0.0.1", game, "/tmp/behave", {})
    sitter = Sitter("Sitter0", {})
    while not (sitter.pos and sitter.id):
        time.sleep(0.02)
    found = json.load(open(out)) if os.path.exists(out) else {}
    for name in opts.get("places", ",".join(PLACES)).split(","):
        started = time.time()
        place, seen = Place(r, sitter, name, int(opts.get("ticks", 100))), {"inside": collections.Counter(), "near": collections.Counter()}
        rounds = int(opts.get("rounds", 40))
        for _ in range(rounds):
            place.round(seen)
        found[name] = {"at": [place.x, place.z], "rounds": rounds, **seen}
        save(out, found)
        print(f"{name} at {place.x} {place.z}: {dict(seen['inside'].most_common(8))} inside, {sum(seen['near'].values())} near; {time.time() - started:.0f} s", flush=True)
    sitter.open = False


def compare(a, b):
    for name in a:
        if name not in b:
            continue
        va, fl = a[name], b[name]
        if va["at"] != fl["at"]:
            print(f"{name}: not at the same place: {va['at']} {fl['at']}")
        print(f"{name}: mobs a round, vanilla and Flint ({va['rounds']} and {fl['rounds']} rounds)")
        for where in ("inside", "near"):
            for kind in sorted(set(va[where]) | set(fl[where]), key=lambda k: -va[where].get(k, 0)):
                m, n = va[where].get(kind, 0), fl[where].get(kind, 0)
                # (They come in groups of up to four or five, so counts scatter about twice as wide as single
                # ones would, and those around it are looked at every tenth time.)
                p, q = m / va["rounds"], n / fl["rounds"]
                wide = (2 if where == "inside" else 2 * math.sqrt(10)) * math.sqrt(max(m, 1) / va["rounds"] ** 2 + max(n, 1) / fl["rounds"] ** 2)
                far = abs(p - q) / wide
                print(f"  {where:6} {kind:22} {p:8.2f} {q:8.2f}{'   <-- ' + format(far, '.1f') + ' times the usual scatter' if far > 3 else ''}")


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], dict(a.split("=", 1) for a in sys.argv[6:]))
    else:
        compare(*(json.load(open(p)) for p in sys.argv[2:4]))
