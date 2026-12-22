#!/usr/bin/env python3
"""Whom searches by place name, and in which order, after the same summonings and moves; and how
a crowd shoves itself apart.

usage: search_order.py run OUT_TXT RCON_PORT [SEED]
       search_order.py compare VANILLA_TXT FLINT_TXT

360 entities of 16 kinds are summoned, sent about by `/tp` one by one and in groups (also out of
their cube of 16 blocks and back), some are killed; in between, 1,500 searches with distances,
boxes, types, tags, limits and sortings are answered by the names of those found. Then the crowd
has 40 ticks in which boats, carts and mobs without a mind that stand in each other shove, collide
and board, and where each one is and how fast it moves is read after each. Both servers: a flat
world, RCON on (password "parity"), nobody online.
"""
import os, random, re, struct, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from entity_run import Rcon as Plain

KINDS = "pig marker armor_stand item ghast minecart oak_boat arrow interaction area_effect_cloud tnt experience_orb cushion item_display ender_pearl creeper".split()
MORE = {
    "item": ',Item:{id:"stone",count:1}',
    "area_effect_cloud": ",Duration:100000,Radius:1f,RadiusPerTick:0f",
    "tnt": ",fuse:30000",
}
TAGS = "undead impact_projectiles arrows boat".split()


class Rcon(Plain):
    """Long answers come in pieces of 4,096 bytes."""

    def cmd(self, text, kind=2):
        out = last = super().cmd(text, kind)
        while len(last) == 4096:
            n = struct.unpack("<i", self._read(4))[0]
            last = self._read(n)[8:-2].decode()
            out += last
        return out


def run(path, port, seed):
    r, rng, out, n = Rcon(port, "parity"), random.Random(seed), open(path, "w"), 0
    pick, kinds = rng.choice, []

    def at():
        return f"{rng.randrange(-120, 120) / 4} {rng.randrange(-240, 0) / 4} {rng.randrange(-120, 120) / 4}"

    def group():
        return f"tag=g{rng.randrange(7)}"

    def summon(count):
        nonlocal n
        for _ in range(count):
            kind = pick(KINDS)
            kinds.append(kind)
            more = f",Value:{n + 1}" if kind == "experience_orb" else MORE.get(kind, "")
            r.cmd(f'summon {kind} {at()} {{Tags:["e{n}","g{n % 7}"],NoGravity:1b,NoAI:1b,Silent:1b,Invulnerable:1b{more}}}')
            n += 1

    def ask(*options):
        p = at()
        sel = f"@e[{','.join(options)}]"
        names = re.findall(r"e[0-9]+", r.cmd(f"execute positioned {p} as {sel} run data get entity @s Tags"))
        out.write(f"{sel} at {p}: {' '.join(names)}\n")

    def searches():
        for _ in range(25):
            ask(f"distance=..{pick([3, 8, 15, 30])}")
            ask(*(f"d{a}={rng.randrange(-20, 20)}" for a in "xyz"))
            ask(f"type={pick(KINDS)}", "distance=..25")
            ask("distance=..20", f"limit={rng.randrange(1, 6)}")
            ask("distance=..20", f"limit={rng.randrange(1, 6)}", f"sort={pick(['nearest', 'furthest'])}")
            ask(f"type={pick(KINDS)}", "limit=3")
            ask(group(), "limit=4")
            ask(group(), "distance=..40", "limit=4")
            ask(group(), "limit=1", "sort=nearest")
            ask(f"type=#minecraft:{pick(TAGS)}", "distance=..60")

    def places(tick):
        now = {}
        for g in range(7):
            each = f"execute as @e[tag=g{g}] run data get entity @s"
            names = re.findall(r'"(e[0-9]+)"', r.cmd(f"{each} Tags"))
            for what in ("Pos", "Motion"):
                for name, v in zip(names, re.findall(r"\[([^\]]*)\]", r.cmd(f"{each} {what}"))):
                    now.setdefault(name, []).append(v)
        for name, (pos, vel) in sorted(now.items(), key=lambda e: int(e[0][1:])):
            # (Items and orbs in the ground pop out of it by chance.)
            if kinds[int(name[1:])] not in ("item", "experience_orb") or float(pos.split(",")[1].rstrip("d")) >= -60:
                out.write(f"tick {tick} {kinds[int(name[1:])]} {name}: {pos}; {vel}\n")

    for c in ("gamerule spawn_mobs false", "gamerule max_entity_cramming 0", "forceload add -48 -48 47 47"):
        r.cmd(c)
    time.sleep(3)
    for c in ("kill @e[type=!player]", "tick step 2", "tick freeze"):
        r.cmd(c)
    time.sleep(1)
    summon(260)
    searches()
    for i in range(4):
        for _ in range(30):
            r.cmd(f"tp @e[tag=e{rng.randrange(n)}] {at()}")
        r.cmd(f"execute as @e[{group()}] at @s run tp @s ~{pick([-9, 5, 16])} ~{pick([-7, 0, 3])} ~{pick([-12, 7])}")
        r.cmd(f"execute positioned {at()} as @e[distance=..18] at @s run tp @s ~{pick([-16, 8, 3])} ~ ~{pick([-3, 16])}")
        summon(25)
        if i % 2:
            r.cmd(f"kill @e[tag=e{rng.randrange(n)}]")
        searches()
    for tick in range(40):
        places(tick)
        r.cmd("tick step 1")
        time.sleep(0.08)
    searches()
    r.cmd("tick unfreeze")


def compare(van, fl):
    a, b = open(van).read().splitlines(), open(fl).read().splitlines()
    differ = [(x, y) for x, y in zip(a, b) if x != y]
    for x, y in differ[:20]:
        print("vanilla:", x[:300])
        print("flint:  ", y[:300], "\n")
    searches = sum(x.startswith("@") for x in a)
    print(f"{searches} searches and {len(a) - searches} places, {len(differ) + abs(len(a) - len(b))} differ")


if sys.argv[1] == "run":
    run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]) if len(sys.argv) > 4 else 5)
else:
    compare(*sys.argv[2:4])
