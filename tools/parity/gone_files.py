#!/usr/bin/env python3
"""Small data packs that each take one of vanilla's files away, for load_packs.py: does Flint still start as vanilla does?

    gone_files.py DATA OUT LIST [-p PART/OF] FOLDER...

DATA is the folder data/minecraft of vanilla's own files, FOLDER one in it (jukebox_song, tags, worldgen/noise ...). The packs go into
OUT and their paths into LIST. -p 0/6: every sixth file only, from the first on.
"""
import argparse
import json
import os
import zipfile

p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
for name in ("data", "out", "list"):
    p.add_argument(name)
p.add_argument("folders", nargs="+")
p.add_argument("-p", default="0/1")
a = p.parse_args()
part, of = map(int, a.p.split("/"))
os.makedirs(a.out, exist_ok=True)
made = []
for folder in a.folders:
    files = sorted(os.path.relpath(os.path.join(at, f), a.data) for at, _, names in os.walk(os.path.join(a.data, folder)) for f in names if f.endswith(".json"))
    for f in files[part::of]:
        f = f.replace(os.sep, "/")
        made.append(os.path.join(a.out, f[:-5].replace("/", "__") + ".zip"))
        block = {"namespace": "minecraft", "path": "^" + f.replace(".", "\\.") + "$"}
        meta = {"pack": {"description": f, "min_format": [121, 0], "max_format": [999, 0]}, "filter": {"block": [block]}}
        with zipfile.ZipFile(made[-1], "w") as z:
            z.writestr("pack.mcmeta", json.dumps(meta))
with open(a.list, "w") as f:
    f.write("\n".join(made) + "\n")
print(len(made), "packs")
