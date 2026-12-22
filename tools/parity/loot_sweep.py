#!/usr/bin/env python3
"""What every mob leaves when it dies, on vanilla and on Flint: a hundred of a kind at a time are
killed in a frozen game, their items counted and their experience added up, several times over.

usage: loot_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD [scene=..] [runs=N] [mobs=a,b]
       loot_sweep.py compare VANILLA_JSON FLINT_JSON [sigma]

Both servers: a flat world, RCON on, offline mode, nobody online.

Scenes: `player` (killed by a player's bare hand), `looting` (by a player with a Looting III
sword), `alone` (by nobody), `burning` (by a player while on fire), `gear` (a golden sword and an
iron helmet put on them first), `baby` (babies, where there are any), `fire_aspect` (by a player
with a Fire Aspect sword), `lightning` (by nobody, of lightning).
"""
import collections, json, os, re, select, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from behave_sweep import SETUP, compare, wait_ticks
from entity_run import Rcon
from mob_sweep import types
from push_sweep import Pusher

ME = "Looter0"
MOBS = "@e[type=!player,type=!marker]"
BY_PLAYER = f"execute as @e[tag=m] run damage @s 100000 minecraft:player_attack by {ME}"
SCENES = {
    "player": ([], BY_PLAYER),
    "looting": ([], BY_PLAYER),
    "alone": ([], "execute as @e[tag=m] run damage @s 100000 minecraft:generic"),
    "burning": (["execute as @e[tag=m] run data merge entity @s {Fire:200s}"], BY_PLAYER),
    "gear": (["item replace entity @e[tag=m] weapon.mainhand with golden_sword", "item replace entity @e[tag=m] armor.head with iron_helmet"], BY_PLAYER),
    "baby": (["execute as @e[tag=m] run data merge entity @s {Age:-24000,IsBaby:1b}"], BY_PLAYER),
    "fire_aspect": ([], BY_PLAYER),
    "lightning": ([], "execute as @e[tag=m] run damage @s 100000 minecraft:lightning_bolt"),
}
SWORDS = {"looting": "iron_sword[enchantments={looting:3}]", "fire_aspect": "iron_sword[enchantments={fire_aspect:2}]"}
# The dragon dies in its own way.
SKIP = ("player", "armor_stand", "mannequin", "ender_dragon")
CROWD = 100


class Console(Rcon):
    """Long answers come in pieces of 4096 bytes."""

    def cmd(self, text, kind=2):
        said = piece = super().cmd(text, kind)
        # (One that ends with a full piece is not told from the others: hence the half second.)
        while len(piece.encode()) == 4096 and select.select([self.s], [], [], 0.5)[0]:
            n = int.from_bytes(self._read(4), "little")
            piece = self._read(n)[8:-2].decode(errors="replace")
            said += piece
        return said


def crowd_dies(r, kind, scene):
    """The remains of a hundred of a kind."""
    before, blow = SCENES[scene]
    r.cmd(f"execute at @e[type=marker] run summon {kind} ~ ~ ~")
    r.cmd(f"tag {MOBS} add m")
    for c in before:
        r.cmd(c)
    r.cmd(blow)
    row = collections.Counter()
    for item in re.findall(r"entity data: (\{.*?\})(?=[^{}]*has the following|\s*$)", r.cmd("execute as @e[type=item] run data get entity @s Item")):
        name, count = re.search(r'id: "minecraft:(\w+)"', item)[1], re.search(r"count: (\d+)", item)
        row[name] += int(count[1]) if count else 1
        row["stacks of " + name] += 1
    r.cmd("scoreboard players set #xp loot 0")
    for c in ["store result score @s loot run data get entity @s Value", "store result score @s count run data get entity @s Count",
              "run scoreboard players operation @s loot *= @s count", "run scoreboard players operation #xp loot += @s loot"]:
        r.cmd(f"execute as @e[type=experience_orb] {c}")
    row["experience"] = int(re.search(r"has (-?\d+)", r.cmd("scoreboard players get #xp loot"))[1])
    # Cubes fall apart into smaller ones.
    for _ in range(9):
        r.cmd(f"kill {MOBS}")
        wait_ticks(r, 22)
        if "failed" in r.cmd(f"execute if entity {MOBS}"):
            return dict(row)
    raise RuntimeError(f"{kind}: some do not go away")


def run(out, game, rcon, password, scenes, runs, only):
    r = Console(rcon, password)
    javabot.setup("127.0.0.1", game, "/tmp/behave", {})
    me = Pusher(ME, None)
    while not (me.pos and me.id):
        time.sleep(0.05)
    for c in SETUP + ["gamerule mob_drops true", "tick freeze", f"gamemode creative {ME}", f"tp {ME} -30.5 -60 -30.5", "scoreboard objectives add loot dummy",
                      "scoreboard objectives add count dummy", "kill @e[type=!player]"]:
        r.cmd(c)
    time.sleep(1)
    for i in range(CROWD):
        r.cmd(f"summon marker {i % 10 * 2 + 0.5} -60 {i // 10 * 2 + 0.5}")
    kinds = [t for t, living in types() if living and t not in SKIP and (not only or t in only)]
    found = json.load(open(out)) if os.path.exists(out) else {}
    started = time.time()
    for scene in scenes:
        r.cmd(f"item replace entity {ME} weapon.mainhand with {SWORDS.get(scene, 'air')}")
        rows = found.setdefault(scene, {})
        for t in kinds:
            while len(rows.setdefault(t, [])) < runs:
                rows[t].append(crowd_dies(r, t, scene))
        json.dump(found, open(out, "w"))
        print(f"{scene}: {time.time() - started:.0f} s", flush=True)
    me.open = False
    for c in ["kill @e[type=!player]", "gamerule mob_drops false", "tick unfreeze"]:
        r.cmd(c)


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3], float(sys.argv[4]) if len(sys.argv) > 4 else 4)
    else:
        opts = dict(o.split("=") for o in sys.argv[6:])
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], opts["scene"].split(",") if "scene" in opts else list(SCENES), int(opts.get("runs", 5)),
            opts["mobs"].split(",") if "mobs" in opts else None)
