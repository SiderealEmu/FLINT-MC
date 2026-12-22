#!/usr/bin/env python3
"""Pairs of animals in love, shut in a room each, on vanilla and on Flint: how long it takes them,
what the young one is like (variant, colour, collar, owner, genes, health, speed...), what becomes
of the parents, the experience, and the eggs or spawn where there is no young one.

usage: breed_sweep.py run OUT_JSON RCON_PORT PASSWORD [runs=N] [mobs=a,b]
       breed_sweep.py compare VANILLA_JSON FLINT_JSON [SURE]

Both servers: a flat world, RCON on, nobody online. A run of every couple takes a minute or two.
"""
import collections, itertools, json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from interact_sweep import save
from mob_sweep import flat, snbt
from pair_sweep import GROUND, ROW, Rooms, room

# (An armour stand in each room: pets whose owner is away stay sitting.)
OWNER, OTHER = "Owner:[I;1,2,3,ROOM]", "Owner:[I;5,6,7,ROOM]"


def horse(health, speed, jump):
    return ('attributes:[{id:"minecraft:max_health",base:%sd},{id:"minecraft:movement_speed",base:%sd},{id:"minecraft:jump_strength",base:%sd}]' % (health, speed, jump))


SLOW, FAST = horse(15, 0.1125, 0.4), horse(30, 0.3375, 1.0)
# (mother, father, what they are, what stands in the room)
COUPLES = [
    ("cow", "cow", 'variant:"cold"', 'variant:"warm"'), ("pig", "pig", 'variant:"cold"', 'variant:"warm"'),
    ("chicken", "chicken", 'variant:"cold"', 'variant:"warm"'), ("sheep", "sheep", "Color:3b", "Color:3b"),
    ("mooshroom", "mooshroom", 'Type:"red"', 'Type:"brown"'), ("mooshroom", "cow", "", ""), ("cow", "cow", "", ""),
    ("wolf", "wolf", f'{OWNER},variant:"ashen",CollarColor:0b', f'{OTHER},variant:"black",CollarColor:15b'),
    ("wolf", "wolf", f"{OWNER},CollarColor:1b", f"{OWNER},CollarColor:5b"), ("wolf", "wolf", "", ""),
    ("cat", "cat", f'{OWNER},variant:"red",CollarColor:0b', f'{OTHER},variant:"black",CollarColor:15b'), ("cat", "cat", "", ""),
    ("ocelot", "ocelot", "", ""), ("ocelot", "ocelot", "Trusting:1b", "Trusting:1b"),
    ("fox", "fox", 'Type:"red"', 'Type:"snow"'), ("fox", "fox", "Trusted:[[I;1,2,3,4]]", "Trusted:[[I;5,6,7,8]]"), ("fox", "fox", "Trusted:[[I;1,2,3,4],[I;4,4,4,4]]", ""),
    ("rabbit", "rabbit", "RabbitType:0", "RabbitType:1"), ("rabbit", "rabbit", "RabbitType:3", "RabbitType:3"),
    ("horse", "horse", f"Tame:1b,Variant:0,{SLOW}", f"Tame:1b,Variant:1030,{FAST}"), ("horse", "horse", f"Tame:1b,Variant:0,{SLOW}", f"Tame:1b,Variant:0,{SLOW}"),
    ("horse", "horse", f"Tame:1b,Variant:6,{FAST}", f"Tame:1b,Variant:6,{FAST}"), ("horse", "donkey", f"Tame:1b,{SLOW}", f"Tame:1b,{FAST}"),
    ("donkey", "donkey", f"Tame:1b,{SLOW}", f"Tame:1b,{FAST}"), ("donkey", "horse", "Tame:1b", "Tame:1b"), ("mule", "mule", "Tame:1b", "Tame:1b"),
    ("horse", "horse", "", ""), ("skeleton_horse", "skeleton_horse", "Tame:1b", "Tame:1b"), ("zombie_horse", "zombie_horse", "Tame:1b", "Tame:1b"),
    ("llama", "llama", "Tame:1b,Strength:1,Variant:0", "Tame:1b,Strength:3,Variant:3"), ("llama", "llama", "Tame:1b,Strength:5,Variant:1", "Tame:1b,Strength:5,Variant:1"),
    ("trader_llama", "trader_llama", "Tame:1b", "Tame:1b"), ("llama", "trader_llama", "Tame:1b,Variant:2", "Tame:1b,Variant:2"),
    ("camel", "camel", "", ""), ("camel_husk", "camel_husk", "", ""), ("camel", "camel_husk", "", ""),
    ("goat", "goat", "IsScreamingGoat:0b", "IsScreamingGoat:0b"), ("goat", "goat", "IsScreamingGoat:1b", "IsScreamingGoat:1b"),
    ("panda", "panda", 'MainGene:"brown",HiddenGene:"brown"', 'MainGene:"weak",HiddenGene:"weak"'), ("panda", "panda", 'MainGene:"lazy",HiddenGene:"normal"', 'MainGene:"playful",HiddenGene:"worried"'),
    ("bee", "bee", "", ""), ("hoglin", "hoglin", "", ""), ("strider", "strider", "", ""), ("armadillo", "armadillo", "", ""), ("polar_bear", "polar_bear", "", ""),
    ("turtle", "turtle", "", ""), ("frog", "frog", 'variant:"cold"', 'variant:"warm"'), ("axolotl", "axolotl", "Variant:0", "Variant:1"), ("axolotl", "axolotl", "Variant:4", "Variant:4"),
    ("sniffer", "sniffer", "", ""), ("nautilus", "nautilus", "", ""), ("nautilus", "nautilus", OWNER, OWNER), ("zombie_nautilus", "zombie_nautilus", OWNER, OWNER),
    ("happy_ghast", "happy_ghast", "", ""), ("parrot", "parrot", OWNER, OWNER), ("squid", "squid", "", ""), ("dolphin", "dolphin", "", ""),
    # One that may not, for each reason.
    ("cow", "pig", "", ""), ("cow", "cow", "", "InLove:0"), ("cow", "cow", "", "Age:100"), ("cow", "cow", "", "Age:-100"),
    ("wolf", "wolf", OWNER, ""), ("wolf", "wolf", f"{OWNER},Sitting:1b", OWNER), ("cat", "cat", OWNER, ""), ("cat", "cat", f"{OWNER},Sitting:1b", OWNER),
    ("horse", "horse", "Tame:1b", ""), ("fox", "fox", "Sleeping:1b", ""), ("fox", "fox", "Sitting:1b", ""),
] + [("sheep", "sheep", f"Color:{a}b", f"Color:{b}b") for a, b in itertools.combinations(range(16), 2)]
WHEN = tuple(range(40, 401, 20))
SKIP = ("UUID", "Pos", "Motion", "Rotation", "Tags", "OnGround", "fall_distance", "Air", "Brain", "Fire", "HurtTime", "HurtByTimestamp", "InLove", "Age", "EggLayTime", "scute_time", "leash")
WET = ("axolotl", "nautilus", "zombie_nautilus", "squid", "dolphin")


class Pens(Rooms):
    def build(self):
        super().build()
        for c in ("weather clear", "gamerule mob_drops true"):
            self.r.cmd(c)

    def run(self, couples):
        """For each couple: when, the young one's data, the parents' age, what lies there."""
        self.empty()
        r = self.r
        lived = [(i, c) for i, c in enumerate(couples) if c]
        for i, (a, b, x, y) in lived:
            cx, cz = room(i)
            wet = a in WET
            r.cmd(f"fill {cx - 3} {GROUND} {cz - 3} {cx + 3} {GROUND + 2} {cz + 3} {'water' if wet else 'air'}")
            r.cmd(f"fill {cx - 3} {GROUND - 1} {cz - 3} {cx + 3} {GROUND - 1} {cz + 3} {'sand' if a == 'turtle' else 'grass_block'}")
            if a == "frog":
                r.cmd(f"fill {cx + 2} {GROUND - 1} {cz - 3} {cx + 3} {GROUND - 1} {cz + 3} water")
            if a == "panda":
                r.cmd(f"fill {cx + 3} {GROUND} {cz - 3} {cx + 3} {GROUND} {cz + 1} bamboo")
        for i, (a, b, x, y) in lived:
            cx, cz = room(i)
            for u in ("1,2,3", "5,6,7"):
                r.cmd(f'summon armor_stand {cx + .5} {GROUND + 4} {cz + .5} {{UUID:[I;{u},{i}],Tags:["p","o{i}"],Marker:1b,Invulnerable:1b}}')
            home = f"home_pos:[I;{cx},{GROUND},{cz}],has_egg:0b" if a == "turtle" else ""
            for side, t, dx, more in (("a", a, -1, x), ("b", b, 1, y)):
                data = [f'Tags:["p","{side}{i}"]', "PersistenceRequired:1b"] + [d for d in (more, home) if d] + ([] if "InLove" in more else ["InLove:600"])
                r.cmd(f"summon {t} {cx + dx + .5} {GROUND} {cz + .5} {{{','.join(data).replace('ROOM', str(i))}}}")
        rows, now = [{} for _ in couples], 0
        for at in WHEN:
            self.step(at - now)
            now = at
            for text in r.cmd("execute as @e[tag=!p,tag=!seen] run data get entity @s").split("has the following entity data: ")[1:]:
                self.note(rows, at, snbt(text[: text.rindex("}") + 1]))
            r.cmd("tag @e[tag=!p] add seen")
        for text in r.cmd("execute as @e[tag=p] run data get entity @s").split("has the following entity data: ")[1:]:
            d = snbt(text[: text.rindex("}") + 1])
            mark = next(t for t in d["Tags"] if t != "p")
            if mark[0] == "o":
                continue
            row = rows[int(mark[1:])]
            row[f"rests {mark[0]}"] = int(d.get("Age", "0")) > 1000
            row[f"in love {mark[0]}"] = int(d.get("InLove", "0")) > 0
            for k in ("has_egg", "Health"):
                if k in d:
                    row[f"{k} {mark[0]}"] = d[k]
        for i, (a, *_rest) in lived:
            cx, cz = room(i)
            if a == "frog":
                n = re.search(r"\d+", r.cmd(f"fill {cx - 3} {GROUND} {cz - 3} {cx + 3} {GROUND + 1} {cz + 3} air replace frogspawn"))
                row = rows[i]
                row["frogspawn"] = int(n[0]) if n else 0
        return rows

    def note(self, rows, at, d):
        x, z = (float(v.rstrip("d")) for v in (d["Pos"][0], d["Pos"][2]))
        for i, row in enumerate(rows):
            cx, cz = room(i)
            if abs(x - cx - 0.5) < 4 and abs(z - cz - 0.5) < 4:
                if "Value" in d:
                    row["experience"] = row.get("experience", 0) + int(d["Value"].rstrip("s")) * int(d.get("Count", "1"))
                elif "Item" in d:
                    row.setdefault("items", []).append(d["Item"]["id"])
                else:
                    row["young"] = row.get("young", 0) + 1
                    row["born by"] = at
                    row["age"] = "young" if int(d.get("Age", "0")) < 0 else "grown"
                    row.update({f"its {k}": re.sub(rf'"{i}"', '"ROOM"', v) for k, v in flat({k: v for k, v in d.items() if k not in SKIP}).items()})


def apart(couples):
    """Batches of rooms where nobody finds a mate next door (sheep of all colours are many, and
    take the nearest)."""
    left = list(couples)
    while left:
        rooms = []
        for i in range(ROW * ROW):
            near = [rooms[j] for j in ([i - 1] if i % ROW else []) + [i - ROW + d for d in (-1, 0, 1) if 0 <= i % ROW + d < ROW] if 0 <= j < i and rooms[j]]
            kinds = {t for c in near for t in c[:2]}
            rooms.append(next((c for c in left if not kinds & set(c[:2])), None) or next((c for c in left if c[:2] == ("sheep", "sheep")), None))
            if rooms[i]:
                left.remove(rooms[i])
        yield rooms


def name(c):
    return f"{c[0]}+{c[1]} [{c[2]}] [{c[3]}]"


def run(out, port, password, couples, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    pens, started = Pens(port, password, "", False), time.time()
    done = 0
    for batch in apart(couples * int(opts.get("runs", 1))):
        for c, row in zip(batch, pens.run(batch)):
            if c:
                found.setdefault(name(c), []).append(row)
        done += sum(map(bool, batch))
        save(out, found)
        print(f"{done} couples: {time.time() - started:.0f} s", flush=True)
    pens.empty()
    for c in ("tick unfreeze", "tick rate 20", "forceload remove all", "difficulty easy"):
        pens.r.cmd(c)


def number(v):
    try:
        return float(re.sub(r'^"?(-?[\d.E-]+)[bsfdL]?"?$', r"\1", str(v)))
    except ValueError:
        return None


def differences(a, b):
    out = []
    for couple in a:
        x, y = a[couple], b.get(couple)
        if not y:
            continue
        for k in sorted({k for r in x + y for k in r}):
            us, vs = [r.get(k) for r in x], [r.get(k) for r in y]
            kinds = {json.dumps(v) for v in us + vs}
            nums = [[number(v) for v in l if v is not None] for l in (us, vs)]
            if len(kinds) > 6 and all(nums) and all(n is not None for l in nums for n in l):
                (p, s), (q, t) = ((sum(l) / len(l), sum((n - sum(l) / len(l)) ** 2 for n in l) / max(1, len(l) - 1) / len(l)) for l in nums)
                sure = abs(p - q) / max((s + t) ** 0.5, 1e-9 + 1e-6 * abs(p))
                out.append((sure, couple, f"{k}: {p:.5g} | {q:.5g}"))
                continue
            for v in kinds:
                p, q = (sum(json.dumps(w) == v for w in l) for l in (us, vs))
                n, m = len(us), len(vs)
                share = (p + q + 1) / (n + m + 2)
                sure = abs(p / n - q / m) / (share * (1 - share) * (1 / n + 1 / m)) ** 0.5
                out.append((sure, couple, f"{k} is {v}: {p} of {n} | {q} of {m}"))
    return sorted(out, reverse=True)


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        sure = float(sys.argv[4]) if len(sys.argv) > 4 else 3.5
        found = differences(*(json.load(open(f)) for f in sys.argv[2:4]))
        odd = [d for d in found if d[0] > sure]
        for z, couple, what in odd:
            print(f"{z:.1f} {couple}: {what}")
        print(len(odd), "of", len(found), "comparisons,", len({d[1] for d in odd}), "couples")
    else:
        opts = dict(o.split("=", 1) for o in sys.argv[5:])
        some = opts.get("mobs", "").split(",") if "mobs" in opts else None
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], [c for c in COUPLES if not some or c[0] in some], opts)
