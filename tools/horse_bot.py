#!/usr/bin/env python3
# Scripted Java 26.4.1 test of horses and their kin against a creative-mode server on a flat
# world (Flint, or vanilla for comparison): a rider with a calm horse tames it; saddles and
# armour go on by a click and shears take them off; the client steers a saddled horse
# (MOVE_VEHICLE) and is put back when it goes through a wall; the jump key rears it up; the
# inventory key opens its screen (MOUNT_SCREEN_OPEN) and shift-clicks fill and empty it;
# sneaking sets the rider down beside it; a donkey takes a chest and keeps what is put in;
# food heals, calms and breeds; a dispenser saddles a horse; a skeleton trap springs; and
# llamas carry chests by their strength, wear carpets, walk in caravans, spit back at whoever
# hurts them and carry no one while a trader leads them.
#
# The server needs RCON (the bot sets up mobs and reads entity data through it):
#   python3 tools/horse_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
# VANILLA_REGISTRIES (vanilla's registries.json) names the sounds a vanilla server sends.
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mountlib import *

ok = True

# ---- Taming: a wild horse with full temper gives in to the rider that sits it out.
wild = summon('horse', x + 2.5, z + 0.5, 'wild', 'Temper:100')
stand(x + 0.5, z + 0.5); hold(None)
interact(wild)
ok &= expect((wild, [a.id]) in rides, f'an empty hand gets on a wild horse: {rides}')
for _ in range(60):
    a.pump(0.5)
    if flags.get(wild, [0])[-1] & TAME: break
ok &= expect(flags.get(wild, [0])[-1] & TAME and data('@e[tag=wild,limit=1]', 'Tame') == '1b', f'riding it out tames it: {flags.get(wild)}')
ok &= expect((data('@e[tag=wild,limit=1]', 'Owner') or '') == (data(NAME, 'UUID') or 'x'), 'its owner is the rider')
get_off()
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Saddle and armour by a click, off with shears.
h = summon('horse', x + 2.5, z + 0.5, 'h', 'NoAI:1b,Tame:1b')
stand(x + 0.5, z + 0.5)
n = len(a.events)
hold('saddle'); interact(h)
ok &= expect(worn('h') == ('saddle', None) and heard('entity.horse.saddle', n), f'a saddle goes on by a click: {worn("h")}')
hold('iron_horse_armor'); interact(h)
ok &= expect(worn('h') == ('saddle', 'iron_horse_armor'), f'horse armour goes on by a click: {worn("h")}')
armor = rcon.cmd('attribute @e[tag=h,limit=1] minecraft:armor get')
ok &= expect(nums(armor)[-1:] == [5.0], f'iron horse armour gives 5 armour: {armor}')
hold('shears'); interact(h)
first = worn('h')
interact(h)
ok &= expect(first == ('saddle', None) and worn('h') == (None, None), f'shears take off the armour, then the saddle: {first} {worn("h")}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Riding: seat, steering, a refused move, rearing up, the screen, getting off.
h = summon('horse', x + 2.5, z + 0.5, 'h', 'Tame:1b,' + SADDLE)
stand(x + 0.5, z + 0.5); hold(None)
interact(h)
ok &= expect(rides[-1] == (h, [a.id]), f'an empty hand gets on: {rides[-1]}')
at = nums(data('@e[tag=h,limit=1]', 'Pos'))
sat = nums(data(NAME, 'Pos'))
ok &= expect(near(sat, [at[0], at[1] + 1.44375 - 0.6, at[2]], 1e-3), f'the rider sits on its back: {sat} on {at}')
for i in range(1, 11):
    steer([at[0], y, at[2] + 0.4 * i]); a.pump(0.05)
a.pump(0.3)
got = nums(data('@e[tag=h,limit=1]', 'Pos'))
ok &= expect(near(got, [at[0], y, at[2] + 4.0]), f'the server follows the steering client: {got}')
at = got
rcon.cmd(f'fill {x - 2} {y} {int(at[2] // 1) + 3} {x + 6} {y + 3} {int(at[2] // 1) + 3} stone'); a.pump(0.3)
pushed_back.clear()
steer([at[0], y, at[2] + 3.0]); a.pump(0.4)
got = nums(data('@e[tag=h,limit=1]', 'Pos'))
ok &= expect(len(pushed_back) == 1 and near(pushed_back[0], at) and near(got, at), f'a move into a wall is refused: {pushed_back} {got}')
rcon.cmd(f'fill {x - 2} {y} {int(at[2] // 1) + 3} {x + 6} {y + 3} {int(at[2] // 1) + 3} air')
n, before = len(a.events), len(flags.get(h, []))
a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(3) + vi(100)); a.pump(0.3)
up = [f & STANDING != 0 for f in flags.get(h, [])[before:]]
a.pump(1.5)
down = [f & STANDING != 0 for f in flags.get(h, [])[before:]]
ok &= expect(up == [True] and down == [True, False], f'a jump rears it up for a second: {up} {down}')
n = len(screens)
a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(5) + vi(0)); a.pump(0.4)
opened = screens[n:]
size = [e[2] for e in a.events if e[0] == 'set_content' and e[1] == a.window]
ok &= expect(len(opened) == 1 and opened[0][1:] == (0, h) and size[-1:] == [38], f'the inventory key opens its screen: {opened} {size}')
ok &= expect(a.slot(0) == (ITEM['saddle'], 1), f'which shows the saddle: {a.slot(0)}')
a.creative(9, 'iron_horse_armor', 1); a.pump(0.3)
a.click(2, 0, 1); a.pump(0.3)
ok &= expect(worn('h') == ('saddle', 'iron_horse_armor'), f'a shift-click puts armour on: {worn("h")}')
a.click(1, 0, 1); a.pump(0.3)
ok &= expect(worn('h') == ('saddle', None), f'and another takes it off: {worn("h")}')
a.close(); a.pump(0.2)
at = nums(data('@e[tag=h,limit=1]', 'Pos')); turn = nums(data('@e[tag=h,limit=1]', 'Rotation'))
get_off()
side = (1.396484375 + 0.6 + 1e-5) / 2
ok &= expect(rides[-1] == (h, []) and turn[0] == 0.0 and near(a.pos, [at[0] - side, y, at[2]], 1e-4), f'sneaking sets the rider down at its right side: {a.pos} beside {at} {turn}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A donkey's chest.
d = summon('donkey', x + 2.5, z + 0.5, 'd', 'NoAI:1b,Tame:1b')
stand(x + 0.5, z + 0.5)
hold('chest'); interact(d)
ok &= expect(data('@e[tag=d,limit=1]', 'ChestedHorse') == '1b', 'a chest goes onto a tame donkey')
hold('diamond', 3)
n = len(screens)
a.sneak(True); a.send(13); a.pump(0.2)
interact(d, True)
a.sneak(False); a.send(13); a.pump(0.2)
ok &= expect([s[1:] for s in screens[n:]] == [(5, d)], f'sneak-clicking opens it with five columns: {screens[n:]}')
a.click(17 + 27, 0, 1); a.pump(0.3)
a.close(); a.pump(0.2)
items = data('@e[tag=d,limit=1]', 'Items') or ''
ok &= expect('diamond' in items and 'Slot: 0b' in items and 'count: 3' in items, f'the chest keeps what is put in: {items}')
hold('iron_horse_armor'); interact(d)
ok &= expect(worn('d') == (None, None), f'donkeys wear no armour: {worn("d")}')
get_off() if rides[-1] == (d, [a.id]) else None
stand(x - 3.5, z + 0.5)  # out of reach of the drops
rcon.cmd('kill @e[tag=d]'); a.pump(1.5)
dropped = rcon.cmd('execute as @e[type=item] run data get entity @s Item.id')
ok &= expect('minecraft:chest' in dropped and 'minecraft:diamond' in dropped, f'a dead donkey drops its chest and what was in it: {dropped}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Food: it heals, calms and breeds.
w = summon('horse', x + 2.5, z + 0.5, 'w', 'NoAI:1b,Health:5f')
stand(x + 0.5, z + 0.5)
hold('wheat', 2); interact(w)
got = (nums(data('@e[tag=w,limit=1]', 'Health')), nums(data('@e[tag=w,limit=1]', 'Temper')))
ok &= expect(got == ([7.0], [3.0]), f'wheat heals two points and calms by three: {got}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)
pair = [summon('horse', x + 2.5, z + 0.5 + 2 * i, f'p{i}', 'Tame:1b') for i in range(2)]
rcon.cmd(f'fill {x + 1} {y} {z - 1} {x + 5} {y + 1} {z + 4} oak_fence outline')
stand(x + 0.5, z + 1.5)
mark = set(kinds)
hold('golden_carrot', 2)
for p in pair:
    interact(p)
for _ in range(30):
    a.pump(0.5)
    foals = [e for e in kinds if e not in mark and kinds[e] == HORSE]
    if foals: break
ok &= expect(len(foals) == 1, f'two horses fed golden carrots have a foal: {foals}')
rcon.cmd(f'fill {x + 1} {y} {z - 1} {x + 5} {y + 1} {z + 4} air')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A dispenser saddles a tame horse, not a wild one.
for tame in (0, 1):
    summon('horse', x + 4.5, z + 0.5, 's', f'NoAI:1b,Tame:{tame}b')
    rcon.cmd(f'setblock {x + 3} {y} {z + 0} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:saddle",count:1}}]}}')
    rcon.cmd(f'setblock {x + 3} {y + 1} {z + 0} redstone_block'); a.pump(0.6)
    ok &= expect(worn('s') == (('saddle' if tame else None), None), f'a dispenser {"saddles a tame horse" if tame else "leaves a wild horse alone"}: {worn("s")}')
    rcon.cmd(f'fill {x + 3} {y} {z} {x + 3} {y + 1} {z} air')
    rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Llamas: a chest as big as the llama is strong, a carpet, a ride without steering.
l = summon('llama', x + 2.5, z + 0.5, 'l', 'NoAI:1b,Tame:1b,Strength:4')
stand(x + 0.5, z + 0.5)
hold('chest'); interact(l)
hold('white_carpet'); interact(l)
ok &= expect(data('@e[tag=l,limit=1]', 'ChestedHorse') == '1b' and worn('l') == (None, 'white_carpet'), f'a llama takes a chest and a carpet: {worn("l")}')
hold('diamond', 3)
n = len(screens)
a.sneak(True); a.send(13); a.pump(0.2)
interact(l, True)
a.sneak(False); a.send(13); a.pump(0.2)
size = [e[2] for e in a.events if e[0] == 'set_content' and e[1] == a.window]
ok &= expect([s[1:] for s in screens[n:]] == [(4, l)] and size[-1:] == [2 + 12 + 36], f'its chest has a column for each point of strength: {screens[n:]} {size}')
ok &= expect(a.slot(1) == (ITEM['white_carpet'], 1), f'its screen shows the carpet: {a.slot(1)}')
a.click(14 + 27, 0, 1); a.pump(0.3)
a.close(); a.pump(0.2)
items = data('@e[tag=l,limit=1]', 'Items') or ''
ok &= expect('diamond' in items and 'Slot: 0b' in items, f'the chest keeps what is put in: {items}')
hold('saddle'); interact(l)
ok &= expect(worn('l') == (None, 'white_carpet'), f'llamas wear no saddle: {worn("l")}')
if rides[-1] != (l, [a.id]):
    hold(None); interact(l)
ok &= expect(rides[-1] == (l, [a.id]), f'a llama is ridden without a saddle: {rides[-1]}')
at, sat = nums(data('@e[tag=l,limit=1]', 'Pos')), nums(data(NAME, 'Pos'))
ok &= expect(near(sat, [at[0], at[1] + 1.37 - 0.6, at[2]], 1e-3), f'the rider sits on its back (a rider is saved at its mount\'s x and z): {sat} on {at}')
get_off()
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A caravan: llamas follow the one that is led.
rcon.cmd('time set noon')
stand(x + 0.5, z + 0.5); hold('lead')
first = summon('llama', x + 2.5, z + 0.5, 'c0', 'Tame:1b')
interact(first)
for i in (1, 2):
    summon('llama', x + 2.5 + 2 * i, z + 0.5, f'c{i}', 'Tame:1b')
a.pump(4.0)
for i in range(40):
    stand(x + 0.5, z + 0.5 + 0.25 * i)
a.pump(6.0)
line = [nums(data(f'@e[tag=c{i},limit=1]', 'Pos')) for i in range(3)]
gaps = [round(((p[0] - q[0]) ** 2 + (p[2] - q[2]) ** 2) ** 0.5, 2) for p, q in zip(line, line[1:])]
ok &= expect(all(g < 5 for g in gaps) and line[2][2] > z + 2.5, f'two llamas walk behind the led one: {line} gaps {gaps}')
stand(x + 0.5, z + 0.5)
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A trader's llama: no rides while the trader leads it.
rcon.cmd(f'summon wandering_trader {x + 4.5} {y} {z + 0.5} {{Tags:["tr"],NoAI:1b,OnGround:1b}}'); a.pump(0.4)
tl = summon('trader_llama', x + 2.5, z + 0.5, 'tl', 'NoAI:1b,Tame:1b')
rcon.cmd('execute as @e[tag=tl] run data modify entity @s leash.UUID set from entity @e[tag=tr,limit=1] UUID'); a.pump(0.6)
hold(None)
n = len(rides)
interact(tl)
held = (tl, [a.id]) not in rides[n:]
rcon.cmd('kill @e[tag=tr]'); a.pump(0.6)
hold(None)  # the lead may have been picked up
interact(tl)
ok &= expect(held and rides[-1] == (tl, [a.id]), f'a trader llama carries a player only when its trader lets go: {held} {rides[n:]}')
get_off()
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Spitting back.
rcon.cmd(f'gamemode survival {NAME}')
rcon.cmd(f'effect give {NAME} resistance infinite 1 true')
s = summon('llama', x + 5.5, z + 0.5, 's')
stand(x + 0.5, z + 0.5)
mark = set(kinds)
hp = nums(data(NAME, 'Health'))[0]
rcon.cmd(f'damage @e[tag=s,limit=1] 1 minecraft:player_attack by {NAME}')
a.pump(6.0)
spat = [e for e in kinds if e not in mark and kinds[e] == LLAMA_SPIT]
ok &= expect(len(spat) == 1, f'a hurt llama spits once: {spat}')
rcon.cmd(f'gamemode creative {NAME}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A skeleton trap: lightning, and four riders.
rcon.cmd('time set midnight')
mark = set(kinds)
summon('skeleton_horse', x + 14.5, z + 0.5, 't', 'SkeletonTrap:1b')
stand(x + 5.5, z + 0.5); a.pump(2.0)
new = [e for e in kinds if e not in mark]
horses, bones = [e for e in new if kinds[e] == SKELETON_HORSE], [e for e in new if kinds[e] == SKELETON]
ridden = sorted(v for v, ps in dict((v, ps) for v, ps in rides).items() if v in horses and len(ps) == 1 and ps[0] in bones)
ok &= expect(len(horses) == 4 and len(bones) == 4 and ridden == sorted(horses), f'a skeleton trap springs into four horsemen: {len(horses)} horses, {len(bones)} skeletons, {len(ridden)} ridden')
gear = rcon.cmd('execute as @e[type=skeleton] run data get entity @s equipment')
ok &= expect(gear.count('iron_helmet') == 4 and gear.count('minecraft:bow') == 4 and gear.count('minecraft:enchantments') >= 4, f'with enchanted helmets and bows: {gear[:300]}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
