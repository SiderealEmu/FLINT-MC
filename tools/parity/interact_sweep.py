#!/usr/bin/env python3
"""Every item used on every kind of mob, on vanilla and on Flint: what changes in the mob's saved
data, what is heard and seen, what the player has left.

usage: interact_sweep.py all OUT_JSON GAME_PORT RCON_PORT PASSWORD REGISTRIES_JSON [scene=..] [items=a,b] [mobs=a,b]
       interact_sweep.py one OUT_JSON GAME_PORT RCON_PORT PASSWORD REGISTRIES_JSON pairs=A_JSON,B_JSON [scene=..] [runs=N]
       interact_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, offline mode, nobody online. REGISTRIES_JSON is the report of
vanilla's data generator.

`all` puts one of each kind around a creative player with a long arm, in a frozen game, and has
him use each of the 1,500 items on all of them at once. `one` takes every pair of item and mob
where the two results of `all` show anything, and plays it again with a survival player and a
few of the item, each on a mob of its own, several times over: taming and the like rolls dice.

Scenes: `wild`, `baby`, `owned` (tame, the player's, saddled where it can be), `hurt` (one point
of health), `sneaking` (the player, with tame ones).
"""
import collections, json, os, re, struct, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from behave_sweep import ADD, ENTITY_EVENT, SETUP, SOUND, SOUND_ENTITY, SWING, Watcher, wait_ticks
from javabot import rvi, vi
from loot_sweep import Console
from mob_sweep import flat, snbt, types

ME = "Toucher0"
CLIENT_INFORMATION = 14
OPEN_SCREEN, MOUNT_SCREEN, PASSENGERS, CHAT, ACTION_BAR, OPEN_BOOK, DATA = 61, 43, 110, 125, 90, 60, 102
SCENES = {
    "wild": "",
    "baby": ",Age:-24000,IsBaby:1b",
    "owned": ",Tame:1b,Owner:%s,equipment:{saddle:{id:\"minecraft:saddle\",count:1}},drop_chances:{saddle:2.0f}",
    "hurt": ",Health:1f",
    "sneaking": ",Tame:1b,Owner:%s,equipment:{saddle:{id:\"minecraft:saddle\",count:1}},drop_chances:{saddle:2.0f}",
}
# (The dragon has a fight of its own; the giant takes room for nothing.)
SKIP = ("player", "ender_dragon", "mannequin")
CHOOSY = ("allay", "villager", "wandering_trader")
# What everybody is asked in `one`, whatever `all` found.
ALWAYS = ["air", "stick", "lead", "shears", "bucket", "golden_dandelion", 'name_tag[custom_name="Bob"]']
EXTRA_ITEMS = ['name_tag[custom_name="Bob"]', 'spyglass[custom_name="Bob"]']
CELL, SIDE = 4, 10
GONE = "@e[type=!player]"


def spot(i):
    """The middle of a mob's place, around the player."""
    return ((i % SIDE - SIDE / 2) * CELL + 0.5, (i // SIDE - SIDE / 2) * CELL + 2.5)


class Toucher(Watcher):
    """The player: it hears what goes on and at which mob."""

    def __init__(self, name, names):
        self.log, self.ids, self.turned, self.window = collections.defaultdict(list), {}, threading.Event(), 0
        self.top = 0
        super().__init__(name, names)

    def near(self, x, z):
        return min(range(SIDE * SIDE), key=lambda i: (spot(i)[0] - x) ** 2 + (spot(i)[1] - z) ** 2)

    def on_packet(self, pid, d):
        if self.state != "play" or pid in (12, 46, 51, 74):
            return super().on_packet(pid, d)
        if pid in (SOUND, SOUND_ENTITY):
            h, j = rvi(d, 0)
            if h == 0:
                n, j = rvi(d, j)
                name = d[j:j + n].decode()
                j += n
                if d[j]:
                    j += 4
                j += 1
            else:
                name = self.names["sound_event"][h - 1]
            name = name.removeprefix("minecraft:")
            _, j = rvi(d, j)
            if pid == SOUND_ENTITY:
                e, j = rvi(d, j)
                at = self.ids.get(e, (None,))[0]
            else:
                x, _, z = (v / 8 for v in struct.unpack(">3i", d[j:j + 12]))
                at, j = self.near(x, z), j + 12
            if name != "entity.item_frame.rotate_item":
                self.log[at].append(f"sound {name} {struct.unpack('>f', d[j:j + 4])[0]:.2f}")
        elif pid == ENTITY_EVENT:
            e = struct.unpack(">i", d[:4])[0]
            if e in self.ids:
                self.log[self.ids[e][0]].append(f"event {d[4]}")
        elif pid == ADD:
            e, j = rvi(d, 0)
            t, j = rvi(d, j + 16)
            x, _, z = struct.unpack(">3d", d[j:j + 24])
            self.top = max(self.top, e)
            self.ids[e] = (self.near(x, z), self.names["entity_type"][t].removeprefix("minecraft:"))
            self.log[self.ids[e][0]].append(f"new {self.ids[e][1]}")
        elif pid == PASSENGERS:
            v, j = rvi(d, 0)
            n, j = rvi(d, j)
            who = []
            for _ in range(n):
                e, j = rvi(d, j)
                who.append(e)
            if self.id in who and v in self.ids:
                self.log[self.ids[v][0]].append("mounted")
        elif pid == DATA:
            if self.ids.get(rvi(d, 0)[0], (0, ""))[1] == "item_frame":
                self.turned.set()
        elif pid == OPEN_SCREEN:
            self.window, j = rvi(d, 0)
            m, _ = rvi(d, j)
            self.log[None].append(f"screen {self.names['menu'][m].removeprefix('minecraft:')}")
        elif pid == MOUNT_SCREEN:
            self.window, j = rvi(d, 0)
            self.log[None].append(f"mount screen {rvi(d, j)[0]}")
        elif pid in (CHAT, ACTION_BAR, OPEN_BOOK):
            self.log[None].append({CHAT: "chat", ACTION_BAR: "bar", OPEN_BOOK: "book"}[pid])
        elif pid == SWING:
            self.log[None].append("swing")

    def touch(self, e, sneaking):
        self.send(26, vi(e) + vi(0) + b"\0" + (b"\1" if sneaking else b"\0"))


class Stage:
    def __init__(self, game, rcon, password, registries, scene, only):
        reg = json.load(open(registries))
        names = {k: {v["protocol_id"]: n for n, v in reg["minecraft:" + k]["entries"].items()} for k in ("sound_event", "entity_type", "menu")}
        self.items = [n.removeprefix("minecraft:") for n in reg["minecraft:item"]["entries"] if n != "minecraft:air"] + EXTRA_ITEMS
        self.kinds = [t for t, living in types() if living and t not in SKIP and (not only or t in only)]
        self.r, self.scene = Console(rcon, password), scene
        javabot.setup("127.0.0.1", game, "/tmp/interact", {})
        self.me = Toucher(ME, names)
        while not (self.me.pos and self.me.id):
            time.sleep(0.05)
        # (A client that does not say how far it sees is shown two chunks.)
        self.me.send(CLIENT_INFORMATION, vi(5) + b"en_us" + b"\x08" + vi(0) + b"\1\x7f" + vi(1) + b"\0\1" + vi(0))
        time.sleep(1)  # (Only what stands in chunks it has got is shown to it.)
        said = self.r.cmd(f"data get entity {ME} UUID")
        self.uuid = "[I;" + ",".join(re.findall(r"-?\d+", said[said.index("["):])) + "]"
        for c in SETUP + ["time set midnight", f"attribute {ME} entity_interaction_range base set 64", f"attribute {ME} knockback_resistance base set 1", f"attribute {ME} max_health base set 1024",
                          f"effect give {ME} instant_health 1 20 true", f"effect give {ME} saturation infinite 0 true", "tick freeze", "tick rate 200"]:
            self.r.cmd(c)
        self.home()

    def home(self):
        self.r.cmd(f"tp {ME} 0.5 -60 0.5 0 0")

    def clear(self):
        """Everything goes; what is left of cubes and riders, too."""
        for _ in range(9):
            self.r.cmd(f"tp {GONE} 0 -200 0")
            self.r.cmd(f"kill {GONE}")
            wait_ticks(self.r, 22)
            if "failed" in self.r.cmd(f"execute if entity {GONE}"):
                return
        raise RuntimeError("some do not go away")

    def set(self, kinds):
        """One mob of these kinds each in its place, and the frame whose turning tells that all is done."""
        me, r = self.me, self.r
        me.close()
        r.cmd(f"ride {ME} dismount")
        self.clear()
        self.home()
        with me.lock:
            me.ids.clear()
        self.eid, self.on, self.was, self.waste = {}, kinds, {}, 0
        r.cmd("setblock 0 -58 -1 stone")
        r.cmd('summon item_frame 0 -58 0 {Tags:["frame"],Facing:3b,Item:{id:"minecraft:stone",count:1}}')
        self.put(range(len(kinds)))

    def renew(self, places):
        """New mobs in some places; all that is not on stage goes."""
        me, r = self.me, self.r
        self.waste += len(places)
        if self.waste > 150:
            return self.set(self.on)
        # (Whoever sits on one of them would go down with it.)
        if "is not riding" not in r.cmd(f"ride {ME} dismount"):
            self.home()
        for i in places:
            r.cmd(f"tag @e[tag=t{i}] remove t")
        for c in ("tp", "kill"):
            r.cmd(f"{c} @e[type=!player,tag=!t,tag=!frame]" + " 0 -200 0" * (c == "tp"))
        with me.lock:
            for e in [e for e, (i, _) in me.ids.items() if i in places and e != self.eid["frame"]]:
                del me.ids[e]
        self.put(places)

    def put(self, places):
        me, r = self.me, self.r
        extra = SCENES[self.scene]
        extra = extra % self.uuid if "%" in extra else extra
        # (Those before them may be shown once more: ids only grow.)
        with me.lock:
            last = me.top
        for i in places:
            x, z = spot(i)
            r.cmd(f'summon {self.on[i]} {x} -60 {z} {{Tags:["t","t{i}"],NoAI:1b,PersistenceRequired:1b,OnGround:1b{extra}}}')
        want = {i: self.on[i] for i in places}
        for _ in range(400):
            time.sleep(0.005)
            with me.lock:
                for e, (i, t) in me.ids.items():
                    if t == "item_frame":
                        self.eid["frame"] = e
                    elif want.get(i) == t and e > last:
                        self.eid[i] = e
                        del want[i]
            if not want and "frame" in self.eid:
                break
        else:
            raise RuntimeError(f"not seen: {want}")
        # (What never ticked wears things in silence and has not all its data.)
        clock = lambda: int(re.search(r"\d+", r.cmd("time query gametime"))[0])
        now = clock()
        r.cmd("tick step 2")
        while clock() < now + 2:
            time.sleep(0.002)
        self.was = self.read()
        time.sleep(0.02)  # (their own data has come by then)
        with me.lock:
            me.log.clear()

    def read(self):
        out = {}
        for text in self.r.cmd("execute as @e[tag=t] run data get entity @s").split("has the following entity data: ")[1:]:
            text = text[:text.rindex("}") + 1]
            out[int(re.search(r'"t(\d+)"', text)[1])] = text
        return out

    def changes(self):
        """{place: what is different and what was heard there}."""
        now, out = self.read(), {}
        with self.me.lock:
            # (Being seated is told more than once; whatever is ridden ticks and may say something.)
            log = {k: sorted([m for m in v if m != "mounted" and ".ambient" not in m] + ["mounted"] * ("mounted" in v)) for k, v in self.me.log.items()}
            self.me.log.clear()
        for i in range(len(self.on)):
            a, b = self.was.get(i), now.get(i)
            row = {}
            if a != b:
                u, v = (flat(snbt(t)) if t else {"gone": 1} for t in (a, b))
                row = {k: [self.plain(u.get(k)), self.plain(v.get(k))] for k in sorted(set(u) | set(v)) if u.get(k) != v.get(k)}
            if log.get(i):
                row["log"] = log[i]
            if row:
                out[i] = row
        return out, log.get(None, [])

    def plain(self, v):
        """Without the ids of others, which are random."""
        if isinstance(v, str) and re.fullmatch(r'\["-?\d+", "-?\d+", "-?\d+", "-?\d+"\]', v):
            return "me" if "[I;" + ",".join(re.findall(r"-?\d+", v)) + "]" == self.uuid else "someone"
        return v

    def use(self, who):
        """The player uses what he holds on these; back when the server has done it all."""
        me = self.me
        me.turned.clear()
        for i in who:
            me.touch(self.eid[i], self.scene == "sneaking")
        for _ in range(5):
            me.touch(self.eid["frame"], False)
            if me.turned.wait(1):
                return
            print("asked again", me.pos, flush=True)
        raise RuntimeError("no answer")

    def end(self):
        self.clear()
        for c in ["tick unfreeze", "tick rate 20", "gamemode creative @a"]:
            self.r.cmd(c)
        self.me.open = False
        self.me.sock.close()
        while ME in self.r.cmd("list"):
            time.sleep(0.05)


def save(out, found):
    # (In one go: a comparison may read it any time.)
    json.dump(found, open(out + ".new", "w"))
    os.replace(out + ".new", out)


def all_items(out, stage, items):
    found = json.load(open(out)) if os.path.exists(out) else {}
    rows, started = found.setdefault(stage.scene, {}), time.time()
    r = stage.r
    r.cmd(f"gamemode creative {ME}")
    # (These take whatever it is and want a player to themselves: see `one`.)
    stage.kinds = [t for t in stage.kinds if t not in CHOOSY]
    stage.set(stage.kinds)
    for n, item in enumerate(items or ["air"] + stage.items):
        if item in rows:
            continue
        r.cmd(f"item replace entity {ME} weapon.mainhand with {item}")
        stage.use(range(len(stage.kinds)))
        got, _ = stage.changes()
        rows[item] = {stage.kinds[i]: row for i, row in got.items()}
        if stage.me.window:
            stage.me.close()
        if any("mounted" in row.get("log", []) for row in got.values()):
            r.cmd(f"ride {ME} dismount")
            stage.home()
        changed = [i for i, row in got.items() if set(row) != {"log"} or any(l.startswith("new") for l in row["log"])]
        if changed:
            stage.renew(changed)
        if n % 50 == 0:
            save(out, found)
            print(f"{stage.scene} {n}: {time.time() - started:.0f} s", flush=True)
    save(out, found)


def inventory(r):
    said = r.cmd(f"data get entity {ME} Inventory")
    left = snbt(said[said.index("["):]) if "[" in said else []
    return sorted(f"{i['count']} {i['id'].removeprefix('minecraft:')}" + (" " + json.dumps(i["components"], sort_keys=True) if "components" in i else "") for i in left)


def pairs_of(files, scene):
    """Where either server's sweep shows something; where many items do the same, two of them."""
    out = set()
    for f in files:
        alike = collections.Counter()
        for item, rows in json.load(open(f)).get(scene, {}).items():
            for t, row in rows.items():
                kind = t, re.sub(r"\d+", "0", json.dumps(row, sort_keys=True).replace(item, "ITEM"))
                alike[kind] += 1
                if alike[kind] <= 2:
                    out.add((item, t))
    return sorted(out)


def one_by_one(out, stage, files, runs):
    found = json.load(open(out)) if os.path.exists(out) else {}
    rows, started = found.setdefault(stage.scene, {}), time.time()
    r = stage.r
    r.cmd(f"gamemode survival {ME}")
    todo = pairs_of(files, stage.scene)
    todo = sorted(set(todo) | {(i, t) for i in ALWAYS for t in stage.kinds})
    todo = [p for p in todo if p[1] in stage.kinds]
    print(len(todo), "pairs", flush=True)
    for n in range(runs):
        left = [p for p in todo if len(rows.get(" on ".join(p), [])) <= n]
        while left:
            batch, left = left[:SIDE * SIDE - 1], left[SIDE * SIDE - 1:]
            stage.set([t for _, t in batch])
            said = []
            for i, (item, _) in enumerate(batch):
                # (Near enough to hear it.)
                r.cmd(f"tp {ME} {spot(i)[0] + 2} -60 {spot(i)[1] + 2} 0 0")
                r.cmd(f"clear {ME}")
                r.cmd(f"item replace entity {ME} weapon.mainhand with {item} 5")
                stage.use([i])
                time.sleep(0.015)  # (what is told at the end of the tick)
                with stage.me.lock:
                    said.append(sorted(stage.me.log.pop(None, [])))
                said[-1] += inventory(r)
                if stage.me.window:
                    stage.me.close()
                if any(s == "mounted" for s in stage.me.log.get(i, [])):
                    r.cmd(f"ride {ME} dismount")
                    stage.home()
            got, _ = stage.changes()
            for i, p in enumerate(batch):
                rows.setdefault(" on ".join(p), []).append({**got.get(i, {}), "player": said[i]})
            save(out, found)
        print(f"{stage.scene} {n + 1}: {time.time() - started:.0f} s", flush=True)


def differences(x, y):
    """The fields in which two rows of `all` differ."""
    return {k: (x.get(k), y.get(k)) for k in sorted(set(x) | set(y)) if x.get(k) != y.get(k)}


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    groups = collections.defaultdict(list)
    for scene in a:
        for what in a[scene]:
            if what not in b.get(scene, {}):
                continue
            x, y = a[scene][what], b[scene][what]
            if isinstance(x, list):
                # Several runs: what one server never does.
                for k in sorted({k for r in x + y for k in r}):
                    u, v = ({json.dumps(r.get(k)) for r in rs} for rs in (x, y))
                    if not u & v:
                        groups[(scene, k, *(" / ".join(sorted(s)[:3]) for s in (u, v)))].append(what)
                continue
            for t in sorted(set(x) | set(y)):
                for k, (u, v) in differences(x.get(t, {}), y.get(t, {})).items():
                    groups[(scene, k, json.dumps(u), json.dumps(v))].append(f"{what} on {t}")
    for (scene, k, u, v), where in sorted(groups.items(), key=lambda g: -len(g[1])):
        print(f"{scene} {k}: vanilla {u[:140]} | flint {v[:140]}  [{len(where)}: {', '.join(where)[:200]}]")
    print(len(groups), "differences")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        opts = dict(o.split("=", 1) for o in sys.argv[7:])
        for s in opts["scene"].split(",") if "scene" in opts else SCENES:
            stage = Stage(int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], s, opts["mobs"].split(",") if "mobs" in opts else None)
            if sys.argv[1] == "all":
                all_items(sys.argv[2], stage, opts["items"].split(",") if "items" in opts else None)
            else:
                one_by_one(sys.argv[2], stage, opts["pairs"].split(","), int(opts.get("runs", 6)))
            stage.end()
