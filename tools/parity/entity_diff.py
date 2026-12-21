#!/usr/bin/env python3
"""Compare two entity_run.py outputs: the same lines in the same order, numbers equal within
a tolerance (default 1e-6; the two servers print floats a little differently).

usage: entity_diff.py VANILLA_TXT FLINT_TXT [tolerance]
"""
import math, re, sys

NUM = re.compile(r"-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?")


def split(line):
    return NUM.split(line), [float(v) for v in NUM.findall(line)]


def main():
    a = open(sys.argv[1]).read().splitlines()
    b = open(sys.argv[2]).read().splitlines()
    tol = float(sys.argv[3]) if len(sys.argv) > 3 else 1e-6
    bad = 0
    names = {}
    for i in range(max(len(a), len(b))):
        la = a[i] if i < len(a) else "<missing>"
        lb = b[i] if i < len(b) else "<missing>"
        (ta, na), (tb, nb) = split(la), split(lb)
        # Close enough, and a zero carries the same sign (vanilla never prints -0.0 from NBT).
        close = lambda x, y: abs(x - y) <= tol * max(1.0, abs(x)) and (x != 0 or y != 0 or math.copysign(1, x) == math.copysign(1, y))
        same = ta == tb and len(na) == len(nb) and all(close(x, y) for x, y in zip(na, nb))
        if not same:
            bad += 1
            name = (la.split() + ["?", "?"])[1]
            names.setdefault(name, []).append(la.split()[0])
            if len(names[name]) <= 6:
                print("vanilla: %s\nflint:   %s\n" % (la, lb))
    for name, ticks in names.items():
        print("%s: %d differ, first at tick %s" % (name, len(ticks), ticks[0]))
    print("%d lines, %d differ" % (max(len(a), len(b)), bad))
    sys.exit(1 if bad else 0)


main()
