#!/usr/bin/env python3
"""Turns Mojang's list of names (ProGuard's format) into tiny-remapper's: tiny.py map.txt m.tiny"""

import re
import sys

PLAIN = dict(void="V", int="I", long="J", boolean="Z", byte="B", char="C", short="S", float="F", double="D")

classes, rows = {}, []
for line in open(sys.argv[1]):
    if line.startswith("#") or not line.strip():
        continue
    if line.startswith(" "):
        rows[-1][2].append(line.strip())
    else:
        name, short = line.strip().rstrip(":").split(" -> ")
        classes[name] = short
        rows.append((name, short, []))


def descriptor(name):
    depth = name.count("[]")
    name = name.replace("[]", "")
    return "[" * depth + (PLAIN.get(name) or f"L{classes.get(name, name).replace('.', '/')};")


with open(sys.argv[2], "w") as out:
    out.write("tiny\t2\t0\tofficial\tnamed\n")
    for name, short, members in rows:
        out.write(f"c\t{short.replace('.', '/')}\t{name.replace('.', '/')}\n")
        for m in members:
            left, short = m.rsplit(" -> ", 1)
            left = re.sub(r"(:\d+)+$", "", re.sub(r"^\d+:\d+:", "", left))
            kind, member = left.split(" ", 1)
            if "(" not in member:
                out.write(f"\tf\t{descriptor(kind)}\t{short}\t{member}\n")
            elif not member.startswith("<"):
                member, args = member[:-1].split("(")
                out.write(f"\tm\t({''.join(descriptor(a) for a in args.split(',') if a)}){descriptor(kind)}\t{short}\t{member}\n")
