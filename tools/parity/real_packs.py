#!/usr/bin/env python3
"""The data packs people really use, on a vanilla server and on Flint.

    real_packs.py fetch FOLDER [-n COUNT] [--skip COUNT] [--game VERSION]

`fetch` takes the most used data packs for a version of the game from Modrinth, each as the zip its
players install, and writes down what came (`packs.json`). They belong to their authors: they are
for tests on this machine and never go into the repository.
"""
import argparse
import json
import os
import re
import sys
import time
import urllib.parse
import urllib.request

API = "https://api.modrinth.com/v2"


def ask(url):
    for wait in (2, 10, 30, None):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "datapack-parity-check/1.0"}), timeout=60) as r:
                return r.read()
        except OSError as e:
            if wait is None:
                raise
            print(f"{url}: {e}", file=sys.stderr)
            time.sleep(wait)


def fetch(a):
    os.makedirs(a.folder, exist_ok=True)
    book = os.path.join(a.folder, "packs.json")
    known = json.load(open(book)) if os.path.exists(book) else {}
    found, at = [], a.skip
    while len(found) < a.n:
        q = {"facets": json.dumps([["project_type:datapack"], [f"versions:{a.game}"]]), "index": "downloads", "limit": min(100, a.n - len(found)), "offset": at}
        hits = json.loads(ask(f"{API}/search?{urllib.parse.urlencode(q)}"))["hits"]
        if not hits:
            break
        found += hits
        at += len(hits)
    for h in found:
        slug = re.sub(r"[^A-Za-z0-9_-]", "_", h["slug"])
        if slug in known:
            continue
        q = urllib.parse.urlencode({"loaders": '["datapack"]', "game_versions": json.dumps([a.game])})
        versions = json.loads(ask(f"{API}/project/{h['project_id']}/version?{q}"))
        file = next((f for v in versions[:1] for f in sorted(v["files"], key=lambda f: not f["primary"]) if f["filename"].endswith(".zip")), None)
        if file is None or file["size"] > a.most << 20:
            print(f"{slug}: {'no zip' if file is None else 'too large'}")
            known[slug] = None
            continue
        with open(os.path.join(a.folder, slug + ".zip"), "wb") as out:
            out.write(ask(file["url"]))
        known[slug] = {"title": h["title"], "version": versions[0]["version_number"], "license": h.get("license"), "downloads": h["downloads"], "size": file["size"]}
        json.dump(known, open(book, "w"), indent=1)
    json.dump(known, open(book, "w"), indent=1)
    print(f"{sum(v is not None for v in known.values())} packs in {a.folder}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    s = p.add_subparsers(dest="what", required=True)
    f = s.add_parser("fetch")
    f.add_argument("folder")
    f.add_argument("-n", type=int, default=100)
    f.add_argument("--skip", type=int, default=0)
    f.add_argument("--game", default="26.4.1")
    f.add_argument("--most", type=int, default=30, help="megabytes a pack may have")
    a = p.parse_args()
    {"fetch": fetch}[a.what](a)


if __name__ == "__main__":
    main()
