#!/usr/bin/env python3
"""Fetches server, client and their names (up to 1.21.11) of every version from Mojang.

    python3 tools/older/fetch.py DIR [VERSION...]

They stay in DIR: Mojang's files never go into this repository.
"""

import json
import pathlib
import sys
import urllib.request

import gen

FILES = {"server": "server.jar", "server_mappings": "map.txt", "client": "client.jar", "client_mappings": "cmap.txt"}


def read(url):
    return urllib.request.urlopen(url, timeout=120).read()


root = pathlib.Path(sys.argv[1])
manifest = {v["id"]: v["url"] for v in json.loads(read("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"))["versions"]}
for name in sys.argv[2:] or [v for v, _ in gen.VERSIONS + [gen.NOW]]:
    to = root / name
    to.mkdir(parents=True, exist_ok=True)
    meta = json.loads(read(manifest[name]))
    for kind, file in FILES.items():
        if kind in meta["downloads"] and not (to / file).exists():
            (to / file).write_bytes(read(meta["downloads"][kind]["url"]))
    print(name)
