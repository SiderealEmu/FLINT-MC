#!/usr/bin/env python3
"""Compare how vanilla and Flint keep items, orbs, falling blocks and lit TNT.

usage: entity_saves.py VANILLA_RCON VANILLA_RESTART FLINT_RCON FLINT_RESTART [password]

Both servers need a flat world and RCON. Summons the same entities on both, compares what
`/data` says of them (letter for letter) and a few commands on them, saves, runs the two
restart commands, and compares again. After the restart only the counters that ran on
(ages, fuses, cooldowns) may differ: they are left out.
"""

import re, subprocess, sys, time
from entity_run import Rcon, answer

P = {"v": int(sys.argv[1]), "f": int(sys.argv[3])}
RESTART = [sys.argv[2], sys.argv[4]]
PW = sys.argv[5] if len(sys.argv) > 5 else "parity"
S = [
    'item 8204.5 -60 4.5 {Tags:["a"],NoGravity:1b,Item:{id:"minecraft:diamond_sword",count:1,components:{"minecraft:damage":7}},Age:-32768,PickupDelay:32767s,Health:3s,CustomName:"Prize",CustomNameVisible:1b,Glowing:1b,Silent:1b,data:{x:5},Owner:[I;1,2,3,4],Thrower:[I;5,6,7,8],TicksFrozen:3,UUID:[I;1,1,1,1]}',
    'experience_orb 8240.5 -60 4.5 {Tags:["b"],NoGravity:1b,Value:17s,Count:3,Age:-30000s,Invulnerable:1b,UUID:[I;1,1,1,2]}',
    'falling_block 8204.5 -40 40.5 {Tags:["c"],NoGravity:1b,BlockState:{id:"minecraft:chest",properties:{facing:"west"}},Time:-20000,DropItem:0b,CancelDrop:1b,HurtEntities:1b,FallHurtAmount:2.5f,FallHurtMax:12,TileEntityData:{CustomName:"Loot"},UUID:[I;1,1,1,3]}',
    'tnt 8240.5 -40 40.5 {Tags:["d"],NoGravity:1b,fuse:20000s,block_state:"minecraft:stone",explosion_power:1.5f,owner:[I;9,10,11,12],PortalCooldown:9000,UUID:[I;1,1,1,4]}',
    'falling_block 8208.5 -30 40.5 {Tags:["e"],NoGravity:1b,BlockState:"minecraft:anvil",Time:-20000,UUID:[I;1,1,1,5]}',
    'falling_block 8212.5 -30 40.5 {Tags:["f"],NoGravity:1b,Time:-20000,HurtEntities:1b,UUID:[I;1,1,1,6],fall_distance:3.5d}',
    'tnt 8240.5 -40 30.5 {Tags:["g"],NoGravity:1b,fuse:19000s,CustomName:{text:"Bang",color:"red"},UUID:[I;1,1,1,7]}',
    'experience_orb 8242.5 -60 9.5 {Tags:["h"],NoGravity:1b,UUID:[I;1,1,1,8]}',
    'item 8206.5 -50 9.5 {Tags:["i","j","k"],NoGravity:1b,Item:{id:"minecraft:stick"},UUID:[I;1,1,1,9],Rotation:[30f,20f],HasVisualFire:1b,PickupDelay:-5s,Health:0s}',
]
TAGS = "abcdefghi"


def each(r):
    return {t: answer(r.cmd(f"data get entity @e[tag={t},limit=1]")) for t in TAGS}


def still(s):
    return re.sub(r"(Age|Time|fuse|PortalCooldown): -?\d+", r"\1", s)


def setup(k):
    r = Rcon(P[k], PW)
    out = []
    r.cmd("tick freeze")
    r.cmd("forceload add 8192 0 8250 50")
    time.sleep(2)
    r.cmd("kill @e[type=!player]")
    r.cmd("tick step 2")
    time.sleep(0.5)
    for s in S:
        out.append(r.cmd("summon " + s))
    out.append(("nbt", each(r)))
    for c in [
        "summon item 8204 -60 4",
        'execute if entity @e[type=item,nbt={id:"minecraft:item"}]',
        'execute if entity @e[type=item,nbt={Tags:["a"]}]',
        "data get entity @e[tag=a,limit=1] id",
        "data get entity @e[tag=a,limit=1] Item",
        'summon item 8204 -60 4 {Item:{id:"minecraft:air"}}',
        "summon tnt 8204 -60 4 {UUID:[I;1,1,1,1]}",
        "damage @e[tag=d,limit=1] 3",
        "damage @e[tag=e,limit=1] 3",
        "damage @e[tag=b,limit=1] 1",
        "damage @e[tag=a,limit=1] 1",
        "data get entity @e[tag=a,limit=1] Health",
        'data merge entity @e[tag=a,limit=1] {CustomName:"Second",Age:5}',
        "data remove entity @e[tag=a,limit=1] CustomNameVisible",
        "data get entity @e[tag=a,limit=1]",
        'data merge entity @e[tag=c,limit=1] {BlockState:"minecraft:nothing",TileEntityData:{a:1}}',
        "data get entity @e[tag=c,limit=1]",
        "data remove entity @e[tag=g,limit=1] fuse",
        "data get entity @e[tag=g,limit=1]",
        "data modify entity @e[tag=g,limit=1] fuse set value 19000s",
        "data modify entity @e[tag=h,limit=1] Value set value 7",
        "data modify entity @e[tag=h,limit=1] Count set value 0",
        "data get entity @e[tag=h,limit=1]",
        "execute as @e[tag=a] run say hi",
        "tag @e[tag=i] add z",
        "tag @e[tag=i] list",
        "tag @e[tag=e] remove e",
        "execute if entity @e[tag=e]",
        "tag @e[type=falling_block,x=8208,y=-31,z=40,dx=2,dy=3,dz=2] add e",
        'execute if entity @e[nbt={CustomName:"Second"}]',
        "execute if entity @e[name=Bang]",
        "execute if entity @e[name=Second]",
    ]:
        out.append((c, r.cmd(c)))
    out.append(("nbt2", each(r)))
    out.append(r.cmd("save-all flush"))
    return out


def after(k):
    r = Rcon(P[k], PW)
    r.cmd("tick freeze")
    time.sleep(1)
    return [("after", {t: still(x) for t, x in each(r).items()}), r.cmd("execute if entity @e[type=!player]")]


def show(a, b):
    n = 0
    for x, y in zip(a, b):
        if isinstance(x, tuple) and isinstance(x[1], dict):
            for t in x[1]:
                if x[1][t] != y[1][t]:
                    n += 1
                    print("DIFF", x[0], t, "\n V", x[1][t], "\n F", y[1][t])
        elif x != y:
            n += 1
            print("DIFF\n V", x, "\n F", y)
    print(len(a), "answers,", n, "differ")


a, b = setup("v"), setup("f")
show(a, b)
for p in [subprocess.Popen(c, shell=True) for c in RESTART]:
    p.wait()
for k in "vf":
    for i in range(100):
        try:
            Rcon(P[k], PW).cmd("list")
            break
        except Exception:
            time.sleep(0.5)
time.sleep(3)
show(after("v"), after("f"))
