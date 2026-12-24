#!/usr/bin/env python3
"""Do the old games read the same out of the same recording as today's? Decode.java only says
whether a packet can be read; one whose numbers changed places or meaning reads well and is
wrong all the same. This holds the plain values of each packet against those the newest version
reads from the packet it was made of.

  values.py <dir with PROTOCOL.txt and PROTOCOL.from> <newest protocol> <old protocol>...

A PROTOCOL.txt is what `Decode PROTOCOL.bin values` prints. Every kind of difference is shown
once, with an example and how often it occurs; which of them are right is for the reader."""
import collections
import re
import sys


def read(folder, protocol):
    source = [int(n) for n in open(f"{folder}/{protocol}.from")]
    packets = collections.defaultdict(list)
    for line in open(f"{folder}/{protocol}.txt", errors="replace"):
        m = re.match(r"(?:\[.*?STDOUT\]: )?(\d+) (\w+)\t?(.*)", line.rstrip("\n"))
        if m:
            values = [v.partition("=") for v in m[3].split("\t") if v]
            packets[source[int(m[1]) - 1]].append((m[2], [(n, v) for n, _, v in values]))
    return packets


def differ(new, old):
    """The fields that are not the same: those left over once equal values, in order, are gone."""
    import difflib
    a, b = [v for _, v in new], [v for _, v in old]
    left, right = [], []
    for what, i, j, k, l in difflib.SequenceMatcher(None, a, b, False).get_opcodes():
        if what != "equal":
            left += new[i:j]
            right += old[k:l]
    return left, right


def main():
    folder, newest, *olds = sys.argv[1:]
    now = read(folder, newest)
    for protocol in olds:
        then = read(folder, protocol)
        kinds = collections.OrderedDict()
        for at, packets in now.items():
            name, new = packets[0]
            if at not in then:
                kinds.setdefault((name, "nothing", "", ""), [0, at, [], []])[0] += 1
                continue
            old_name, left, right = min(((n, *differ(new, o)) for n, o in then[at]), key=lambda d: len(d[1]) + len(d[2]))
            if left or right:
                key = (name, old_name, *(" ".join(sorted({n for n, _ in side})) for side in (left, right)))
                kinds.setdefault(key, [0, at, left, right])[0] += 1
        print(f"== {protocol}")
        for (name, old_name, *_), (n, at, left, right) in sorted(kinds.items(), key=lambda k: k[0][0]):
            show = lambda side: " ".join(f"{n}={v}" for n, v in side)[:150]
            other = "" if old_name == name else f" as {old_name}"
            print(f"{name}{other} x{n}, first {at}\n    now  {show(left)}\n    then {show(right)}")


main()
