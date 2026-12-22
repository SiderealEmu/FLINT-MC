#!/usr/bin/env python3
"""How a player and mobs that touch shove each other, tick by tick, on vanilla and on Flint: the
`Motion` that mobs without AI are left with after a few ticks (they do not walk away with it).

usage: push_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD
       push_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, offline mode, nobody online.
"""
import json, os, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from behave_sweep import SETUP, Watcher, floats
from mob_sweep import Rcon

ME = "Pusher0"
TEAMS = ["team add red", "team add blue"]


def mob(kind, x, z, y=0.0, extra=""):
    return f'summon {kind} {0.5 + x} {-60 + y} {0.5 + z} {{Tags:["d"],NoAI:1b,PersistenceRequired:1b,OnGround:1b{extra}}}'


def block(name, x, z, y=0):
    return f"setblock {x} {-60 + y} {z} {name}"


# name: (does the player sneak, commands before, the mobs)
CASES = {
    "cow": (0, [], [mob("cow", 0.5, 0.1)]),
    "cow, hardly touching": (0, [], [mob("cow", 0.73, 0.2)]),
    "cow in the player": (0, [], [mob("cow", 0.05, 0.0)]),
    "cow over a head": (0, [], [mob("cow", 0.4, 0.1, 1.6)]),
    "cow over a sneaker's head": (1, [], [mob("cow", 0.4, 0.1, 1.6)]),
    "two cows": (0, [], [mob("cow", 0.5, 0.1), mob("cow", -0.4, 0.3)]),
    "cow and pig on a side": (0, [], [mob("cow", 0.5, 0.1), mob("pig", 0.3, 0.4)]),
    "mobs alone": (0, ["tp @s 0.5 -60 9.5"], [mob("cow", 0.5, 0.1), mob("pig", 0.3, 0.4), mob("sheep", 0.8, 0.0)]),
    "shulker": (0, [], [mob("shulker", 0.7, 0.0), mob("cow", 0.5, 0.1)]),
    "parrot": (0, [], [mob("parrot", 0.3, 0.1)]),
    "parrot and cow": (0, ["tp @s 0.5 -60 9.5"], [mob("parrot", 0.3, 0.1), mob("cow", 0.5, 0.1)]),
    "bat": (0, [], [mob("bat", 0.3, 0.1), mob("cow", 0.5, 0.1)]),
    "vex": (0, [], [mob("vex", 0.3, 0.1)]),
    "vex and cow": (0, ["tp @s 0.5 -60 9.5"], [mob("vex", 0.3, 0.1), mob("cow", 0.5, 0.1)]),
    "sleeping fox": (0, [], [mob("fox", 0.3, 0.1, 0, ",Sleeping:1b")]),
    "sleeping fox and cow": (0, ["tp @s 0.5 -60 9.5"], [mob("fox", 0.3, 0.1, 0, ",Sleeping:1b"), mob("cow", 0.5, 0.1)]),
    "player on a ladder": (0, [block("stone", 0, 1), block("ladder[facing=north]", 0, 0)], [mob("cow", 0.4, 0.1)]),
    "cow on a ladder": (0, [block("stone", 1, 1), block("ladder[facing=north]", 1, 0)], [mob("cow", 0.6, 0.1), mob("pig", 0.3, 0.1)]),
    "cow on a ladder alone": (0, ["tp @s 0.5 -60 9.5", block("stone", 1, 1), block("ladder[facing=north]", 1, 0)], [mob("cow", 0.6, 0.1), mob("pig", 0.3, 0.1)]),
    "climbing spider": (0, [block("stone", 2, 0)], [mob("spider", 0.7, 0.0)]),
    "ridden horse": (0, [], [mob("horse", 0.6, 0.0, 0, ',Passengers:[{id:"minecraft:pig",NoAI:1b,Tags:["d"]}]'), mob("cow", 0.6, 0.4)]),
    "ridden pig": (0, [], [mob("pig", 0.6, 0.0, 0, ',Passengers:[{id:"minecraft:chicken",NoAI:1b,Tags:["d"]}]'), mob("cow", 0.6, 0.4)]),
    "armor stand": (0, [], [mob("armor_stand", 0.3, 0.1), mob("cow", 0.5, 0.1)]),
    "baby cow": (0, [], [mob("cow", 0.4, 0.1, 0, ",Age:-24000")]),
    "small player": (0, ["attribute @s minecraft:scale base set 0.25"], [mob("cow", 0.6, 0.1), mob("pig", 0.45, 0.0)]),
    "large player": (0, ["attribute @s minecraft:scale base set 2"], [mob("cow", 0.9, 0.1), mob("pig", 1.2, 0.0)]),
    "never": (0, ["team modify red collisionRule never", "team join red @s"], [mob("cow", 0.5, 0.1), mob("pig", 0.3, 0.4)]),
    "own team": (0, ["team modify red collisionRule pushOwnTeam", "team join red @s"], [mob("cow", 0.5, 0.1), mob("pig", 0.3, 0.4), "team join red @e[tag=d,type=cow]"]),
    "other teams": (0, ["team modify red collisionRule pushOtherTeams", "team join red @s"], [mob("cow", 0.5, 0.1), mob("pig", 0.3, 0.4), "team join red @e[tag=d,type=cow]"]),
    "two teams": (0, ["team modify red collisionRule pushOtherTeams", "team modify blue collisionRule pushOwnTeam"],
                  [mob("cow", 0.5, 0.1), mob("pig", 0.3, 0.4), "team join red @e[tag=d,type=cow]", "team join blue @e[tag=d,type=pig]"]),
    # (The last one: its small ones come after it.)
    "big slime": (0, [], [mob("slime", 1.0, 0.4, 0, ",Size:3")]),
}
# Late enough for the player's motion to have settled, and two ticks apart: a player may be shoved
# out of reach and slide back in turn.
STEPS = (12, 14)
# (The dying go on shoving until the game runs, hence away with them.)
CLEAN = ["execute as @e[type=!player] run tp @s 40 -60 40", "kill @e[type=!player]", "fill -2 -60 -2 3 -57 3 air", "team empty red", "team empty blue", "team modify red collisionRule always",
         "team modify blue collisionRule always", f"attribute {ME} minecraft:scale base set 1", f"tp {ME} 0.5 -60 0.5 0 0"]


class Pusher(Watcher):
    """A client that only keeps itself in the game."""

    def on_packet(self, pid, d):
        if self.state != "play" or pid in (12, 46, 51, 74):
            javabot.Client.on_packet(self, pid, d)


def run(out, game, rcon, password):
    r = Rcon(rcon, password)
    javabot.setup("127.0.0.1", game, "/tmp/behave", {})
    me = Pusher(ME, None)
    while not (me.pos and me.id):
        time.sleep(0.05)
    for c in SETUP + TEAMS + [f"gamemode survival {ME}", "tick freeze"]:
        r.cmd(c)
    # Cubes split when they die: once more for those of an earlier run.
    for _ in range(3):
        r.cmd("kill @e[type=!player]")
        r.cmd("tick step 22")
        time.sleep(1.3)
    got = {}
    for name, (sneaks, before, mobs) in CASES.items():
        got[name] = []
        for n in STEPS:
            for c in CLEAN:
                r.cmd(c)
            me.sneak(bool(sneaks))
            for c in before:
                r.cmd(f"execute as {ME} run {c}")
            # Everything comes to rest: players tick in a frozen game too.
            time.sleep(0.4)
            for c in mobs:
                r.cmd(c)
            r.cmd(f"tick step {n}")
            time.sleep(0.05 * n + 0.1)
            answers = r.cmd("execute as @e[tag=d] run data get entity @s Motion").replace("has the following", "\nhas the following").split("\n")
            got[name].append([floats(a) for a in answers if "data: " in a])
    me.sneak(False)
    me.open = False
    for c in CLEAN + ["tick unfreeze", "gamemode creative @a"]:
        r.cmd(c)
    json.dump(got, open(out, "w"), indent=1)
    print(len(got), "cases")


def gained(steps):
    """What each mob got in the last two ticks. (All of it differs a little: vanilla ticks the players
    after the mobs, Flint before them, so a mob made between ticks is shoved half a tick earlier.)"""
    return [[round(q - p, 5) for p, q in zip(u, v)] for u, v in zip(*steps)]


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    bad = 0
    for name in a:
        x, y = gained(a[name]), gained(b[name])
        if len(x) != len(y) or any(abs(p - q) > 5e-5 for u, v in zip(x, y) for p, q in zip(u, v)):
            bad += 1
            print(f"{name}:\n   {x}\n   {y}")
    print(len(a), "cases,", bad, "differ")
    return bad


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        sys.exit(bool(compare(sys.argv[2], sys.argv[3])))
    run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5])
