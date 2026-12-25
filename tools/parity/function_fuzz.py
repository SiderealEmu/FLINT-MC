#!/usr/bin/env python3
"""Random functions of a data pack on vanilla and on Flint: does everything happen in the same order?

    function_fuzz.py <vanilla rcon> <flint rcon> <vanilla world folder> <flint world folder>
                     [-n BATCHES] [-s SEED] [-r ROOTS] [-v]

Both servers: flat worlds, RCON (password "parity"), pause-when-empty 0; nobody has to be online.

Each batch writes a pack of random functions that call each other in every way there is (function,
macros with arguments from everywhere, tags, `execute if function`, stores, forks over several
entities, return in all its forms, schedules), with low limits for forks and for the length of a
chain now and then. Every step leaves its name in a storage, so the list there tells in which order
things were done. In half of the functions most lines begin like the one before. Then functions are
started from the console in many ways, and the answer, the list, the scores and what was stored have
to be the same. A difference is made small by taking away lines as long as it stays.
(`schedule function` gives back the time at which it will run, and the two worlds are not equally old: a difference
in a number that came from there is none.)
"""

import argparse
import json
import os
import random
import re
import shutil
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from command_fuzz import Rcon

COUNT = 14  # functions in a pack
TAGS = 4
NAMES = ["x", "y", "z"]
ARGS = '{a:1,b:"y",c:2.5d,d:5b,e:{a:2,b:"z"},f:[1,2],g:3000000000L,h:0.1f,i:1.0E12d,n:"3",u:"a b"}'
START = """execute if score #budget s matches ..0 run return fail
scoreboard players remove #budget s 1
data modify storage ff:log l append value "b%d"
"""


class Maker:
    def __init__(self, r, later):
        self.r, self.later = r, later
        self.fn = ""
        self.line = 0
        self.alike, self.parts = False, []

    def pick(self, *weighted):
        return self.r.choices([w[1] for w in weighted], [w[0] for w in weighted])[0]()

    def score(self):
        r = self.r
        return r.choice(["#x", "#y", "#z", "#x", "#y", "#z", "@s", "@e[tag=mm,limit=1,sort=nearest]"]) + " s"

    def one(self):
        return "ff:b%d" % self.r.randrange(COUNT)

    def called(self):
        r = self.r
        if r.random() < 0.03:
            return r.choice(["ff:nothing", "#ff:nothing", "ff:b99"])
        return "#ff:t%d" % r.randrange(TAGS) if r.random() < 0.15 else self.one()

    def compound(self):
        r = self.r
        values = ["1", "2", '"y"', '"x"', "0.5d", "7b", "-3", '"3"', "1.0f", "[1]", "{a:1}", "12345678901L", "1e-7d", "0.30000001f", "-0.25d", "1.0E20d", "123456.789d", "-0.0d", "1.2345678901234567e20d", "0.30000000000000004d", "-1e-20d", '""', '"#z"']
        keys = r.sample(["a", "b", "c", "n"], r.randint(0, 4))
        return "{%s}" % ",".join("%s:%s" % (k, r.choice(values)) for k in keys)

    def arguments(self):
        r = self.r
        return self.pick(
            (6, lambda: ""),
            (4, lambda: " " + self.compound()),
            (8, lambda: " with storage ff:args"),
            (1, lambda: " with storage ff:args " + r.choice(["e", "f[0]", "none", "a"])),
            (1, lambda: " with entity @s" + r.choice(["", " data"])),
            (1, lambda: " with entity @e[tag=mm,limit=1,sort=nearest] data"),
        )

    def function(self):
        if self.r.random() < 0.02:
            return "debug function " + self.called()
        return "function " + self.called() + self.arguments()

    def number(self):
        r = self.r
        return r.choice(["0", "1", "2", "-1", "7", "100", "2147483647", "-2147483648"])

    def range(self):
        return self.r.choice(["0", "1", "..0", "1..", "..5", "2..7", "-3..3", "5.."])

    def result(self):
        r = self.r
        kind = r.choice(["result", "result", "success"])
        return "store %s %s" % (kind, r.choice([
            "score " + self.score(), "score " + self.score(),
            "storage ff:log r.%s %s %s" % (r.choice("pq"), r.choice(["int", "byte", "double", "float", "short", "long"]), r.choice(["1", "0.5", "-2", "100"])),
            "entity @s data.v int 1",
        ]))

    def condition(self, last=False):
        r = self.r
        return r.choice(["if ", "if ", "unless "]) + self.pick(
            (5, lambda: "score %s matches %s" % (self.score(), self.range())),
            (3, lambda: "score %s %s %s" % (self.score(), r.choice(["<", "<=", "=", ">", ">="]), self.score())),
            (0.1 if last else 5, lambda: "function " + self.called()),
            (2, lambda: "data storage ff:log r.%s" % r.choice("pqw")),
            (2, lambda: "entity @e[tag=%s]" % r.choice(["mm", "t1", "t3", "none"])),
            (1, lambda: "entity @s[tag=%s]" % r.choice(["mm", "t2"])),
        )

    def modifier(self):
        r = self.r
        return self.pick(
            (4, lambda: "as @e[tag=mm,sort=%s%s]" % (r.choice(["nearest", "furthest"]), r.choice(["", ",limit=2", ",limit=3"]))),
            (2, lambda: "as @e[tag=t%d]" % r.randint(1, 6)),
            (1, lambda: "as @e[tag=mm,scores={s=%s},sort=nearest]" % self.range()),
            (1, lambda: r.choice(["at @s", "positioned ~1 ~ ~", "in the_nether", "as @s", "summon marker"][:4])),
            (5, self.condition),
            (4, self.result),
        )

    def execute(self, depth):
        r = self.r
        parts = [self.modifier() for _ in range(r.choice([1, 1, 1, 2, 2, 3]))]
        if self.alike and depth == 0:
            # It begins like the one before it (Flint works that out only once).
            parts = self.parts[:r.randint(0, 3)] + parts[: r.randint(0 if self.parts else 1, 2)] or parts
            self.parts = parts
        if r.random() < 0.08:
            # (Without `run` a condition has to be the last.)
            return "execute " + " ".join(parts + [self.condition(True)])
        return "execute %s run %s" % (" ".join(parts), self.command(depth + 1))

    def log(self):
        r = self.r
        if r.random() < 0.2:
            return "data modify storage ff:log l append from entity @s data.n"
        return 'data modify storage ff:log l append value "%s.%d"' % (self.fn, self.line)

    def leave(self, depth):
        r = self.r
        return self.pick(
            (4, lambda: "return " + r.choice(["0", "1", "3", "-5", "2147483647"])),
            (2, lambda: "return fail"),
            (6, lambda: "return run " + self.command(depth + 1)),
        )

    def scores(self):
        r = self.r
        return self.pick(
            (4, lambda: "scoreboard players %s %s %s" % (r.choice(["add", "remove", "set"]), self.score(), r.choice(["1", "2", "5"]))),
            (2, lambda: "scoreboard players operation %s %s %s" % (self.score(), r.choice(["+=", "-=", "=", "*=", "%=", "/=", "<", ">", "><"]), self.score())),
            (1, lambda: "scoreboard players get " + self.score()),
            (1, lambda: "scoreboard players reset " + self.score()),
        )

    def schedule(self):
        r = self.r
        return r.choice([
            "schedule function %s %dt%s" % (self.called(), r.randint(1, 3), r.choice(["", " append", " replace"])),
            "schedule function %s %dt append" % (self.called(), r.randint(1, 3)),
            "schedule clear " + self.called(),
        ])

    def command(self, depth=0):
        r = self.r
        if depth > 3:
            return self.log()
        return self.pick(
            (8, self.log),
            (6, self.function),
            (6, lambda: self.execute(depth)),
            (3, lambda: self.leave(depth)),
            (4, self.scores),
            (1, lambda: "data modify storage ff:args %s set value %s" % (r.choice("abcn"), r.choice(["1", '"x"', "2.0d", '"3"']))),
            (1, lambda: "data get storage ff:log r.%s" % r.choice("pq")),
            (1, lambda: r.choice(["say x", "tag @s add t6", "tag @s remove t6", "tag @e[tag=mm] add t5"])),
            (3 if self.later else 0, self.schedule),
        )

    def macro(self, line):
        """The same line with something of it out of the arguments."""
        r = self.r
        name = lambda: "$(%s)" % r.choice("aaabbcn")
        choices = [
            lambda: re.sub(r"ff:b\d+", lambda m: "ff:b" + name(), line, count=1),
            lambda: re.sub(r"matches \S+", lambda m: "matches " + r.choice([name(), name() + "..", ".." + name()]), line, count=1),
            lambda: re.sub(r"#[xyz]", lambda m: "#" + name(), line, count=1),
            lambda: re.sub(r"return -?\d+", lambda m: "return " + name(), line, count=1),
            lambda: re.sub(r'value "([^"]*)"', lambda m: 'value "%s %s"' % (m[1], name()), line, count=1),
            lambda: re.sub(r"(add|set|remove) (\S+) s \d+", lambda m: "%s %s s %s" % (m[1], m[2], name()), line, count=1),
        ]
        r.shuffle(choices)
        for c in choices:
            new = c()
            if new != line:
                return "$" + new
        return "$data modify storage ff:log l append value '%s %s'" % (self.fn, name())

    def body(self, i):
        r = self.r
        self.fn = "b%d" % i
        lines = []
        macros = r.random() < 0.3
        self.alike, self.parts = r.random() < 0.5, []
        for self.line in range(r.randint(1, 14 if self.alike else 8)):
            line = self.execute(0) if self.alike and r.random() < 0.6 else self.command()
            if macros and r.random() < 0.5:
                line = self.macro(line)
            if r.random() < 0.03:
                line = r.choice(["  " + line, line + "  ", "# a comment\n\n" + line, line.replace(" ", " \\\n   ", 1)])
            lines.append(line)
        if r.random() < 0.01:
            lines.append(r.choice(["nothing here", "execute as @s run", "/say x", "$say x", "return", "function ff:b1 {"]))
        return lines

    def root(self):
        r = self.r
        self.fn, self.line, self.alike = "root", 0, False
        command = self.pick(
            (6, self.function),
            (1, lambda: "function " + self.one()),
            (2, lambda: "debug function " + self.called()),
            (3, lambda: "execute %s run %s" % (self.modifier(), self.function())),
            (3, lambda: "execute as @e[tag=t%d] run %s" % (r.randint(1, 4), self.function())),
            (2, lambda: "execute " + self.condition(True)),
            (3, lambda: self.execute(0)),
            (2, lambda: "return run " + self.function()),
        )
        limits = (r.choice([65536, 65536, 65536, 3, 7]), r.choice([65536, 65536, 65536, 20, 60, 150]))
        return limits, command


RESET = """data modify storage ff:log l set value []
data modify storage ff:log r set value {p:3}
data modify storage ff:log s set value {}
data remove storage ff:args z
data merge storage ff:args %s
scoreboard players reset * s
scoreboard players set #x s 1
scoreboard players set #y s 2
scoreboard players set #z s 5
scoreboard players set #budget s 60
%s
tag @e[tag=mm] remove t5
tag @e[tag=mm] remove t6
""" % (ARGS, "\n".join("scoreboard players set @e[tag=t%d] s %d\ndata remove entity @e[tag=t%d,limit=1] data.v" % (i, i, i) for i in range(1, 5)))
REPORT = "\n".join(
    ["execute store result storage ff:log s.%s int 1 run scoreboard players get #%s s" % (n, n) for n in NAMES + ["1", "2", "3", "budget"]]
    + ["execute store result storage ff:log s.m%d int 1 run scoreboard players get @e[tag=t%d,limit=1] s" % (i, i) for i in range(1, 5)]
    + ["data modify storage ff:log s.v%d set from entity @e[tag=t%d,limit=1] data.v" % (i, i) for i in range(1, 5)]
)


def write(world, version, bodies, tags):
    base = os.path.join(world, "datapacks", "ff")
    shutil.rmtree(os.path.join(base, "data"), ignore_errors=True)
    functions = os.path.join(base, "data/ff/function")
    os.makedirs(functions)
    os.makedirs(os.path.join(base, "data/ff/tags/function"))
    with open(os.path.join(base, "pack.mcmeta"), "w") as f:
        json.dump({"pack": {"description": "random functions", "min_format": [101, 0], "max_format": [200, 0]}}, f)
    files = {"b%d" % i: START % i + "\n".join(b) for i, b in enumerate(bodies)}
    files.update(reset=RESET, report=REPORT, version="return %d" % version)
    for name, text in files.items():
        with open(os.path.join(functions, name + ".mcfunction"), "w") as f:
            f.write(text + "\n")
    for i, values in enumerate(tags):
        with open(os.path.join(base, "data/ff/tags/function/t%d.json" % i), "w") as f:
            json.dump({"values": values}, f)


class Side:
    def __init__(self, port, world):
        self.con, self.world, self.version = Rcon(port), world, 0

    def load(self, version, bodies, tags):
        write(self.world, version, bodies, tags)
        self.con.cmd("reload")
        until = time.time() + 30
        while "returned %d" % version not in self.con.cmd("function ff:version"):
            if time.time() > until:
                raise RuntimeError("the pack does not load")
            time.sleep(0.05)

    def prepare(self):
        c = self.con.cmd
        c("forceload add 0 0")
        # (What an earlier run left there has to be loaded to be killed.)
        time.sleep(1)
        for line in ["scoreboard objectives add s dummy", "kill @e[tag=mm]", "gamerule max_command_sequence_length 65536"]:
            c(line)
        time.sleep(0.3)
        for i in range(1, 5):
            c("summon marker %d -60 0 {Tags:[mm,t%d],data:{n:'m%d',a:%d,b:'x'}}" % (i, i, i, i))

    def run(self, root, wait):
        (forks, length), command = root
        c = self.con.cmd
        if wait:
            # (Functions that call themselves later stop when the budget is used up.)
            c("scoreboard players set #budget s 0")
            self.ticks(5)
        c("function ff:reset")
        c("gamerule max_command_forks %d" % forks)
        c("gamerule max_command_sequence_length %d" % length)
        answer = c(command)
        if wait:
            c("gamerule max_command_sequence_length 65536")
            self.ticks(14)
        c("gamerule max_command_forks 65536")
        c("gamerule max_command_sequence_length 65536")
        c("function ff:report")
        left = c("data get storage ff:log")
        # (`/schedule` gives the world's age, which is another on each server.)
        now = self.time()
        age = lambda m: "AGE" if now - 60 < int(m[0]) < now + 60 else m[0]
        return tuple(re.sub(r"\d{4,9}", age, re.sub(r"debug-trace-[-\d_.]+txt", "TRACE", t)) for t in (answer, left, self.traces()))

    def traces(self):
        """What `/debug function` wrote (its files are named after the second they are made in)."""
        folder, out = os.path.join(self.world, "..", "debug"), ""
        for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
            if name.startswith("debug-trace-"):
                with open(os.path.join(folder, name)) as f:
                    out += f.read()
                os.remove(os.path.join(folder, name))
        return out

    def ticks(self, n):
        begin = self.time()
        while self.time() < begin + n:
            time.sleep(0.03)

    def time(self):
        return int(re.findall(r"\d+", self.con.cmd("time query gametime"))[-1])


def both(sides, what):
    out = [None, None]

    def go(i):
        try:
            out[i] = what(sides[i])
        except Exception as e:  # noqa: BLE001 (told with the answers)
            out[i] = e

    threads = [threading.Thread(target=go, args=(i,)) for i in (0, 1)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    for o in out:
        if isinstance(o, Exception):
            raise o
    return out


def same(a, b):
    """Compounds are printed in no fixed order."""
    order = lambda t: re.sub(r"\{([^{}]*)\}", lambda m: "<" + ", ".join(sorted(m[1].split(", "))) + ">", t)
    for _ in range(3):
        a, b = [tuple(map(order, x)) for x in (a, b)]
    return a == b


def reached(root, bodies, tags):
    """The functions a root can come to."""
    seen, todo = [], [root]
    while todo:
        text = todo.pop()
        for m in re.finditer(r"(#?)ff:([bt])(\$\(\w\)|\d+)", text):
            names = range(COUNT if m[2] == "b" else TAGS) if "$" in m[3] else [int(m[3])]
            for n in names:
                key = m[2] + str(n)
                if key in seen or n >= (COUNT if m[2] == "b" else TAGS):
                    continue
                seen.append(key)
                todo.append("\n".join(bodies[n]) if m[2] == "b" else json.dumps(tags[n]))
    return seen


def shorten(sides, version, bodies, tags, root, wait, budget=70):
    """Fewer lines that still differ."""
    bodies = [list(b) for b in bodies]

    def differs(b):
        version[0] += 1
        both(sides, lambda s: s.load(version[0], b, tags))
        return not same(*both(sides, lambda s: s.run(root, wait)))

    use = reached(root[1], bodies, tags)
    cut = [b if "b%d" % i in use else [] for i, b in enumerate(bodies)]
    if differs(cut):
        bodies = cut
    size = 4
    while size and budget > 0:
        for i in range(COUNT):
            at = 0
            while at < len(bodies[i]) and budget > 0:
                less = [b[:at] + b[at + size:] if i == j else b for j, b in enumerate(bodies)]
                budget -= 1
                if differs(less):
                    bodies = less
                else:
                    at += size
        size //= 2
    differs(bodies)
    return bodies


def show(root, bodies, tags, a, b):
    print("--- %s   (forks %d, length %d)" % (root[1], *root[0]))
    for key in sorted(reached(root[1], bodies, tags)):
        n = int(key[1:])
        if key[0] == "t":
            print("   #t%d: %s" % (n, json.dumps(tags[n])))
        elif bodies[n]:
            print("   b%d:\n      %s" % (n, "\n      ".join("\n".join(bodies[n]).split("\n"))))
    for what, x, y in zip(("answer", "left", "trace"), a, b):
        if x != y:
            print("  V %s: %s\n  F %s: %s" % (what, x[:1500], what, y[:1500]))
    sys.stdout.flush()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("ports", nargs=2, type=int)
    p.add_argument("worlds", nargs=2)
    p.add_argument("-n", type=int, default=20)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-r", type=int, default=30)
    p.add_argument("-v", action="store_true")
    a = p.parse_args()
    sides = [Side(port, world) for port, world in zip(a.ports, a.worlds)]
    version = [int(time.time()) % 1000000 * 100]
    both(sides, lambda s: s.prepare())
    done = different = empty = 0
    for batch in range(a.n):
        r = random.Random(a.s * 1000 + batch)
        wait = r.random() < 0.2
        make = Maker(r, wait)
        bodies = [make.body(i) for i in range(COUNT)]
        tags = []
        for i in range(TAGS):
            values = [make.one() for _ in range(r.randint(0, 3))]
            if i and r.random() < 0.3:
                values.append("#ff:t%d" % r.randrange(i))
            if r.random() < 0.2:
                values.append({"id": "ff:nothing", "required": False})
            tags.append(values)
        version[0] += 1
        both(sides, lambda s: s.load(version[0], bodies, tags))
        if batch == 0:
            # The pack may be new to the world.
            both(sides, lambda s: s.con.cmd('datapack enable "file/ff"'))
        for _ in range(a.r // 4 if wait else a.r):
            root = make.root()
            x, y = both(sides, lambda s: s.run(root, wait))
            done += 1
            empty += "l: []" in x[1]
            if a.v:
                print(root, x[0][:100], x[1][:300])
            if same(x, y):
                continue
            again = both(sides, lambda s: s.run(root, wait))
            if same(*again):
                print("--- only once: %s\n  V %s\n  F %s" % (root[1], x, y))
                continue
            different += 1
            if different <= 6:
                small = shorten(sides, version, bodies, tags, root, wait)
                x, y = both(sides, lambda s: s.run(root, wait))
                if same(x, y):
                    # (Something from before had a hand in it.)
                    print("--- gone when run once more")
                    small, (x, y) = bodies, again
                show(root, small, tags, x, y)
                version[0] += 1
                both(sides, lambda s: s.load(version[0], bodies, tags))
    print("%d chains (%d of them did nothing), %d differ" % (done, empty, different))


main()
