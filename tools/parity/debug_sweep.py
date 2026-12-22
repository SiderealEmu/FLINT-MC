#!/usr/bin/env python3
"""What clients with debug renderers are told of blocks, chunks, bees and breezes, on vanilla and on Flint (goals,
brains and ways of mobs have mind_sweep.py and path_sweep.py): an operator asks for all of it, then the same
commands are played on both servers, tick by tick.

usage: debug_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD REPORTS [scenes=a,b]
       debug_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, offline mode, nobody else online. REPORTS is the folder with the
registries.json of vanilla's data generator. Takes half a minute.
"""
import collections, json, os, re, struct, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from javabot import rvi, unpos, vi
from beside_sweep import Sitter
from interact_sweep import save
from place_sweep import Stage

ADD_ENTITY, BLOCK, CHUNK, ENTITY, EVENT, ASK = 1, 27, 28, 29, 30, 23
NAMES = {1: "bee", 3: "breeze", 6: "passed", 7: "hive", 8: "poi", 9: "wire", 10: "village", 11: "raids", 12: "structures", 13: "ears", 14: "updates", 15: "events"}
# Told again and again, and gone from the client after a while.
PASSING = ("passed", "wire", "updates", "events")
SITES = """blast_furnace smoker cartography_table brewing_stand composter barrel fletching_table cauldron lectern stonecutter loom smithing_table grindstone
bell beehive bee_nest lodestone lightning_rod water_cauldron red_bed[part=head] red_bed[part=foot] nether_portal waxed_exposed_lightning_rod""".split()
BEE = '{entity_data:{id:"minecraft:bee"},min_ticks_in_hive:6000,ticks_in_hive:0}'
Y = -60
AIR = f"fill -20 {Y} -20 20 {Y + 14} 20 air"

# Each: what is done first (a number: ticks), then steps of commands and ticks; what is told in each step is compared.
SCENES = {
    "sites": ([], [([f"setblock {i * 2 - 20} {Y} 4 {s}" for i, s in enumerate(SITES)], 3), ([f"setblock {x} {Y} 4 air" for x in range(-20, 1, 2)], 2), ([f"setblock 4 {Y} 4 barrel", f"setblock 6 {Y} 4 beehive[honey_level=3]"], 2)]),
    # (Vanilla says what belongs to a village only when a point of interest comes or goes, not when one is claimed.)
    "claims": (["time set 2000", f"fill -3 {Y - 1} -3 3 {Y + 3} 9 glass hollow", f"setblock 0 {Y} 6 composter", f"setblock 2 {Y} 0 bell", f"summon villager 0.5 {Y} 1.5", 500], [
        ([f"setblock -2 {Y} 0 stone", f"setblock 2 {Y} 6 lodestone"], 3), ([f"setblock 0 {Y} 6 air"], 60), ([f"setblock 2 {Y} 0 air", f"setblock 2 {Y} 6 air"], 5)]),
    "hives": (["time set 18000"], [
        ([f"setblock 0 {Y} 4 beehive[honey_level=2]{{bees:[{BEE},{BEE}]}}", f"setblock 4 {Y} 4 bee_nest[honey_level=5]{{bees:[{BEE}]}}"], 3),
        ([f"setblock 0 {Y - 1} 4 campfire", f"setblock 4 {Y - 1} 4 campfire[lit=false]", f"setblock 4 {Y} 4 bee_nest[honey_level=0]"], 3),
        ([f"setblock 0 {Y} 4 air destroy"], 3)]),
    "bees": (["time set 6000"], [
        ([f"setblock 0 {Y} 4 beehive", f"setblock 5 {Y} 4 poppy", f"summon bee 2.5 {Y + 1} 9.5 {{NoAI:1b,hive_pos:[I;0,{Y},4],flower_pos:[I;5,{Y},4]}}"], 4),
        ([f"summon bee 9.5 {Y + 1} 9.5 {{NoAI:1b}}"], 4)]),
    "breezes": (["difficulty hard"], [([f"summon breeze 0.5 {Y} 8.5 {{NoAI:1b}}"], 4)]),
    "ears": (["difficulty hard"], [
        ([f"setblock 0 {Y} 4 sculk_sensor", f"setblock 2 {Y} 4 calibrated_sculk_sensor", f"setblock 4 {Y} 4 sculk_shrieker", f"setblock 6 {Y} 4 sculk_catalyst", f"summon warden 0.5 {Y} 9.5 {{NoAI:1b}}", f"summon allay 5.5 {Y} 9.5 {{NoAI:1b}}"], 4)]),
    "events": (["difficulty hard", "gamerule mob_griefing false", f"setblock 0 {Y} 4 sculk_sensor", f"setblock 6 {Y} 6 sculk_catalyst"], [
        ([f"setblock 1 {Y} 6 stone", f"setblock 1 {Y} 6 air destroy", f"setblock -2 {Y} 4 lever[powered=false,face=floor]", f"summon pig 3.5 {Y + 3} 4.5 {{Tags:[\"t\"],NoAI:1b}}"], 4),
        ([f"summon creeper 1.5 {Y} 1.5 {{Fuse:1,ignited:1b}}"], 4),
        (["damage @e[tag=t,limit=1] 1"], 2), (["damage @e[tag=t,limit=1] 100"], 30),
        ([f"summon arrow 2.5 {Y + 4} 3.5"], 30), ([f"summon item 3.5 {Y + 3} 7.5 {{Item:{{id:stone}}}}"], 30),
        ([f"setblock 3 {Y} 3 note_block", f"setblock 3 {Y} 4 redstone_block"], 4),
        ([f"setblock 3 {Y + 1} 6 oak_door[half=lower]", f"setblock 3 {Y + 2} 6 oak_door[half=upper]", f"setblock 3 {Y} 6 redstone_block"], 4)]),
    "updates": ([], [
        ([f"setblock 0 {Y} 4 stone"], 1), ([f"setblock 0 {Y} 5 oak_fence"], 1), ([f"setblock 0 {Y} 4 air"], 1), ([f"fill 3 {Y} 3 6 {Y + 1} 5 oak_fence"], 1),
        ([f"setblock 3 {Y} 4 glass_pane"], 1), ([f"fill 3 {Y} 3 6 {Y + 1} 5 air"], 1), ([f"setblock -4 {Y + 4} 4 water"], 60), ([f"setblock -4 {Y + 4} 4 air"], 60),
        ([f"setblock 4 {Y + 5} 8 sand"], 20), ([f"setblock 8 {Y} 8 oak_door[half=lower]", f"setblock 8 {Y + 1} 8 oak_door[half=upper]"], 1), ([f"setblock 7 {Y} 8 redstone_block"], 2),
        ([f"setblock 8 {Y} 8 air destroy"], 2)]),
    "redstone": ([], [
        ([f"fill 0 {Y} 4 9 {Y} 4 redstone_wire"], 2), ([f"setblock -1 {Y} 4 redstone_block"], 2), ([f"setblock 10 {Y} 4 redstone_lamp"], 2),
        ([f"setblock 5 {Y} 5 repeater[facing=north]", f"setblock 5 {Y} 6 sticky_piston[facing=south]", f"setblock 5 {Y} 7 stone"], 8), ([f"setblock -1 {Y} 4 air"], 12),
        ([f"setblock 3 {Y} 3 comparator[facing=south]", f"setblock -1 {Y} 4 redstone_torch"], 10), ([f"setblock 5 {Y} 4 observer[facing=up]"], 6)]),
    "passed": ([f"setblock 4 {Y} 4 water", f"setblock 7 {Y} 4 cobweb", f"setblock 10 {Y} 4 sweet_berry_bush[age=3]", f"setblock 13 {Y} 4 powder_snow"], [
        (["kill @e[type=!player]"] + [f"summon {kind} {x + 0.5} {Y + 2} 4.5 {{Tags:[\"t\"]{more}}}" for x in (4, 7, 10, 13)] + [f"summon {kind} 0.6 {Y + 2} 8.7 {{Tags:[\"t\"]{more}}}"], 12)
        for kind, more in (("item", ",Item:{id:stone}"), ("pig", ",NoAI:1b"), ("armor_stand", ""), ("minecart", ""), ("oak_boat", ""), ("tnt", ""), ("arrow", ""), ("snowball", ""), ("falling_block", ",BlockState:{Name:sand},Time:1"), ("cod", ",NoAI:1b"), ("vex", ",NoAI:1b"), ("end_crystal", ""), ("small_fireball", ""), ("item_display", ""), ("marker", ""), ("ender_dragon", ",NoAI:1b"))]),
}


class Asker(Sitter):
    """An operator whose client shows it all."""

    sweep = None

    def on_packet(self, pid, d):
        if self.sweep and self.state == "play" and pid in (ADD_ENTITY, BLOCK, CHUNK, ENTITY, EVENT):
            return self.sweep.hear(pid, d)
        super().on_packet(pid, d)


class Sweep(Stage):
    def __init__(self, game, port, password, reports):
        super().__init__(port, password, None, "")
        reg = json.load(open(os.path.join(reports, "registries.json")))
        name = lambda r: {v["protocol_id"]: k.split(":")[1] for k, v in reg["minecraft:" + r]["entries"].items()}
        self.kinds, self.blocks, self.events, self.sites = (name(r) for r in ("entity_type", "block", "game_event", "point_of_interest_type"))
        self.met, self.said, self.known = {}, collections.Counter(), {}
        self.clear()
        self.r.cmd(AIR)
        javabot.setup("127.0.0.1", game, "/tmp/behave", {})
        self.me = Asker("Asker", {})
        self.me.sweep = self
        while not (self.me.pos and self.me.id):
            time.sleep(0.02)
        for c in ("gamemode creative Asker", f"tp Asker 0.5 {Y + 9} -11.5", f"setblock 0 {Y + 8} -12 barrier", "op Asker"):
            self.r.cmd(c)
        self.step(3)
        self.me.send(ASK, vi(len(NAMES)) + b"".join(vi(n) for n in NAMES))

    def value(self, what, d):
        """A value in words."""
        j, out = 0, []
        if what in ("bee", "breeze"):
            if what == "breeze":
                if d[0]:
                    n, j = rvi(d, 1)
                    out.append(self.met.get(n, n))
                else:
                    out, j = [None], 1
            for _ in range(2 if what == "bee" else 1):
                out.append(unpos(struct.unpack(">Q", d[j + 1:j + 9])[0]) if d[j] else None)
                j += 9 if d[j] else 1
            return out + [d[j:].hex()]
        if what == "passed":
            return ("block", "fluid", "air")[d[0]]
        if what == "hive":
            block, j = rvi(d, 0)
            return [self.blocks[block], *d[j:]]
        if what == "poi":
            kind, j = rvi(d, 8)
            return [unpos(struct.unpack(">Q", d[:8])[0]), self.sites[kind], *d[j:]]
        if what == "updates":
            return unpos(struct.unpack(">Q", d)[0])
        if what == "events":
            kind, j = rvi(d, 0)
            return [self.events[kind], *(round(v, 2) for v in struct.unpack(">3d", d[j:]))]
        return d.hex()

    def hear(self, pid, d):
        if pid == ADD_ENTITY:
            e, j = rvi(d, 0)
            kind, _ = rvi(d, j + 16)
            self.met[e] = f"{self.kinds[kind]} {sum(v.startswith(self.kinds[kind] + ' ') for v in self.met.values())}"
            return
        if pid == EVENT:
            what, j = rvi(d, 0)
            self.said[json.dumps([NAMES[what], self.value(NAMES[what], d[j:])])] += 1
            return
        if pid == ENTITY:
            of, j = rvi(d, 0)
            of = self.met.get(of, of)
        else:
            of, j = unpos(struct.unpack(">Q", d[:8])[0]) if pid == BLOCK else struct.unpack(">ii", d[:8])[::-1], 8
        what, j = rvi(d, j)
        what, key = NAMES[what], json.dumps([NAMES[what], of])
        value = self.value(what, d[j + 1:]) if d[j] else None
        if what in PASSING:
            self.said[json.dumps([what, of, value])] += 1
        elif value is None or what == "raids" and value == "00":
            self.known.pop(key, None)
        else:
            self.known[key] = value

    def run(self, before, steps):
        r = self.r
        for c in ["difficulty peaceful", "weather clear", "gamerule random_tick_speed 0", "gamerule block_drops false", "gamerule entity_drops false", "gamerule mob_drops false"] + before:
            self.step(c) if isinstance(c, int) else r.cmd(c)
        self.step(3)
        time.sleep(0.05)
        self.said.clear()
        self.met.clear()
        # (Vanilla does not say that a listening block is gone.)
        self.known = {k: v for k, v in self.known.items() if k.startswith(('["hive"', '["poi"', '["village"'))}
        found = []
        for commands, ticks in steps:
            for c in commands:
                answer = r.cmd(c)
                if re.search("Unknown|Incorrect|Could not|Expected|Invalid|Unable", answer):
                    print(c, "->", answer)
            self.step(ticks)
            time.sleep(0.06)
            found.append({"said": dict(self.said), "known": dict(self.known)})
            self.said.clear()
        r.cmd("tp @e[type=!player] 0 -300 0")
        r.cmd("kill @e[type=!player]")
        # (Vanilla never says that what `fill` took away is gone: the place it tells is by then another.)
        for key in list(self.known):
            what, of = json.loads(key)
            if what in ("hive", "poi", "ears") and isinstance(of, list):
                r.cmd("setblock {} {} {} air strict".format(*of))
        r.cmd(f"fill -20 {Y} -20 26 {Y + 14} 20 air strict")
        r.cmd(f"fill -20 {Y - 3} -20 26 {Y - 2} 20 dirt strict")
        r.cmd(f"fill -20 {Y - 1} -20 26 {Y - 1} 20 grass_block strict")
        r.cmd(f"setblock 0 {Y + 8} -12 barrier")
        self.step(30)
        return found

    def end(self):
        self.r.cmd("deop Asker")
        self.me.open = False
        self.clear()
        for c in ("tick rate 20", "tick unfreeze", "forceload remove all", "difficulty easy", "gamerule block_drops true", "gamerule entity_drops true", "gamerule mob_drops true"):
            self.r.cmd(c)


def run(out, game, port, password, reports, opts):
    s = Sweep(game, port, password, reports)
    found = json.load(open(out)) if os.path.exists(out) else {}
    for name in opts["scenes"].split(",") if "scenes" in opts else SCENES:
        started = time.time()
        found[name] = s.run(*SCENES[name])
        save(out, found)
        print(f"{name}: {time.time() - started:.1f} s", flush=True)
    s.end()


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    for step in [s for d in (a, b) for steps in d.values() for s in steps]:
        # How often a block is said to be passed is of no use, and whoever asks moves in their own time.
        step["said"] = {k: v if "passed" not in k else 1 for k, v in step["said"].items() if ", -12], \"" not in k}
    for name in [n for n in SCENES if n in a and n in b]:
        odd = 0
        for i, (x, y) in enumerate(zip(a[name], b[name])):
            for part in ("known", "said"):
                if part == "said" and name != "passed":
                    # (What an explosion throws about goes its own way.)
                    x, y = ({**s, part: {k: v for k, v in s[part].items() if "passed" not in k}} for s in (x, y))
                keys = [k for k in sorted(x[part].keys() | y[part].keys()) if x[part].get(k) != y[part].get(k)]
                odd += len(keys)
                for k in keys[:12]:
                    print(f"  {name} step {i} {SCENES[name][1][i][0][:1]} {k}: vanilla {x[part].get(k)}, flint {y[part].get(k)}")
                if len(keys) > 12:
                    print(f"  ... and {len(keys) - 12} more")
        told = sum(len(x["said"]) + len(x["known"]) for x in a[name])
        print(f"{name}: {told} told, {odd} differ")


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], dict(a.split("=", 1) for a in sys.argv[7:]))
    else:
        compare(sys.argv[2], sys.argv[3])
