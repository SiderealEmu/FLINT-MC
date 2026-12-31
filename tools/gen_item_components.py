#!/usr/bin/env python3
"""Write src/assets/item_components.z: the components every item has from the start.

    gen_item_components.py [REPORTS_DIR]

REPORTS_DIR is the server's generated reports folder (java -DbundlerMainClass=
net.minecraft.data.Main -jar server.jar --reports), default /tmp/vanilla/gen/reports.

A line for each value of each component: the component, the value as JSON and the items that
have it, with a tab between them. `*` stands for all items that no other line of that
component names; `item_model` and `item_name` are left out where they follow from the item's
own id (see `items::default_component`).
"""

import json
import os
import sys
import zlib
from collections import defaultdict

reports = sys.argv[1] if len(sys.argv) > 1 else "/tmp/vanilla/gen/reports"
folder = os.path.join(reports, "minecraft/components/item")
values = defaultdict(lambda: defaultdict(list))
items = sorted(f[:-5] for f in os.listdir(folder))
for item in items:
    with open(os.path.join(folder, item + ".json")) as f:
        for name, v in json.load(f)["components"].items():
            name = name.removeprefix("minecraft:")
            if name == "item_model" and v == f"minecraft:{item}":
                continue
            if name == "item_name" and v in ({"translate": f"item.minecraft.{item}"}, {"translate": f"block.minecraft.{item}"}):
                continue
            values[name][json.dumps(v, sort_keys=True, separators=(",", ":"))].append(item)
lines = []
for name in sorted(values):
    of = values[name]
    everyone = sum(map(len, of.values())) == len(items)
    most = max(of, key=lambda v: len(of[v]))
    for v in sorted(of):
        lines.append("\t".join((name, v, "*" if everyone and v == most else ",".join(of[v]))))
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../src/assets/item_components.z")
data = zlib.compress("\n".join(lines).encode(), 9)
with open(out, "wb") as f:
    f.write(data)
print(f"{len(items)} items, {len(lines)} values, {len(data)} bytes")
for l in lines:
    if l.startswith(("item_name", "item_model")):
        print(l[:200])
