#!/usr/bin/env python3
"""What every kind of mob does to a player who stands still: each blow's damage, its push, the effects,
the fire, on every difficulty, bare and in armour, on vanilla and on Flint.

usage: hurt_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD REGISTRIES [scenes=a,b] [mobs=a,b] [runs=N]
       hurt_sweep.py compare VANILLA_JSON FLINT_JSON [HOW_SURE]

Both servers: a flat world, RCON on, offline mode, nobody else online. Sixteen players stand in a cell each,
hit the mob they are shut in with once (so that also the peaceful ones that hit back do) and note what they are
told for fifteen seconds of the game. A scene of 60 kinds takes about 15 seconds.
"""
import collections, json, math, os, re, struct, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from javabot import rvi
from behave_sweep import ENTITY_EVENT, SETUP, SOUND, SOUND_ENTITY, Watcher, wait_ticks
from interact_sweep import save
from mob_sweep import Rcon, types

SET_HEALTH, SET_MOTION, ADD_MOTION, ADD_EFFECT = 107, 104, 2, 136
GROUND, CELL, ROW, TICKS = -60, 9, 4, 300
SKIP = ("player", "ender_dragon", "mannequin", "armor_stand", "giant")
IRON = "head iron_helmet;chest iron_chestplate;legs iron_leggings;feet iron_boots"
SCENES = {
    "easy": ("easy", ""), "normal": ("normal", ""), "hard": ("hard", ""),
    "iron": ("hard", IRON),
    "protected": ("hard", ";".join(f"{p}[enchantments={{protection:4}}]" for p in IRON.split(";"))),
    "thorny": ("hard", "chest diamond_chestplate[enchantments={thorns:3}]"),
    "shield": ("hard", ""),
    "young": ("hard", ""),
}


def lp_vec3(d, j):
    """A 26.x LpVec3: one zero byte, or three 15-bit numbers and a scale."""
    if d[j] == 0:
        return 0.0, 0.0, 0.0
    v = d[j] | d[j + 1] << 8 | struct.unpack(">I", d[j + 2:j + 6])[0] << 16
    scale = v & 3 | (rvi(d, j + 6)[0] << 2 if v & 4 else 0)
    return tuple(((v >> at & 32767) / 32766 * 2 - 1) * scale for at in (3, 18, 33))


def cell(i):
    return (i % ROW - ROW // 2) * CELL + 4, (i // ROW - ROW // 2) * CELL + 4


class Victim(Watcher):
    """A player who stands still and notes what becomes of him."""

    def __init__(self, name, names):
        self.log, self.health, self.on = [], None, False
        super().__init__(name, names)

    def on_packet(self, pid, d):
        if self.state == "play" and self.on:
            if pid == SET_HEALTH:
                h = struct.unpack(">f", d[:4])[0]
                if self.health is not None and h < self.health:
                    self.log.append(("hurt", round(self.health - h, 2)))
                self.health = h
            elif pid == ADD_EFFECT and rvi(d, 0)[0] == self.id:
                e, j = rvi(d, rvi(d, 0)[1])
                amp, j = rvi(d, j)
                self.log.append(("effect", f"{self.names['mob_effect'][e].removeprefix('minecraft:')} {amp} for {rvi(d, j)[0]}"))
            elif pid in (SET_MOTION, ADD_MOTION) and rvi(d, 0)[0] == self.id:
                x, y, z = lp_vec3(d, rvi(d, 0)[1])
                self.log.append(("push", [round(math.hypot(x, z), 1), round(y, 1)]))
            elif pid in (SOUND, SOUND_ENTITY):
                h, j = rvi(d, 0)
                if h:
                    name = self.names["sound_event"][h - 1]
                else:
                    n, j = rvi(d, j)
                    name = d[j:j + n].decode()
                name = name.removeprefix("minecraft:")
                if name.startswith("entity.player.") or name.startswith("item.shield") or name == "enchant.thorns.hit":
                    self.log.append(("sound", name))
        return super().on_packet(pid, d)


class Cells:
    def __init__(self, game, rcon, password, registries):
        reg = json.load(open(registries))
        names = {k: {v["protocol_id"]: n for n, v in reg["minecraft:" + k]["entries"].items()} for k in ("sound_event", "entity_type", "mob_effect")}
        self.r = r = Rcon(rcon, password)
        for c in SETUP + ["tick unfreeze", "time set 18000", "gamerule immediate_respawn true", "tp @e[type=!player] 0 -300 0", "forceload add -32 -32 32 32"]:
            r.cmd(c)
        javabot.setup("127.0.0.1", game, "/tmp/behave", {})
        self.them = [Victim(f"Victim{i}", names) for i in range(ROW * ROW)]
        for y in range(GROUND, GROUND + 6):
            r.cmd(f"fill -32 {y} -32 32 {y} 32 bedrock")
        for i, w in enumerate(self.them):
            while not (w.pos and w.id):
                time.sleep(0.02)
            x, z = cell(i)
            w.at = (x + 0.5, z - 1.5)
            r.cmd(f"fill {x - 3} {GROUND} {z - 3} {x + 3} {GROUND + 4} {z + 3} air")
            for c in ("gamemode survival {}", "attribute {} max_health base set 1024", f"tp {{}} {w.at[0]} {GROUND} {w.at[1]} 0 0", "clear {}"):
                r.cmd(c.format(w.name))
        time.sleep(2)
        r.cmd("tick freeze")

    def empty(self):
        for _ in range(9):
            self.r.cmd("tp @e[type=!player] 0 -300 0")
            self.r.cmd("kill @e[type=!player]")
            wait_ticks(self.r, 25)
            if "failed" in self.r.cmd("execute if entity @e[type=!player]"):
                return

    def run(self, scene, kinds):
        r, (difficulty, worn) = self.r, SCENES[scene]
        them = self.them[: len(kinds)]
        r.cmd(f"difficulty {difficulty}")
        r.cmd("clear @a")
        r.cmd("effect clear @a")
        for p in filter(None, worn.split(";")):
            slot, item = p.split(" ", 1)
            r.cmd(f"item replace entity @a armor.{slot} with {item}")
        if scene == "shield":
            r.cmd("item replace entity @a weapon.mainhand with shield")
        for w in self.them:
            w.move(w.at[0], GROUND, w.at[1])
            if scene == "shield":
                w.use_item(0, 0)
        for e in ("instant_health", "saturation"):
            r.cmd(f"effect give @a {e} 1 20")
        wait_ticks(r, 10)
        r.cmd("effect clear @a")
        young = ",Age:-24000,IsBaby:1b" if scene == "young" else ""
        for i, (w, t) in enumerate(zip(them, kinds)):
            x, z = cell(i)
            r.cmd(f'summon {t} {x + .5} {GROUND} {z + 1.5} {{Tags:["t","t{i}"],PersistenceRequired:1b,equipment:{{}}{young}}}')
            with w.lock:
                w.log, w.health, w.on = [], 1024.0, True
        wait_ticks(r, 2)
        for i, w in enumerate(them):
            r.cmd(f"damage @e[tag=t{i},limit=1] 0.01 player_attack by {w.name}")
        wait_ticks(r, TICKS)
        time.sleep(0.1)
        fire = dict(re.findall(r"(\w+) has the following entity data: (-?\d+)s", r.cmd("execute as @a run data get entity @s Fire")))
        out = []
        for w in them:
            with w.lock:
                w.on, log = False, w.log
            out.append({"log": log, "fire": int(fire.get(w.name, 0)) > 0})
        self.empty()
        if "shield" == scene:
            for w in self.them:
                w.send(41, bytes([6]) + javabot.pos_long(0, 0, 0) + b"\0\0")
        return out

    def end(self):
        for w in self.them:
            w.open = False
        for y in range(GROUND, GROUND + 6):
            self.r.cmd(f"fill -32 {y} -32 32 {y} 32 air")
        for c in ("tick unfreeze", "difficulty easy", "gamerule natural_health_regeneration true", "forceload remove all"):
            self.r.cmd(c)


def run(out, game, rcon, password, registries, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    cells = Cells(game, rcon, password, registries)
    kinds = [t for t, living in types() if living and t not in SKIP]
    if "mobs" in opts:
        kinds = opts["mobs"].split(",")
    for scene in opts["scenes"].split(",") if "scenes" in opts else SCENES:
        started = time.time()
        todo = kinds * int(opts.get("runs", 1))
        for k in range(0, len(todo), ROW * ROW):
            batch = todo[k:k + ROW * ROW]
            for t, row in zip(batch, cells.run(scene, batch)):
                found.setdefault(scene, {}).setdefault(t, []).append(row)
        save(out, found)
        print(f"{scene}: {time.time() - started:.0f} s", flush=True)
    cells.end()


def told(rows):
    """What came how often, and how many blows a run."""
    n = collections.Counter()
    for row in rows:
        for what, v in row["log"]:
            n[f"{what} {v}"] += 1
        n["fire at the end"] += row["fire"]
    return {k: c / len(rows) for k, c in n.items() if c}


def compare(a, b, sure):
    a, b = json.load(open(a)), json.load(open(b))
    odd = []
    for scene in a:
        for t in a[scene]:
            if t not in b.get(scene, {}):
                continue
            x, y = told(a[scene][t]), told(b[scene][t])
            n, m = len(a[scene][t]), len(b[scene][t])
            for k in x.keys() | y.keys():
                p, q = x.get(k, 0), y.get(k, 0)
                z = abs(p - q) / (((p + 0.5 / n) / n + (q + 0.5 / m) / m) ** 0.5)
                if z > sure:
                    odd.append((z, f"{scene} {t}: {k}: {p:.2f} | {q:.2f}"))
    for z, what in sorted(odd, reverse=True):
        print(f"{z:.1f} {what}")
    print(len(odd), "differences")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3], float(sys.argv[4]) if len(sys.argv) > 4 else 3.0)
    else:
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], dict(o.split("=", 1) for o in sys.argv[7:]))
