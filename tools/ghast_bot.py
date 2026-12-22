#!/usr/bin/env python3
# Scripted Java 26.4.1 test of happy ghasts, against a creative-mode server on a flat world
# (Flint, or vanilla for comparison): harnesses on and off, four riders, flying one, how it
# holds still under a player, mending in the clouds, coming to food, boats hanging from it,
# and ghastlings.
#
# Run it as horse_bot.py (they share mountlib.py):
#   python3 tools/ghast_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mountlib import *

HOLDS, STILL = 18, 19
HARNESS = 'equipment:{body:{id:"minecraft:white_harness",count:1}}'
ok = True


def get(tag, path):
    return data(f'@e[tag={tag},limit=1]', path)


def pos(tag):
    return nums(get(tag, 'Pos'))


def spot(tag):
    """Where an entity is (a rider saves its mount's place instead)."""
    rcon.cmd(f'execute at @e[tag={tag},limit=1] run summon marker ~ ~ ~ {{Tags:["m"]}}')
    p = pos('m'); rcon.cmd('kill @e[tag=m]')
    return p


def stand(px, pz):
    rcon.cmd(f'tp {NAME} {px} {y} {pz}'); a.pump(0.3)


def clear():
    rcon.cmd('kill @e[type=!player]'); a.pump(1.3)  # the dead lie about for a second


rcon.cmd(f'fill {x - 6} {y} {z - 12} {x + 24} {y + 14} {z + 12} air')

# ---- The harness, the seats, flying.
stand(x + 0.5, z + 0.5); hold(None)
g = summon('happy_ghast', x + 4.5, z + 0.5, 'g', 'NoAI:1b')
interact(g)
ok &= expect(not rides, f'nobody rides one without a harness: {rides}')
n = len(a.events)
hold('white_harness'); interact(g)

ok &= expect(worn('g') == (None, 'white_harness') and heard('entity.happy_ghast.equip', n), f'a harness goes on: {worn("g")}')
hold(None); n = len(a.events)
interact(g)
ok &= expect(bool(rides) and rides[-1] == (g, [a.id]) and heard('entity.happy_ghast.harness_goggles_down', n), f'it takes a rider and the goggles go down: {rides[-1:]}')
rcon.cmd(f'execute at {NAME} run summon marker ~ ~ ~ {{Tags:["m"]}}')
at, me = pos('g'), pos('m'); rcon.cmd('kill @e[tag=m]')
ok &= expect(near(me, [at[0], at[1] + 3.4, at[2] + 1.7], 1e-4), f'the first sits in front: {[me[i] - at[i] for i in range(3)]}')
for i in range(3):
    rcon.cmd('summon armor_stand ~ ~ ~ {Tags:["s%d"]}' % i); rcon.cmd(f'ride @e[tag=s{i},limit=1] mount @e[tag=g,limit=1]')
a.pump(0.3)
got = [[round(v - w, 3) for v, w in zip(spot(f's{i}'), at)] for i in range(3)]
ok &= expect(len(rides[-1][1]) == 4 and got == [[-1.7, 4.0, 0.0], [0.0, 4.0, -1.7], [1.7, 4.0, 0.0]], f'three more sit around it: {got}')
get_off(); a.pump(0.3)
rcon.cmd('summon armor_stand ~ ~ ~ {Tags:["s3"]}'); rcon.cmd('ride @e[tag=s3,limit=1] mount @e[tag=g,limit=1]')
stand(x + 0.5, z + 0.5); interact(g)
ok &= expect(a.id not in rides[-1][1], f'and a fifth finds no room: {rides[-1]}')
clear()

g = summon('happy_ghast', x + 4.5, z + 0.5, 'g', HARNESS)
stand(x + 0.5, z + 0.5); interact(g)
ok &= expect(rides[-1] == (g, [a.id]), f'on a harnessed one: {rides[-1]}')
at = pos('g'); a.pump(0.3); at = pos('g')
for i in range(1, 11):
    steer([at[0], at[1] + 0.2 * i, at[2] + 0.2 * i], 0.0); a.pump(0.05)
a.pump(0.3)
ok &= expect(near(pos('g'), [at[0], at[1] + 2.0, at[2] + 2.0]), f'the client flies it: {pos("g")} from {at}')
n = len(a.events)
get_off()
top, me = pos('g'), a.pos or nums(data(NAME, 'Pos'))
me = nums(data(NAME, 'Pos'))
ok &= expect(abs(me[1] - top[1] - 4.0) < 0.01 and heard('entity.happy_ghast.harness_goggles_up', n), f'its rider gets off on top and the goggles go up: {me[1] - top[1]:.4f}')
a.pos = me[:]
a.move(*me); a.pump(1.0)
still, was = get('g', 'still_timeout'), pos('g')
a.pump(1.0)
yaw = nums(get('g', 'Rotation'))[0]
ok &= expect(still == '10' and pos('g') == was and bools.get((g, STILL), [0])[-1] == True, f'it holds still while somebody stands on it: {still}, {pos("g")} {bools.get((g, STILL))}')
ok &= expect(abs(yaw % 90) < 1e-3 or abs(yaw % 90 - 90) < 1e-3, f'square to the grid: {yaw}')
stand(x - 5.5, z - 9.5); a.pump(1.2)
ok &= expect(get('g', 'still_timeout') == '0' and bools[(g, STILL)][-1] == False, f'and drifts off when they are gone: {bools[(g, STILL)]}')
home = get('g', 'home_radius')
ok &= expect(home == '32', f'in a harness it stays within 32 blocks: {home}')
clear()

# ---- Shears, home, mending.
g = summon('happy_ghast', x + 4.5, z + 0.5, 'g', 'NoAI:1b,' + HARNESS)
stand(x + 0.5, z + 0.5); hold('shears'); n = len(a.events); interact(g)
ok &= expect(worn('g') == (None, None) and heard('entity.happy_ghast.unequip', n), f'shears take the harness off: {worn("g")}')
clear(); hold(None)
rcon.cmd(f'summon happy_ghast {x + 4.5} 191 {z + 0.5} {{Tags:["g"],Health:5f}}')
rcon.cmd(f'summon happy_ghast {x + 4.5} {y + 4} {z + 0.5} {{Tags:["low"],Health:5f}}')
a.pump(3.2)
high, low = nums(get('g', 'Health'))[0], nums(get('low', 'Health'))[0]
ok &= expect(high >= 6.0 and low == 5.0, f'in the clouds it mends quickly: {high} (below them {low})')
home = get('g', 'home_radius')
ok &= expect(home == '64', f'a bare one stays within 64 blocks: {home}')
clear()

# ---- Food, and a boat hanging from it.
stand(x + 0.5, z + 0.5); hold('white_harness')
g = summon('happy_ghast', x + 15.5, z + 0.5, 'g')
d = 99
for _ in range(16):
    a.pump(1.0); p = pos('g'); d = sum((p[i] - (x + 0.5, y, z + 0.5)[i]) ** 2 for i in range(3)) ** 0.5
    if d < 9.5: break
ok &= expect(d < 9.5, f'it comes to a harness held out to it: {d:.2f} blocks off')
hold(None); clear()
g = summon('happy_ghast', x + 8.5, z + 0.5, 'g', 'NoAI:1b,Tags:["g"],NoGravity:1b')
gu = data('@e[type=happy_ghast,limit=1]', 'UUID')
rcon.cmd(f'summon oak_boat {x + 8.5} {y} {z + 6.5} {{Tags:["b"],leash:{{UUID:{gu}}}}}')
a.pump(1.0)
ok &= expect(bools.get((g, HOLDS), [0])[-1] == True, f'a boat hangs from it by four leads: {bools.get((g, HOLDS))}')
rcon.cmd('kill @e[tag=b]'); a.pump(1.0)
ok &= expect(bools[(g, HOLDS)][-1] == False, f'until it is gone: {bools[(g, HOLDS)]}')
clear()

# ---- Ghastlings.
g = summon('happy_ghast', x + 2.5, z + 0.5, 'g', 'Age:-24000,NoAI:1b')
hold('snowball', 2); interact(g)
age = int(nums(get('g', 'Age'))[0])
ok &= expect(-21700 < age < -21500, f'a snowball makes a ghastling grow: {age}')
hold('white_harness'); interact(g)
ok &= expect(worn('g') == (None, None), f'it wears no harness: {worn("g")}')
hold(None); clear(); stand(x + 0.5, z + 0.5)
g = summon('happy_ghast', x + 13.5, z + 0.5, 'g', 'Age:-24000')
d = 99
for _ in range(16):
    a.pump(1.0); p = pos('g'); d = sum((p[i] - (x + 0.5, y + 1.62, z + 0.5)[i]) ** 2 for i in range(3)) ** 0.5
    if d < 10: break
ok &= expect(d < 10, f'it flies after a player: {d:.2f} blocks off')
rcon.cmd('data merge entity @e[tag=g,limit=1] {Age:-20}'); a.pump(2.0)
ok &= expect(get('g', 'Age') == '0' or nums(get('g', 'Age'))[0] >= 0, f'and grows up: {get("g", "Age")}')
r = get('g', 'home_radius')
ok &= expect(r == '64', f'with a wider home: {r}')
clear()

print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
