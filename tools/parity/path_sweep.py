#!/usr/bin/env python3
"""The ways mobs find, on vanilla and on Flint, node by node: every kind of mob in a small walled place full of
random blocks (out of all the game has) looks for a way to a player who holds its food or has just hit it. Both
servers tell an operator's client that asks (the "debug subscriptions" of clients with debug renderers) the way
and everything the search looked at: place, kind of ground, cost. Path finding rolls no dice, so all of it has
to be the same.

usage: path_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD REPORTS [first=N] [places=N] [mobs=a,b] [full=1] [walk=1]
       path_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, offline mode, nobody else online. REPORTS is the folder with the
registries.json and blocks.json of vanilla's data generator. Sixteen places at once (numbers `first` and up) take
about a minute. The mobs stay where they are unless told to `walk`; then there are ways from more spots, but dice
decide which. With `full` the nodes the search looked at are kept too, to see where two of them part.
"""
import collections, hashlib, json, os, random, re, struct, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from javabot import rvi, vi
from behave_sweep import wait_ticks
from beside_sweep import Sitter
from interact_sweep import save
from place_sweep import Stage

ADD_ENTITY, DEBUG_VALUE, ASK, PATHS = 1, 29, 23, 5
GROUND, COPY, ROW, WIDE, APART, DEEP, HIGH = -58, 30, 4, 12, 6, 10, 6
SKIP = ("player", "ender_dragon", "mannequin", "armor_stand", "giant", "ghast", "bat", "phantom", "vex", "shulker", "slime", "magma_cube")
FOOD = {
    "wheat": "cow mooshroom sheep goat llama trader_llama", "carrot": "pig rabbit", "wheat_seeds": "chicken", "golden_carrot": "horse donkey mule skeleton_horse",
    "cactus": "camel", "rabbit_foot": "camel_husk", "cod": "cat ocelot", "bamboo": "panda", "seagrass": "turtle", "warped_fungus": "strider",
    "tropical_fish_bucket": "axolotl", "slime_ball": "frog tadpole sulfur_cube", "dandelion": "bee", "torchflower_seeds": "sniffer", "spider_eye": "armadillo",
    "snowball": "happy_ghast", "pufferfish": "nautilus zombie_nautilus", "red_mushroom": "zombie_horse",
}
# Blocks that would carry a mob away, make new ones or change by themselves.
NEVER = ("portal", "gateway", "spawner", "creaking_heart", "moving_piston", "command_block", "frosted_ice", "dragon_egg", "tnt", "structure_block", "test_block")
# What path finding cares about most.
OFTEN = """stone_slab stone_slab[type=top] oak_stairs oak_stairs[half=top] oak_fence cobblestone_wall oak_fence_gate oak_fence_gate[open=true] oak_trapdoor
oak_trapdoor[open=true] iron_trapdoor water water water lava fire soul_fire magma_block campfire campfire[lit=false] cactus sweet_berry_bush[age=3] wither_rose
powder_snow honey_block soul_sand cobweb ladder vine scaffolding rail powered_rail white_carpet snow[layers=1] snow[layers=4] snow[layers=7] snow[layers=8]
big_dripleaf pointed_dripstone cocoa oak_leaves glass_pane iron_bars chest cauldron water_cauldron lava_cauldron dirt_path farmland mud slime_block turtle_egg
lily_pad oak_door oak_door[open=true] iron_door iron_door[open=true] copper_door air air air""".split()


def corner(i):
    return (i % ROW - ROW // 2) * (WIDE + APART) + 1, (i // ROW - ROW // 2) * (DEEP + 2) + 1


def place(n, blocks):
    """The blocks of a place: {(x, y, z): block}, y from the lower of two layers of ground."""
    dice, names = random.Random(n), sorted(blocks)

    def any_block():
        if dice.random() < 0.6:
            return dice.choice(OFTEN)
        name = dice.choice(names)
        state = dice.choice(blocks[name]["states"]).get("properties", {})
        return name + "[" + ",".join(f"{k}={v}" for k, v in sorted(state.items())) + "]"

    wet, full = dice.random() < 0.25, dice.choice((0.15, 0.3, 0.45))
    out = {(x, y, z): "stone" for x in range(WIDE) for z in range(DEEP) for y in (0, 1)}
    if wet:
        deep = dice.randint(3, 5)
        out |= {(x, y, z): "water" for x in range(WIDE) for z in range(DEEP) for y in range(2, deep)}
    for x in range(WIDE):
        for z in range(DEEP):
            top = dice.choices((2, 3, 4, 1, 0), (80, 9, 4, 5, 3))[0]
            for y in range(2, top):
                out[x, y, z] = "stone"
            for y in range(top, 2):
                out[x, y, z] = "water" if wet else "air"
            if dice.random() < 0.12 and top:
                out[x, top - 1, z] = any_block()
            for y in range(top, 6):
                if dice.random() < full / (1 + y - top):
                    b = any_block()
                    if "door" in b and "trap" not in b:
                        more = "," + b[b.index("[") + 1:-1] if "[" in b else ""
                        b, up = (re.sub(r"\[.*", "", b) + f"[half={h}{re.sub(',half=[a-z]*', '', more)}]" for h in ("lower", "upper"))
                        out[x, y + 1, z] = up
                    out[x, y, z] = b
    # Room for the mob on one side and for the player on the other.
    for mx, mz, wide in ((2, dice.randint(2, DEEP - 3), 1), (dice.randint(6, 9), dice.randint(0, DEEP - 1), 0)):
        for x in range(mx - wide, mx + wide + 1):
            for z in range(mz - wide, mz + wide + 1):
                out[x, 1, z] = "stone"
                for y in range(2, 5):
                    out[x, y, z] = "water" if wet and y < deep else "air"
        out["player" if (mx, wide) != (2, 1) else "mob"] = (mx, mz)
    return out


def digest(nodes):
    return hashlib.md5(json.dumps(sorted(nodes)).encode()).hexdigest()[:12]


class Listener(Sitter):
    """A player to go after; one of them hears of all the ways."""

    sweep = None

    def on_packet(self, pid, d):
        if self.sweep and self.state == "play" and pid in (ADD_ENTITY, DEBUG_VALUE):
            return self.sweep.hear(pid, d)
        super().on_packet(pid, d)


class Sweep(Stage):
    def __init__(self, game, port, password, reports, opts):
        super().__init__(port, password, opts["mobs"].split(",") if "mobs" in opts else None, "")
        self.kinds = [k for k in self.kinds if k not in SKIP]
        reg = json.load(open(os.path.join(reports, "registries.json")))["minecraft:entity_type"]["entries"]
        self.names = {v["protocol_id"]: k[len("minecraft:"):] for k, v in reg.items()}
        blocks = json.load(open(os.path.join(reports, "blocks.json")))
        self.blocks = {k[len("minecraft:"):]: v for k, v in blocks.items() if not any(n in k for n in NEVER)}
        still = ",attributes:[{id:movement_speed,base:0},{id:flying_speed,base:0},{id:knockback_resistance,base:1}]"
        self.extra = "" if "walk" in opts else still
        self.full, self.room, self.last, self.found = "full" in opts, {}, {}, {}
        r = self.r
        for c in ("difficulty hard", "time set 18000", "gamerule mob_griefing false", "gamerule immediate_respawn true", "clear @a"):
            r.cmd(c)
        self.clear()
        javabot.setup("127.0.0.1", game, "/tmp/behave", {})
        self.them = [Listener(f"Goal{i}", {}) for i in range(ROW * ROW)]
        for w in self.them:
            while not (w.pos and w.id):
                time.sleep(0.02)
            for c in ("gamemode creative {}", "attribute {} max_health base set 1024", "attribute {} knockback_resistance base set 1", "effect give {} resistance infinite 4 true", "clear {}"):
                r.cmd(c.format(w.name))
        r.cmd(f"op {self.them[ROW + 1].name}")
        self.them[ROW + 1].send(ASK, vi(1) + vi(PATHS))
        self.them[ROW + 1].sweep = self

    def walls(self, block):
        for top in (GROUND, GROUND + COPY):
            for y in range(top - 2, top + HIGH + 1):
                self.r.cmd(f"fill -40 {y} -26 40 {y} 26 {block}")

    def build(self, first):
        r = self.r
        # (Survival players with nothing under them are thrown out.)
        r.cmd("gamemode creative @a")
        self.walls("bedrock")
        # (What is still due to flow or fall from the places before would go on in the new ones.)
        self.step(40)
        self.places = [place(first + i, self.blocks) for i in range(ROW * ROW)]
        self.restless = set()
        for i, p in enumerate(self.places):
            x0, z0 = corner(i)
            r.cmd(f"fill {x0} {GROUND + COPY} {z0} {x0 + WIDE - 1} {GROUND + COPY + HIGH - 1} {z0 + DEEP - 1} air strict")
            for at, block in p.items():
                if at not in ("mob", "player") and not (at[1] < 2 and block == "stone"):
                    r.cmd(f"setblock {x0 + at[0]} {GROUND + COPY - 2 + at[1]} {z0 + at[2]} {block} strict")
            self.mend(i, True)
            x, z = p["player"]
            r.cmd(f"tp {self.them[i].name} {x0 + x + .5} {GROUND} {z0 + z + .5} 90 0")
        self.step(3)
        r.cmd("gamemode survival @a")

    def mend_all(self):
        """All places as they were. What flowed or fell may have more to come, so that is waited for (but in a place
        that never comes to rest only once)."""
        for _ in range(9):
            changed = {i for i in range(len(self.places)) if self.mend(i)} - self.restless
            if not changed:
                return
            wait_ticks(self.r, 40)
        self.restless |= changed

    def mend(self, i, always=False):
        x, z = corner(i)
        box = f"{x} {GROUND + COPY - 2} {z} {x + WIDE - 1} {GROUND + COPY + HIGH - 1} {z + DEEP - 1} {x} {GROUND - 2} {z}"
        if always or "passed" not in self.r.cmd(f"execute if blocks {box} all"):
            answer = self.r.cmd(f"clone {box} strict replace force")
            assert "Successfully" in answer, answer
            return True

    def hear(self, pid, d):
        e, j = rvi(d, 0)
        if pid == ADD_ENTITY:
            kind, j = rvi(d, j + 16)
            x, y, z = struct.unpack(">3d", d[j:j + 24])
            for i in range(ROW * ROW):
                x0, z0 = corner(i)
                if x0 <= x < x0 + WIDE and z0 <= z < z0 + DEEP:
                    self.room[e] = (i, self.names[kind])
            return
        what, j = rvi(d, j)
        if what != PATHS or not d[j] or e not in self.room:
            return
        # Only how far it got on its way changes from tick to tick.
        same = d[j + 1:j + 2] + d[j + 6:-1]
        if self.last.get(e) == same:
            return
        self.last[e] = same
        i, kind = self.room[e]
        (x0, z0), y0 = corner(i), GROUND - 2
        reached, (x, y, z) = d[j + 1], javabot.unpos(struct.unpack(">Q", d[j + 6:j + 14])[0])
        target = [x - x0, y - y0, z - z0]
        j += 14
        lists = []
        for _ in range(4):
            n, j = rvi(d, j)
            nodes = []
            for _ in range(n):
                x, y, z, walked, malus, closed, ty = struct.unpack(">iiiff?B", d[j:j + 22])
                nodes.append([x - x0, y - y0, z - z0, round(walked, 3), malus, ty, round(struct.unpack(">f", d[j + 22:j + 26])[0], 3), closed])
                j += 26
            lists.append(nodes)
        way, seen_open, seen, _ = lists
        found = {"reached": reached, "way": way, "open": digest(seen_open), "looked": digest(seen), "wide": round(struct.unpack(">f", d[j:j + 4])[0], 3)}
        if self.full:
            found |= {"all_open": seen_open, "all_looked": seen}
        key = f"{self.first + i} {kind} {way[0][:3] if way else None} to {target}"
        self.found.setdefault(key, []).append(found)

    def run(self, first):
        r, self.first = self.r, first
        self.build(first)
        food = {k: item for item, kinds in FOOD.items() for k in kinds.split()}
        for kind in self.kinds:
            r.cmd(f"item replace entity @a weapon.mainhand with {food[kind]}" if kind in food else "clear @a")
            for i, p in enumerate(self.places):
                (x0, z0), (x, z) = corner(i), p["mob"]
                r.cmd(f'summon {kind} {x0 + x + .5} {GROUND} {z0 + z + .5} {{Tags:["t","r{i}"],PersistenceRequired:1b,equipment:{{}}{self.extra}}}')
            self.step(1)
            if kind not in food:
                for i, w in enumerate(self.them):
                    r.cmd(f"damage @e[tag=r{i},limit=1] 0.01 player_attack by {w.name}")
            # (Who looks for somebody to hit does so once a second.)
            wait_ticks(r, 14 if kind in food else 32)
            r.cmd("tp @e[type=!player] 0 -300 0")
            r.cmd("kill @e[type=!player]")
            wait_ticks(r, 21)
            self.mend_all()

    def end(self):
        self.r.cmd("gamemode creative @a")
        self.clear()
        self.r.cmd(f"deop {self.them[ROW + 1].name}")
        for w in self.them:
            w.open = False
        self.walls("air")
        for c in ("tick rate 20", "tick unfreeze", "forceload remove all", "difficulty easy"):
            self.r.cmd(c)


def run(out, game, port, password, reports, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    s = Sweep(game, port, password, reports, opts)
    first = int(opts.get("first", 0))
    for n in range(first, first + int(opts.get("places", 16)), 16):
        started = time.time()
        s.run(n)
        found |= s.found
        save(out, found)
        print(f"places {n} to {n + 15}: {time.time() - started:.0f} s, {len(found)} ways", flush=True)
    s.end()


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    both, odd = sorted(a.keys() & b.keys()), collections.defaultdict(list)
    for k in both:
        (x, y), kind = (min(((p, q) for p in a[k] for q in b[k]), key=lambda pq: sum(pq[0][f] != pq[1][f] for f in pq[0]))), k.split()[1]
        what = [f for f in ("reached", "way", "looked", "open", "wide") if x[f] != y[f]]
        if what:
            odd[kind, " ".join(what)].append(k)
    for (kind, what), ks in sorted(odd.items(), key=lambda o: -len(o[1])):
        print(f"{len(ks):4} {kind}: {what}; such as {ks[0]}")
    tried = collections.Counter(k.split()[1] for k in both)
    print(f"{len(both)} ways of {len(tried)} kinds on both ({len(a)} and {len(b)}), {sum(map(len, odd.values()))} differ")
    print("few or none:", ", ".join(k for k in sorted({k.split()[1] for k in a.keys() | b.keys()}) if tried[k] < 5))


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], dict(a.split("=", 1) for a in sys.argv[7:]))
    else:
        compare(sys.argv[2], sys.argv[3])
