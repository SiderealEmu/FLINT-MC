#!/usr/bin/env python3
"""Every mob and entity type in one go, on vanilla and on Flint: what they save, which damage
hurts them, what lightning does to things that are not alive.

usage: mob_sweep.py data|damage|lightning OUT_JSON [rcon_port] [rcon_password]
       mob_sweep.py compare VANILLA_JSON FLINT_JSON

Run each sweep on both servers (flat world, RCON on, nobody online, no pause when empty),
then compare the two files. The types and the damage kinds are read from Flint's sources.
`data` takes 6 seconds, `damage` (51 kinds of damage on 92 living types) half a minute,
`lightning` 2 seconds.

Differences that are only a matter of when the data was read are left out or easy to tell:
ages and other timers differ by a tick or two. Known to differ: vanilla's fire counter rests
at -1 (NoAI mobs that never moved do not burn from lightning there), Flint's at 0.
"""
import json, os, re, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from entity_run import Rcon

SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../src/game")
CLEAN = ["gamerule spawn_mobs false", "gamerule mob_griefing false", "gamerule mob_drops false", "gamerule entity_drops false",
         "gamerule block_drops false", "gamerule max_entity_cramming 0", "gamerule natural_health_regeneration false",
         "weather clear 100000", "difficulty normal", "forceload add 0 0 60 100", "kill @e[type=!player]"]


def types():
    """(name, living) of everything /summon knows."""
    found = re.findall(r'MobType \{ name: "(\w+)".*? flags: ([\w:| ]+),', open(f"{SRC}/mob/types_gen.rs").read())
    return [(name, "::LIVING" in flags) for name, flags in found if "::SUMMON" in flags]


def damage_kinds():
    text = open(f"{SRC}/damage.rs").read()
    return re.findall(r'=> "(\w+)"', text[text.index("pub fn name(self)"):].split("\n    }\n")[0])


def clear(r):
    # Cubes split and riders fall off: more than once.
    for _ in range(3):
        r.cmd("kill @e[type=!player]")
        time.sleep(0.4)


def data(r):
    out = {}
    names = [t for t, _ in types()]
    r.cmd("time set noon")
    for _ in range(3):
        said = [r.cmd(f'summon {t} {1 + 3 * (i % 13)} -60 {1 + 3 * (i // 13)} {{Tags:["s","s{i}"],NoAI:1b}}') for i, t in enumerate(names)]
        time.sleep(0.5)
        for i, t in enumerate(names):
            out.setdefault(t, []).append([said[i], r.cmd(f"data get entity @e[tag=s{i},limit=1]")])
        clear(r)
    return out


def damage(r):
    out = {}
    r.cmd("time set midnight")
    for t in [t for t, living in types() if living]:
        row = out[t] = {}
        for k in damage_kinds():
            r.cmd(f'summon {t} 8 -60 8 {{Tags:["s"],NoAI:1b,NoGravity:1b,Silent:1b,attributes:[{{id:"max_health",base:100d}}],Health:100f}}')
            took = r.cmd(f"damage @e[tag=s,limit=1] 10 {k}")
            row[k] = [took.split(" ")[0], r.cmd("data get entity @e[tag=s,limit=1] Health").rsplit(" ", 1)[-1]]
            # Out of the way first: some bodies stay for a while.
            for c in ("tag @e[tag=s] remove s", "tp @e[type=!player] 8 -200 8", "kill @e[type=!player]"):
                r.cmd(c)
    return out


def lightning(r):
    names = [t for t, living in types() if not living and t not in ("lightning_bolt", "fishing_bobber", "firework_rocket")]
    at = [(1 + 9 * (i % 5), 1 + 9 * (i // 5)) for i in range(len(names))]
    r.cmd("fill 0 -60 0 60 -58 100 air")
    for x, z in at:
        r.cmd(f"setblock {x} -60 {z - 1} stone")  # for what hangs on a wall
    out = {t: {} for t in names}
    for what in ("damage", "bolt"):
        for i, t in enumerate(names):
            out[t]["summon"] = r.cmd(f'summon {t} {at[i][0]} -60 {at[i][1]} {{Tags:["{what}{i}"],facing:3,Facing:3,NoGravity:1b}}').split(" ")[0]
        if what == "bolt":
            time.sleep(0.15)
        for i, t in enumerate(names):
            hit = r.cmd(f"damage @e[tag={what}{i},limit=1] 5 lightning_bolt" if what == "damage" else "summon lightning_bolt %d -60 %d" % at[i])
            out[t][what] = hit.split(" ")[0]
        time.sleep(0.4)
        for i, t in enumerate(names):
            out[t][f"after {what}"] = r.cmd(f"execute if entity @e[tag={what}{i}]")
        clear(r)
    r.cmd("fill 0 -60 0 60 -58 100 air")
    return out


TOKEN = re.compile(r"""\s*(?:([{}\[\],:;])|"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|([^\s{}\[\],:;"']+))""")


def snbt(text):
    """NBT as text into dicts, lists and strings (numbers keep their type letter)."""
    toks = [m.group(0).strip() if m.group(1) else (m.group(2) or m.group(3) or m.group(4) or "") + "\0" for m in TOKEN.finditer(text)]
    at = 0

    def value():
        nonlocal at
        t = toks[at]
        at += 1
        if t == "{":
            d = {}
            while toks[at] != "}":
                key = toks[at][:-1]
                at += 1
                while toks[at] != ":":
                    at += 1
                at += 1
                d[key] = value()
                at += toks[at] == ","
            at += 1
            return d
        if t == "[":
            at += 2 * (toks[at + 1 : at + 2] == [";"])
            items = []
            while toks[at] != "]":
                items.append(value())
                at += toks[at] == ","
            at += 1
            return items
        return t[:-1]

    return value()


def flat(v, path=""):
    if isinstance(v, dict) and v:
        return {k: x for key, w in v.items() if path or key not in ("UUID", "Tags", "Motion", "OnGround", "Pos")
                for k, x in flat(w, f"{path}.{key}" if path else key).items()}
    if path == "attributes":
        return {f"@{a['id'].replace('minecraft:', '')}.{k}": json.dumps(w) for a in v for k, w in a.items() if k != "id"}
    return {path: json.dumps(v)}


def rows(answers):
    """One type's answers as {field: every value seen}."""
    if isinstance(answers, dict):
        return {k: {json.dumps(v)} for k, v in answers.items()}
    out = {}
    for said, text in answers:
        fields = flat(snbt(text[text.index("{"):])) if "{" in text else {"data": text}
        for k, v in {**fields, "summon": said}.items():
            out.setdefault(k, set()).add(v)
    return out


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    differ = {}
    for t in sorted(set(a) | set(b)):
        x, y = rows(a.get(t, {})), rows(b.get(t, {}))
        for k in sorted(set(x) | set(y)):
            u, v = x.get(k, set()), y.get(k, set())
            if not u & v:
                differ.setdefault((k, str(sorted(u)[:3]), str(sorted(v)[:3])), []).append(t)
    for (k, u, v), ts in sorted(differ.items(), key=lambda e: -len(e[1])):
        print(f"{k:34} vanilla {u[:90]} | flint {v[:90]}  [{len(ts)}: {' '.join(ts)[:150]}]")
    print(f"{len(a)} types, {len(differ)} differences")


def main():
    if sys.argv[1] == "compare":
        return compare(*sys.argv[2:4])
    r = Rcon(int(sys.argv[3]) if len(sys.argv) > 3 else 25575, sys.argv[4] if len(sys.argv) > 4 else "parity")
    for c in CLEAN:
        r.cmd(c)
    time.sleep(1)
    out = {"data": data, "damage": damage, "lightning": lightning}[sys.argv[1]](r)
    json.dump(out, open(sys.argv[2], "w"), indent=0)


if __name__ == "__main__":
    main()
