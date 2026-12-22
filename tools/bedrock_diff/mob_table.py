#!/usr/bin/env python3
"""Writes src/bedrock/mob_table.txt: what Mojang's Bedrock server says about the body of every
kind of mob (scale, box, the flags its entity file gives it), from a recording of the script
`everymob`. Flint's own unit test compares the translation in src/bedrock/mobs.rs with it.

  bedrock_diff run -only everymob -out OUT ...
  python3 tools/bedrock_diff/mob_table.py OUT/everymob.bds.Zoologist.jsonl [another run]

(A kind that also comes as a baby by itself may need a second run to be seen grown.)
"""
import json
import pathlib
import sys

# The flags that belong to the kind, not to what the mob is doing.
FLAGS = ["CanFly:Fly", "CanSwim:Swim", "Climb", "DoorOpener", "FireImmune", "HasCollision", "HasGravity", "HiddenWhenInvisible",
         "RenderWhenInvisible", "RotationLockedToVehicle", "UsesLegacyFriction"]


def main():
    seen = {}
    for line in (l for f in sys.argv[1:] for l in open(f)):
        r = json.loads(line)
        if r.get("packet") != "AddActor":
            continue
        a, phase = r["data"], r["phase"].split()
        kind = a["EntityType"].removeprefix("minecraft:")
        if kind != phase[0]:
            continue
        m = a["EntityMetadata"]
        flags = []
        for f in FLAGS:
            name, _, key = f.partition(":")
            if m.get("Flag." + (key or name)):
                flags.append(name)
        baby = "baby" if m.get("Flag.Baby") else "grown"
        row = [f"{m['Scale']:.4g}", f"{m['Width']:.4g}", f"{m['Height']:.4g}", " ".join(flags)]
        # (Cubes come in several sizes, so their box is not the kind's.)
        if kind in ("slime", "magma_cube", "sulfur_cube"):
            row[1:3] = ["-", "-"]
        # (And salmon are drawn at three.)
        if kind == "salmon":
            row[0] = "-"
        old = seen.setdefault((kind, baby), row)
        if old != row:
            print("not always the same:", kind, baby, old, row, file=sys.stderr)
    out = ["# Written by tools/bedrock_diff/mob_table.py from Mojang's Bedrock server 1.26.71.",
           "# kind | age | scale | width | height | flags"]
    out += [" | ".join([*k, *v]).rstrip() for k, v in sorted(seen.items())]
    path = pathlib.Path(__file__).resolve().parents[2] / "src/bedrock/mob_table.txt"
    path.write_text("\n".join(out) + "\n")


main()
