#!/usr/bin/env python3
"""Everything `/data get entity` says of every kind of entity just summoned, on two servers with RCON (password `parity`).

  summon_data.py <rcon A> <rcon B> <folder of vanilla's reports> [-n SAMPLES] [-t TICKS] [-d DATA] [KIND...]

Each kind is summoned SAMPLES times while the game is frozen, and read after TICKS steps. What is always the same on one
server has to be the same on the other; what differs from time to time (chance) has to do so on both. With few samples a
line can be chance as well: ask again for the kinds it names.
"""
import argparse
import concurrent.futures
import json
import time

from command_fuzz import Rcon


def parts(text):
    """The entries of a compound printed by a command."""
    text = text[text.find("{") + 1 : -1]
    out, depth, quote, now = {}, 0, None, ""
    for ch in text + ",":
        if quote:
            quote = None if ch == quote else quote
        elif ch in "\"'":
            quote = ch
        elif ch in "{[":
            depth += 1
        elif ch in "}]":
            depth -= 1
        elif ch == "," and depth == 0:
            key, _, value = now.strip().partition(": ")
            out[key] = value
            now = ""
            continue
        now += ch
    return out


def look(port, kinds, a):
    r, seen = Rcon(port), {}
    r.cmd("tick freeze")
    for kind in kinds:
        got = seen[kind] = []
        for _ in range(a.n):
            r.cmd("kill @e[type=!player]")
            r.cmd(f"summon {kind} 5 -56 5 {a.d}".strip())
            if a.t:
                r.cmd(f"tick step {a.t}")
                time.sleep(0.05 * a.t + 0.05)
            said = r.cmd(f"data get entity @n[type={kind}]")
            got.append(parts(said) if "has the following" in said else {"none": said})
    r.cmd("kill @e[type=!player]")
    return seen


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("ports", nargs=2, type=int)
    p.add_argument("reports")
    p.add_argument("kinds", nargs="*")
    p.add_argument("-n", type=int, default=6)
    p.add_argument("-t", type=int, default=0)
    p.add_argument("-d", default="", help="data to summon them with")
    a = p.parse_args()
    all_kinds = [k.split(":")[1] for k in json.load(open(f"{a.reports}/registries.json"))["minecraft:entity_type"]["entries"]]
    kinds = a.kinds or [k for k in all_kinds if k not in ("player", "fishing_bobber")]
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        first, second = pool.map(lambda port: look(port, kinds, a), a.ports)
    count = 0
    for kind in kinds:
        for key in sorted({k for s in first[kind] + second[kind] for k in s} - {"UUID"}):
            v, f = ({s.get(key, "(nothing)") for s in side[kind]} for side in (first, second))
            if (v != f if len(v) == 1 or len(f) == 1 else False):
                count += 1
                print(f"{kind} {key}\n    A {sorted(v)[:3]}\n    B {sorted(f)[:3]}")
    print(count, "differences")


if __name__ == "__main__":
    main()
