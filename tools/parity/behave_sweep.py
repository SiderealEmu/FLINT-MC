#!/usr/bin/env python3
"""What every mob does in its first minutes, measured many times over on vanilla and on Flint:
how far and how high it walks, what it is heard and seen doing, how much it hurts a player and
what it leaves of two other animals. Mobs roll dice, so the numbers are compared as averages:
a difference counts when it is much larger than the scatter from run to run.

usage: behave_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD REGISTRIES_JSON [scene=..] [runs=N] [mobs=a,b] [lanes=N]
       behave_sweep.py compare VANILLA_JSON FLINT_JSON [sigma]

Both servers: a flat world, RCON on, offline mode, nobody online. REGISTRIES_JSON is the
report of vanilla's data generator (names the sounds and entity events).

Scenes: `alone` (four of a kind on an empty plain, a creative player watching), `fight` (one
mob eight blocks from a survival player who does not move), `night` (alone, at midnight),
`hurt` (four of a kind are hurt a little three times, then killed: their voices).
"""
import collections, json, math, os, re, struct, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from javabot import rvi
from mob_sweep import Rcon, types

SOUND, SOUND_ENTITY, ENTITY_EVENT, SWING, ADD, PARTICLES = 120, 119, 35, 124, 1, 49
SETUP = ["gamerule spawn_mobs false", "gamerule mob_griefing false", "gamerule mob_drops false", "gamerule advance_time false",
         "gamerule advance_weather false", "gamerule spawn_patrols false", "gamerule spawn_wandering_traders false", "gamerule spawn_phantoms false",
         "gamerule natural_health_regeneration false", "gamerule random_tick_speed 0", "gamerule respawn_radius 0", "weather clear", "difficulty normal"]
SCENES = {"alone": (600, "noon"), "night": (600, "midnight"), "fight": (400, "midnight"), "hurt": (160, "midnight")}


class Watcher(javabot.Client):
    """A client that only counts what it is told, in a thread of its own."""

    def __init__(self, name, sounds):
        super().__init__(name, "/tmp/behave")
        self.names, self.seen, self.lock, self.open = sounds, collections.Counter(), threading.Lock(), True
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self):
        while self.open:
            try:
                got = self.sock.recv(1 << 18)
            except TimeoutError:
                continue
            except OSError:
                return
            if not got:
                return
            self.buf += got
            frames, at = [], 0
            while True:
                try:
                    n, i = rvi(self.buf, at)
                except IndexError:
                    break
                if len(self.buf) - i < n:
                    break
                frames.append(self.buf[i:i + n])
                at = i + n
            self.buf = self.buf[at:]
            for f in frames:
                if self.comp >= 0:
                    n, j = rvi(f, 0)
                    f = javabot.zlib.decompress(f[j:]) if n else f[j:]
                pid, j = rvi(f, 0)
                with self.lock:
                    self.on_packet(pid, f[j:])

    def on_packet(self, pid, d):
        if self.state != "play":
            return super().on_packet(pid, d)
        if pid in (46, 51, 74, 12):
            return super().on_packet(pid, d)
        if pid in (SOUND, SOUND_ENTITY):
            h, j = rvi(d, 0)
            if h == 0:
                n, j = rvi(d, j)
                name = d[j:j + n].decode()
            else:
                name = self.names["sound_event"][h - 1]
            self.seen["sound " + name.removeprefix("minecraft:")] += 1
        elif pid == ENTITY_EVENT and struct.unpack(">i", d[:4])[0] != self.id:
            self.seen[f"event {d[4]}"] += 1
        elif pid == SWING:
            self.seen["swing"] += 1
        elif pid == ADD:
            _, j = rvi(d, 0)
            t, _ = rvi(d, j + 16)
            self.seen["new " + self.names["entity_type"][t].removeprefix("minecraft:")] += 1


def wait_ticks(r, n):
    """Run n ticks at full speed in a frozen game (and the one more that such a sprint takes)."""
    r.cmd(f"tick sprint {n}")
    while "frozen" not in r.cmd("tick query"):
        time.sleep(0.004)


def floats(text):
    return [float(v) for v in re.findall(r"(-?\d+(?:\.\d+)?(?:E-?\d+)?)[dfb]?(?=[,\]]|$)", text.split("data: ")[-1])]


def run(out, game, rcon, password, registries, scenes, runs, only, lanes):
    reg = json.load(open(registries))
    names = {k: {v["protocol_id"]: n for n, v in reg["minecraft:" + k]["entries"].items()} for k in ("sound_event", "entity_type")}
    r = Rcon(rcon, password)
    for c in SETUP + ["tick unfreeze"]:
        r.cmd(c)
    javabot.setup("127.0.0.1", game, "/tmp/behave", {})
    # Every lane is a watcher of its own, too far from the others for any mob to notice.
    watchers = [Watcher(f"Watcher{i}", names) for i in range(lanes)]
    for i, w in enumerate(watchers):
        while not (w.pos and w.id):
            time.sleep(0.05)
        w.at = 256 * i
        for c in ["effect give {} minecraft:night_vision infinite 0 true", "attribute {} minecraft:max_health base set 1024", "tp {} %d.5 -60 0.5 0 0" % w.at,
                  "attribute {} minecraft:knockback_resistance base set 1", "attribute {} minecraft:explosion_knockback_resistance base set 1"]:
            r.cmd(c.format(w.name))
    time.sleep(3)
    r.cmd("tick freeze")
    found = json.load(open(out)) if os.path.exists(out) else {}
    started = time.time()
    for scene in scenes:
        rows = found.setdefault(scene, {})
        r.cmd(f"time set {SCENES[scene][1]}")
        for w in watchers:
            r.cmd(f"gamemode {'survival' if scene == 'fight' else 'creative'} {w.name}")
        kinds = [t for t, living in types() if living and (not only or t in only) and t not in ("player", "armor_stand", "mannequin")]
        todo = [t for n in range(runs) for t in kinds if len(rows.get(t, [])) <= n]
        while todo:
            batch, todo = todo[:lanes], todo[lanes:]
            for t, row in zip(batch, once(r, watchers, batch, scene)):
                rows.setdefault(t, []).append(row)
            json.dump(found, open(out, "w"))
    for w in watchers:
        w.open = False
    r.cmd("tick unfreeze")
    print(f"{time.time() - started:.0f} s")


def ask_all(r, who, path):
    """{name: numbers}: one command for all, since vanilla answers one RCON command at a time."""
    said = r.cmd(f"execute as {who} run data get entity @s {path}")
    return {name: floats(v) for name, v in re.findall(r"(\w+) has the following entity data: (\[[^]]*\]|[-\d.E]+f?)", said)}


def once(r, watchers, batch, scene):
    """One batch: a kind of mob for each watcher."""
    lanes = list(zip(watchers, batch))
    spots = [(8.5, 0.5)] if scene == "fight" else [(6.5, 6.5), (-5.5, 6.5), (6.5, -5.5), (-5.5, -5.5)]
    step = 40
    for _ in range(3):
        r.cmd("kill @e[type=!player]")
    r.cmd("execute as @a at @s run fill ~-20 -60 -20 ~20 -56 20 air")
    r.cmd("effect give @a minecraft:instant_health 1 20 true")
    wait_ticks(r, 22)  # the dead fall over for a second
    time.sleep(0.05)
    for n, (w, t) in enumerate(lanes):
        with w.lock:
            w.seen.clear()
        w.row = collections.Counter()
        for i, (x, z) in enumerate(spots):
            r.cmd(f'summon {t} {w.at + x} -60 {z} {{Tags:["m"],PersistenceRequired:1b,CustomName:"m{n}_{i}"}}')
    was, health = ask_all(r, "@e[tag=m]", "Pos"), ask_all(r, "@a", "Health")
    for n in range(SCENES[scene][0] // step):
        if scene == "hurt":
            r.cmd(f"execute as @e[tag=m] run damage @s {0.5 if n < 3 else 5000} minecraft:generic")
        wait_ticks(r, step)
        now = ask_all(r, "@e[tag=m]", "Pos")
        for name, p in now.items():
            w = watchers[int(name[1:].split("_")[0])]
            if name in was:
                gone = math.dist(p, was[name])
                w.row["way"] += gone
                w.row["rests"] += gone < 0.05
                w.row["up"] += p[1] > -59.9
            w.row["there"] += 1
            if scene == "fight":
                w.row["near"] += math.dist(p, (w.at + 0.5, -60, 0.5)) < 4
        was = now
    left = ask_all(r, "@a", "Health")
    time.sleep(0.05)
    out = []
    for w, _ in lanes:
        if scene == "fight":
            w.row["harm"] = health[w.name][0] - left[w.name][0]
        said = r.cmd(f"execute positioned {w.at} -60 0 if entity @e[type=!player,tag=!m,distance=..100]")
        w.row["others"] = int((re.findall(r"(?i)count: (\d+)", said) or ["0"])[0])
        with w.lock:
            w.row.update(w.seen)
        out.append(dict(w.row))
    return out


def compare(a, b, sigma):
    a, b = json.load(open(a)), json.load(open(b))
    n = 0
    for scene in a:
        for t in a[scene]:
            x, y = a[scene][t], b.get(scene, {}).get(t, [])
            if not y:
                continue
            for k in sorted({k for row in x + y for k in row}):
                u, v = [row.get(k, 0) for row in x], [row.get(k, 0) for row in y]
                mu, mv = sum(u) / len(u), sum(v) / len(v)
                var = lambda s, m: sum((e - m) ** 2 for e in s) / max(len(s) - 1, 1)
                # Counts scatter at least like dice do; one event more or less is nothing.
                err = math.sqrt(max(var(u, mu), mu / 2) / len(u) + max(var(v, mv), mv / 2) / len(v) + 0.25 / len(u))
                if abs(mu - mv) > sigma * err and abs(mu - mv) > 0.15 * max(mu, mv):
                    n += 1
                    print(f"{scene:6} {t:20} {k:44} vanilla {mu:9.2f}  flint {mv:9.2f}  {(mv - mu) / err:+6.1f}")
    print(n, "differences")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3], float(sys.argv[4]) if len(sys.argv) > 4 else 4)
    else:
        opts = dict(o.split("=") for o in sys.argv[7:])
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], opts.get("scene", "alone,night,fight,hurt").split(","), int(opts.get("runs", 6)),
            opts["mobs"].split(",") if "mobs" in opts else None, int(opts.get("lanes", 8)))
