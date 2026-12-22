#!/usr/bin/env python3
"""What goes on in the heads of mobs, on vanilla and on Flint: which goals each kind has and how often each one
starts and runs, and for those with brains which activities, tasks and memories they have and for how long. Both
servers tell it to an operator's client that asks (the "debug subscriptions" of clients with debug renderers).

usage: mind_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD REGISTRIES [runs=N] [ticks=N] [time=N] [beside=a,b] [mobs=a,b] [data=SNBT]
       mind_sweep.py compare VANILLA_JSON FLINT_JSON [HOW_SURE]
       mind_sweep.py lists VANILLA_JSON FLINT_JSON        (the goals of each kind, where they differ)

REGISTRIES is the registries.json of vanilla's data generator. Servers and rooms are those of beside_sweep.py
(`beside`: what stands in the rooms, one after another; nothing unless told). A run of all kinds, one or two of
each for half a minute, takes about 25 seconds. To compare, take ten runs or more.
"""
import collections, json, os, re, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
from javabot import rvi, vi
from beside_sweep import APART, ROOMS, Garden, Sitter, room
from interact_sweep import save
from mob_sweep import types
from place_sweep import GROUND, SKIP

ADD_ENTITY, DEBUG_VALUE, ASK, BRAINS, GOALS = 1, 29, 23, 2, 4
# Flint's names for goals and tasks are its own; these it has in common with vanilla by another name.
SAME = {
    "BallUp": "ArmadilloBallUp", "CountDown": "CountDownCooldownTicks", "SlideSink": "SlideToTargetSink",
    "Transport": "TransportItemsBetweenContainers", "LongJumpToPreferredBlock": "LongJump", "LongJumpToRandomPos": "LongJump",
}


def text(d, j):
    n, j = rvi(d, j)
    return d[j:j + n].decode("utf-8", "replace"), j + n


def texts(d, j):
    n, j = rvi(d, j)
    out = []
    for _ in range(n):
        s, j = text(d, j)
        out.append(s)
    return out, j


class Listener(Sitter):
    """A sitter who hears what mobs are up to. Several see the same mob: one of them tells of it."""

    minds = None  # (the running Minds)

    def on_packet(self, pid, d):
        if self.minds and self.state == "play" and pid in (ADD_ENTITY, DEBUG_VALUE):
            with self.minds.lock:
                return self.minds.hear(self.name, pid, d)
        super().on_packet(pid, d)


class Minds:
    """What each mob has now, how long it has had it and how often it got it."""

    def __init__(self, names):
        self.names, self.kind, self.tick, self.lock = names, {}, 0, threading.Lock()
        self.forget()

    def forget(self):
        self.now, self.held, self.got, self.goals, self.teller = {}, collections.Counter(), collections.Counter(), {}, {}

    def hear(self, who, pid, d):
        e, j = rvi(d, 0)
        if pid == ADD_ENTITY:
            self.kind[e] = self.names[rvi(d, j + 16)[0]]
            return
        what, j = rvi(d, j)
        # (They are not told at the same moment: with two of them a mob would seem to go back and forth.)
        if not d[j] or what not in (BRAINS, GOALS) or self.teller.setdefault(e, who) != who:
            return
        has = (self.read_goals if what == GOALS else self.read_brain)(e, d, j + 1)
        since, had = self.now.get((e, what), (self.tick, set()))
        if has != had or (e, what) not in self.now:
            for x in had:
                self.held[e, x] += self.tick - since
            for x in has - had:
                self.got[e, x] += 1
            self.now[e, what] = (self.tick, has)

    def read_goals(self, e, d, j):
        n, j = rvi(d, j)
        all_, runs, seen = [], set(), collections.Counter()
        for _ in range(n):
            priority, j = rvi(d, j)
            running = d[j]
            name, j = text(d, j + 1)
            seen[priority, name] += 1
            all_.append([priority, name])
            if running:
                runs.add(f"goal {priority} {name} {seen[priority, name]}")
        self.goals[e] = all_
        return runs

    def read_brain(self, e, d, j):
        _, j = text(d, j)  # name, profession, experience, health
        _, j = text(d, j)
        _, j = text(d, j + 12)  # inventory, whether it wants a golem, anger
        activities, j = texts(d, j + 5)
        tasks, j = texts(d, j)
        memories, j = texts(d, j)
        has = {f"activity {a}" for a in activities}
        for t in tasks:
            for name in re.findall(r"[A-Za-z]\w+", re.sub(r"@[0-9a-f]+", "", t)):
                has.add(f"task {SAME.get(name, name)}")
        return has | {"memory " + m.partition(": ")[0] for m in memories if not m.endswith(": -")}

    def rows(self, ticks):
        """[(kind, its goals, {what: (share of the time, how often it began)})]"""
        for (e, _), (since, has) in self.now.items():
            for x in has:
                self.held[e, x] += ticks - since
        of = {e: {} for e, _ in self.now}
        for (e, x), n in self.got.items():
            of[e][x] = (self.held[e, x] / ticks, n)
        return [(self.kind.get(e, "?"), self.goals.get(e, []), what) for e, what in of.items()]


def run(out, game, port, password, registries, opts):
    entries = json.load(open(registries))["minecraft:entity_type"]["entries"]
    minds = Minds({v["protocol_id"]: k[len("minecraft:"):] for k, v in entries.items()})
    found = json.load(open(out)) if os.path.exists(out) else {}
    kinds = opts["mobs"].split(",") if "mobs" in opts else [t for t, living in types() if living and t not in SKIP and t not in APART]
    ticks, half = int(opts.get("ticks", 600)), ROOMS // 2
    garden, started = Garden(game, port, password, opts, Listener), time.time()
    r = garden.r
    for w in garden.sitters:
        r.cmd(f"op {w.name}")
        w.send(ASK, vi(2) + vi(BRAINS) + vi(GOALS))
    # (One listener is enough, but none sees all rooms on every server.)
    for w in garden.sitters:
        w.minds = minds
    for n in range(int(opts.get("runs", 1))):
        for thing in opts.get("beside", "nothing").split(","):
            garden.build([thing] * ROOMS)
            for k in range(0, len(kinds), half):
                some = kinds[k:k + half]
                garden.empty()
                minds.tick = 0
                minds.forget()
                for i in range(ROOMS):
                    x, z = room(i)
                    t = some[i % len(some)]
                    r.cmd(f'summon {t} {x + 2.5} {GROUND} {z + 2.5} {{Tags:["t","r{i}"],PersistenceRequired:1b{garden.extra}}}')
                for tick in range(ticks):
                    minds.tick = tick
                    garden.step(1)
                time.sleep(0.3)
                for kind, goals, what in minds.rows(ticks):
                    o = found.setdefault(kind, {"goals": [], "mobs": []})
                    if goals not in o["goals"]:
                        o["goals"].append(goals)
                    o["mobs"].append(what)
            print(f"run {n + 1}, beside {thing}: {time.time() - started:.0f} s", flush=True)
        save(out, found)
    for w in garden.sitters:
        r.cmd(f"deop {w.name}")
    garden.leave()


def pairs(a, b):
    """Vanilla's goals and Flint's side by side: by priority, then in the order they were added."""
    a, b = (sorted((p, i, n) for i, (p, n) in enumerate(g)) for g in (a, b))
    return list(zip(a, b)) if [x[0] for x in a] == [x[0] for x in b] else None


def lists(a, b):
    a, b, odd = json.load(open(a)), json.load(open(b)), 0
    for t in sorted(a):
        if t in b and pairs(a[t]["goals"][-1], b[t]["goals"][-1]) is None:
            odd += 1
            for who, o in (("vanilla", a), ("Flint", b)):
                print(f"{t} on {who}:", ", ".join(f"{p} {n}" for p, n in sorted(o[t]["goals"][-1])))
    print(odd, "kinds with other goals")


def by_place(mobs, goals):
    """Running goals named by their place among all goals of the kind, which both servers share."""
    order, seen, place = sorted((p, i, n) for i, (p, n) in enumerate(goals)), collections.Counter(), {}
    nth = {}
    for i, (p, n) in enumerate(goals):
        seen[p, n] += 1
        nth[i] = seen[p, n]
    for k, (p, i, n) in enumerate(order):
        place[f"goal {p} {n} {nth[i]}"] = f"goal {k}"
    return [{place.get(x, x): v for x, v in m.items()} for m in mobs], {f"goal {k}": f"{p} {n}" for k, (p, _, n) in enumerate(order)}


def compare(a, b, sure):
    a, b, odd = json.load(open(a)), json.load(open(b)), []
    for t in sorted(a):
        if t not in b:
            continue
        x, y = a[t], b[t]
        (mx, names), (my, _) = (by_place(o["mobs"], o["goals"][-1]) for o in (x, y))
        same = pairs(x["goals"][-1], y["goals"][-1]) is not None
        for k in sorted({k for m in mx + my for k in m if same or not k.startswith("goal")}):
            if (t, k) == ("armadillo", "task MoveToTargetSink"):
                continue  # one without a name of its own on vanilla
            for j, what in enumerate(("share of the time", "starts")):
                sums = []
                for ms in (mx, my):
                    v = [m.get(k, (0, 0))[j] for m in ms]
                    mean = sum(v) / len(v)
                    sums.append((mean, (sum((c - mean) ** 2 for c in v) / max(1, len(v) - 1) + 1e-4) / len(v)))
                (p, u), (q, w) = sums
                z = abs(p - q) / (u + w) ** 0.5
                if z > sure:
                    odd.append((z, f"{t}: {names.get(k, k)}, {what}: {p:.3f} | {q:.3f}  ({len(mx)}, {len(my)} mobs)"))
    for z, what in sorted(odd, reverse=True):
        print(f"{z:.1f} {what}")
    print(len(odd), "differences")


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], dict(a.split("=", 1) for a in sys.argv[7:]))
    elif sys.argv[1] == "lists":
        lists(*sys.argv[2:4])
    else:
        compare(sys.argv[2], sys.argv[3], float(sys.argv[4]) if len(sys.argv) > 4 else 3.5)
