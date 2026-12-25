#!/usr/bin/env python3
"""Hold how far Flint thinks a mob's sound carries on Bedrock to Mojang's own sound list.

    git clone --depth 1 https://github.com/Mojang/bedrock-samples
    tools/bedrock_sound_reach.py bedrock-samples/resource_pack

A sound is heard 16 blocks away at volume 1, further when louder or when it says so itself
(min_distance, max_distance). src/bedrock/sounds.rs `carries` must say as much or more for each
event it names. Run it when the game gets a new version.
"""
import json
import re
import sys
from pathlib import Path


def read(path):
    text = re.sub(r"^\s*//.*$", "", path.read_text("utf-8-sig"), flags=re.M)
    return json.JSONDecoder(strict=False).decode(text.strip())


def most(v):
    return max(map(float, v)) if isinstance(v, list) else 1.0 if v is None else float(v)


def main():
    pack = Path(sys.argv[1])
    sounds, names = read(pack / "sounds.json"), read(pack / "sounds/sound_definitions.json")
    names = names.get("sound_definitions", names)

    rust = (Path(__file__).parent.parent / "src/bedrock/sounds.rs").read_text()
    rust = rust[rust.index("fn carries"):rust.index("pub fn worth_telling")]
    events = re.findall(r'"([a-z._]+)"', rust[:rust.index("INFINITY")])
    says = {}
    for who, blocks in re.findall(r'Some\(([^)]*)\)[^=]*=> ([\w.:]+)', rust):
        blocks = float("inf") if "INF" in blocks else float(blocks)
        says.update({e: blocks for e in re.findall(r'"(\w+)"', who)} if '"' in who else {None: blocks})

    def carries(entry, volume):
        if isinstance(entry, str):
            entry = {"sound": entry}
        d = names.get(entry.get("sound"))
        if d is None:
            return 0.0
        return max(16.0, 16 * volume * most(entry.get("volume")), *(float(d.get(k) or 0) for k in ("min_distance", "max_distance")))

    mobs, alone = sounds["entity_sounds"], sounds["individual_event_sounds"]["events"]
    steps = max(carries(b["events"]["step"], most(b.get("volume"))) for b in sounds["block_sounds"].values() if "step" in b.get("events", {}))
    wrong = seen = 0
    for mob, body in mobs["entities"].items():
        kinds = [body, *(body.get("variants") or {}).get("map", {}).values()]
        for event in events:
            far = 0.0
            for kind in kinds:
                for of in (kind, body, mobs["defaults"]):
                    if event in of.get("events", {}):
                        far = max(far, carries(of["events"][event], most(of.get("volume"))))
                        break
                else:
                    far = max(far, steps if event == "step" else carries(alone[event], 1.0) if event in alone else 0.0)
            seen += 1
            told = says.get(mob, says[None])
            if far > told:
                wrong += 1
                print(f"{mob} {event}: heard {far:g} blocks away, Flint says {told:g}")
    print(f"{seen} sounds of {len(mobs['entities'])} mobs, {wrong} carry further than Flint says")
    return wrong > 0


if __name__ == "__main__":
    sys.exit(main())
