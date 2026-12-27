#!/usr/bin/env python3
"""Packs with nonsense in them: starts Flint with data packs and resource packs whose files were bent
at random, and tells of each that ended the server, held it up or filled its memory.

  bend.py FLINT --cache <a server's cache> --from <a jar, zip or folder with data/ and assets/> [--from ...]
          [--seed 1] [--rounds 20] [--files 150] [--at-once 3] [--only data/minecraft/recipe] [--java 25800]
  bend.py FLINT --cache <a server's cache> --again /tmp/flint_bend/found-2089

Whoever puts a pack into the plugins folder may have made a mistake in any of its files. That is told
in the log, and the server starts without the file (or the pack): it never ends because of it.

Each round takes some files out of the packs given with --from (Mojang's client.jar has both kinds),
changes one to three things in each (a number becomes a word, a list is empty, a part comes from another
file, the end is missing ...) and starts a server with them. The server makes some land, and is asked
to use what was bent. A round that went wrong is done again with ever fewer files, until those are
left that do it; they stay in the folder that is named then."""
import argparse
import concurrent.futures as cf
import copy
import json
import os
import random
import re
import shutil
import subprocess
import sys
import threading
import time
import zipfile

a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
a.add_argument("flint")
a.add_argument("--cache", required=True)
a.add_argument("--from", dest="sources", action="append", default=[])
a.add_argument("--again", help="a folder that was found: start once with just that")
a.add_argument("--dir", default="/tmp/flint_bend")
a.add_argument("--seed", type=int, default=1)
a.add_argument("--rounds", type=int, default=20)
a.add_argument("--files", type=int, default=150)
a.add_argument("--at-once", type=int, default=3)
a.add_argument("--only", action="append", default=[])
a.add_argument("--java", type=int, default=25800)
a.add_argument("--wait", type=float, default=12, help="seconds a start may take")
a.add_argument("--land", type=float, default=1.5, help="seconds the server makes land after all was asked")
a = a.parse_args()

NONSENSE = [
    None, True, False, 0, -1, 1, 2, 0.5, -0.0, 17, 255, 256, 65536, 2**31 - 1, 2**31, -(2**31), 2**63, 1e30, 1e308, -1e308, 1e-300,
    "", " ", ":", "minecraft:", "minecraft:nothing_such", "#minecraft:nothing_such", "#", "minecraft:stone", "Ä🦀§k", "../../x", "a" * 70000,
    [], {}, [[]], [{}], {"": {}}, [None], [1, "a"], {"type": "minecraft:nothing_such"}, {"min_inclusive": 9, "max_inclusive": -9},
]


def read(source):
    """The JSON files and the others of a pack: {path: bytes}."""
    out = {}
    if os.path.isdir(source):
        for at, _, files in os.walk(source):
            for f in files:
                p = os.path.join(at, f)
                out[os.path.relpath(p, source)] = open(p, "rb").read()
    else:
        with zipfile.ZipFile(source) as z:
            for n in z.namelist():
                if n.startswith(("data/", "assets/")) and not n.endswith("/"):
                    out[n] = z.read(n)
    return out


ALL = {}
for s in a.sources:
    ALL.update(read(s))
ALL = {n: d for n, d in ALL.items() if n.count("/") >= 3 and "/datapacks/" not in n and (not a.only or n.startswith(tuple(a.only)))}
KINDS = {}
for n in sorted(ALL):
    p = n.split("/")
    KINDS.setdefault("/".join([p[0]] + p[2 : 4 if p[2] in ("worldgen", "tags") else 3]), []).append(n)


def places(v, at=()):
    """The ways to all parts of a JSON value."""
    yield at
    if isinstance(v, dict):
        for k in v:
            yield from places(v[k], at + (k,))
    elif isinstance(v, list):
        for k, x in enumerate(v[:40]):
            yield from places(x, at + (k,))


def within(v, at):
    for k in at:
        v = v[k]
    return v


def bend(rng, name, data, others):
    """A file with something wrong."""
    if not name.endswith((".json", ".mcmeta")) or rng.random() < 0.04:
        how = rng.randrange(4)
        if how == 0:
            return data[: rng.randrange(len(data) + 1)]
        if how == 1:
            return b""
        b = bytearray(data)
        for _ in range(rng.randrange(1, 20)):
            if b:
                b[rng.randrange(len(b))] = rng.randrange(256)
        return bytes(b)
    try:
        v = json.loads(data)
    except ValueError:
        return data
    for _ in range(rng.randrange(1, 4)):
        ways = list(places(v))
        at = rng.choice(ways)
        old = within(v, at)
        how = rng.randrange(9)
        if how < 4:
            new = copy.deepcopy(rng.choice(NONSENSE))
        elif how == 4:
            # A part of another file, best one that has the same name there.
            o = rng.choice(others)
            try:
                o = json.loads(ALL[o])
            except ValueError:
                continue
            all_ = list(places(o))
            same = [w for w in all_ if w and at and w[-1] == at[-1]]
            new = within(o, rng.choice(same or all_))
        elif how == 5:
            new = [old] * rng.choice([1, 2, 300])
        elif how == 6:
            new = old
            for _ in range(rng.choice([1, 3, 100])):
                new = {rng.choice(["a", "type", "value", "min", "model", "parent"]): new} if rng.random() < 0.5 else [new]
        elif how == 7 and isinstance(old, (int, float)):
            new = rng.choice([-old, old * 1000003, old + 0.5, str(old), old / 1e6])
        elif how == 7 and isinstance(old, str):
            new = rng.choice([old.upper(), old + ":", "#" + old, old[: len(old) // 2], old * 50, name.split("/", 3)[-1].rsplit(".", 1)[0], "minecraft:" + name.split("/", 3)[-1].rsplit(".", 1)[0]])
        elif at:
            holder = within(v, at[:-1])
            if isinstance(holder, dict) and rng.random() < 0.3:
                holder[rng.choice(["x", "", "type", "values"])] = holder.pop(at[-1])
            else:
                del holder[at[-1]]
            continue
        else:
            continue
        if at:
            within(v, at[:-1])[at[-1]] = new
        else:
            v = new
    try:
        return json.dumps(v).encode()
    except (ValueError, RecursionError):
        return data


def bent(seed):
    rng = random.Random(seed)
    # A few kinds of file at a time, so that much of one kind is met.
    kinds = rng.sample(sorted(KINDS), min(len(KINDS), rng.choice([4, 12, 30])))
    names = [n for k in kinds for n in rng.sample(KINDS[k], min(len(KINDS[k]), max(1, a.files // len(kinds))))]
    return {n: bend(rng, n, ALL[n], KINDS[rng.choice(kinds)]) for n in sorted(set(names))}


def asked(files):
    """What the server is asked to do with them."""
    out = ["forceload add 0 0 60 60", "gamerule max_command_sequence_length 1000"]
    for n in files:
        p = n.split("/")
        if p[0] != "data" or not n.endswith((".json", ".nbt")):
            continue
        kind, at = p[2], 4 if p[2] in ("worldgen", "tags") else 3
        if kind == "worldgen":
            kind = p[3]
        what = p[1] + ":" + "/".join(p[at:]).rsplit(".", 1)[0]
        out += {
            "loot_table": [f"loot spawn 8 100 8 loot {what}"],
            "feature": [f"place feature {what} 24 80 24"],
            "structure": [f"place structure {what} 24 80 24", f"place template {what} 40 90 40", f"locate structure {what}"],
            "template_pool": [f"place jigsaw {what} minecraft:bottom 3 24 90 24"],
            "biome": [f"fillbiome 0 0 0 4 4 4 {what}", f"locate biome {what}"],
            "enchantment": [f"loot spawn 8 100 8 loot minecraft:chests/end_city_treasure"],
            "predicate": [f"execute if predicate {what} run say yes"],
            "item_modifier": [f"item modify block 0 0 0 container.0 {what}"],
            "damage_type": [f"summon pig 8 100 8", f"damage @e[type=pig,limit=1] 1 {what}"],
            "jukebox_song": [f'summon item 8 100 8 {{Item:{{id:"stone",components:{{jukebox_playable:"{what}"}}}}}}'],
            "timeline": ["time set noon", "time set midnight"],
            "dialog": ["say dialog"],
            "test_instance": [f"test run {what}"],
        }.get(kind, [])
        if kind in ("wolf_variant", "cat_variant", "pig_variant", "cow_variant", "chicken_variant", "frog_variant"):
            out.append(f'summon {kind.split("_")[0]} 8 100 8 {{variant:"{what}"}}')
    rest = out[2:]
    return out[:2] + (rest if len(rest) < 300 else random.Random(1).sample(rest, 300)) + ["reload", "save-all"]


FREE = list(range(a.at_once))
LOCK = threading.Lock()


def start(files, keep=None):
    """What went wrong with a server that has these files, or None."""
    with LOCK:
        k = FREE.pop()
    try:
        return started(files, os.path.join(a.dir, f"s{k}"), a.java + k)
    finally:
        with LOCK:
            FREE.append(k)


def write(files, folder):
    os.makedirs(folder, exist_ok=True)
    for kind, name in (("data", "bent-data.zip"), ("assets", "bent-looks.zip")):
        mine = {n: d for n, d in files.items() if n.startswith(kind + "/")}
        if mine:
            with zipfile.ZipFile(os.path.join(folder, name), "w") as z:
                z.writestr("pack.mcmeta", json.dumps({"pack": {"description": "bent", "min_format": 101 if kind == "assets" else 107, "max_format": 9999}}))
                for n, d in mine.items():
                    z.writestr(n, d)


def started(files, folder, port):
    if os.path.isdir(folder):
        shutil.rmtree(folder)
    write(files, os.path.join(folder, "plugins"))
    os.symlink(os.path.abspath(a.cache), os.path.join(folder, "cache"))
    with open(os.path.join(folder, "flint.toml"), "w") as f:
        f.write(f'online_mode = false\nfit_to_machine = false\nview_distance = 4\nseed = "7"\n[java]\nbind = "127.0.0.1:{port}"\nlan_visibility = false\n[bedrock]\nbind = "127.0.0.1:{port}"\n')
    log = os.path.join(folder, "log.txt")
    env = dict(os.environ, RUST_BACKTRACE="1")
    with open(log, "wb") as out:
        p = subprocess.Popen([os.path.abspath(a.flint), "flint.toml"], cwd=folder, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT, env=env)

    def text():
        return re.sub(r"\x1b\[[0-9;]*m", "", open(log, errors="replace").read())

    def memory():
        try:
            m = re.search(r"VmRSS:\s+(\d+)", open(f"/proc/{p.pid}/status").read())
            return int(m[1]) // 1024 if m else 0
        except OSError:
            return 0

    def until(mark, secs):
        end = time.time() + secs
        while time.time() < end:
            if p.poll() is not None:
                return "ended"
            if memory() > 3000:
                return "memory"
            if mark in text():
                return None
            time.sleep(0.05)
        return "slow"

    wrong = until("Flint ready", a.wait)
    if wrong is None:
        try:
            p.stdin.write(("\n".join(asked(files)) + "\nsay all is said\n").encode())
            p.stdin.flush()
        except OSError:
            pass
        wrong = until("all is said", a.wait) or until("never said", a.land)
        wrong = None if wrong == "slow" and "all is said" in text() else wrong
    said = re.sub(r"(?m)^\[[0-9:]+ [A-Z]+\] ", "", text())
    p.kill()
    p.wait()
    if wrong is None:
        return None
    # (A server that says why it does not start is as it should be: vanilla does not start either.)
    if wrong == "ended" and "panicked" not in said and p.returncode == 1:
        why = next((l for l in said.splitlines() if l.startswith((">> Errors", "cannot", "Failed"))), (said.splitlines() or [""])[-1])
        return ("refused", why[:300], said)
    at = re.search(r"panicked at ([^\n]*)\n([^\n]*)", said)
    return (wrong, f"{at[1]} {at[2]}"[:300] if at else (said.strip().splitlines() or ["(nothing said)"])[-1][:300])


def without(files, said):
    """The files without those that a server named when it refused to start."""
    named, registry = set(), ""
    for l in said.splitlines():
        if m := re.match(r"> Errors in registry minecraft:([a-z0-9_/]+)", l):
            registry = m[1]
        elif m := re.match(r">> Errors in element ([a-z0-9_.-]+):([a-z0-9_./-]+)", l):
            named.add(f"data/{m[1]}/{registry}/{m[2]}.json")
        if m := re.search(r"Unbound [a-z]+ in registry ResourceKey\[minecraft:root / minecraft:([a-z0-9_/]+)\]: \[(.*)\]", l):
            named |= {n for n, d in files.items() if any(k.encode() in d for k in m[2].split(", "))}
    return {n: d for n, d in files.items() if n not in named}


def one_round(seed):
    """Vanilla starts with no nonsense in a registry, nor does Flint: what is named is left out until it starts."""
    files = bent(seed)
    for _ in range(6):
        wrong = start(files)
        if wrong is None or wrong[0] != "refused":
            break
        rest = without(files, wrong[2])
        if len(rest) in (0, len(files)):
            break
        files = rest
    return seed, wrong, files


def fewer(files, wrong):
    """Those of the files that do it."""
    plain = lambda w: (w[0], re.sub(r"\d+", "", w[1])[:60])
    same = lambda w: w is not None and plain(w) == plain(wrong)
    names, parts, tries = sorted(files), 2, 0
    while len(names) > 1 and tries < 80:
        size = -(-len(names) // parts)
        cut = [names[i : i + size] for i in range(0, len(names), size)]
        for c in cut:
            rest = [n for n in names if n not in c] if parts > 2 or len(cut) > 2 else c
            tries += 1
            if rest and same(start({n: files[n] for n in rest})):
                names, parts = rest, max(2, parts - 1)
                break
        else:
            if size == 1:
                break
            parts = min(len(names), parts * 2)
    return {n: files[n] for n in names}


def main():
    if a.again:
        files = read(a.again)
        wrong = start(files)
        print("started and did all that was asked" if wrong is None else f"{wrong[0]}: {wrong[1]}")
        if wrong is None or wrong[0] == "refused":
            return 0
        print("by " + ", ".join(sorted(fewer(files, wrong))))
        return 1
    print(f"{len(ALL)} files of {len(KINDS)} kinds", flush=True)
    seen, wrongs, ready, used = {}, 0, 0, 0
    with cf.ThreadPoolExecutor(a.at_once) as pool:
        for done in cf.as_completed({pool.submit(one_round, a.seed * 1000 + r) for r in range(a.rounds)}):
            seed, wrong, files = done.result()
            if wrong is None:
                ready, used = ready + 1, used + len(files)
            else:
                if wrong[0] != "refused":
                    print(f"  {seed} {wrong[0]}: {wrong[1]}", flush=True)
                seen.setdefault((wrong[0], wrong[1][:150]), []).append((seed, files))
    for (how, what), seeds in sorted(seen.items()):
        seed, files = seeds[0]
        print(f"{how}, {len(seeds)} time(s), first {seed}: {what}", flush=True)
        if how == "refused":
            continue
        few = fewer(files, (how, what))
        folder = os.path.join(a.dir, f"found-{seed}")
        if os.path.isdir(folder):
            shutil.rmtree(folder)
        for n, d in few.items():
            at = os.path.join(folder, n)
            os.makedirs(os.path.dirname(at), exist_ok=True)
            open(at, "wb").write(d)
        print(f"   by {', '.join(sorted(few)[:4])}{' ...' if len(few) > 4 else ''} (in {folder})", flush=True)
        wrongs += 1
    print(f"{ready} of {a.rounds} started and did all that was asked, with {used} bent files; {wrongs} kinds of trouble")
    return 1 if wrongs else 0


if __name__ == "__main__":
    sys.exit(main())
