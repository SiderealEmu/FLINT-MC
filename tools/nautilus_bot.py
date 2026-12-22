#!/usr/bin/env python3
# Scripted Java 26.4.1 test of nautiluses and zombie nautiluses, against a creative-mode
# server on a flat world (Flint, or vanilla for comparison): taming one with pufferfish, its
# saddle, armour and screen, swimming and dashing about on it in a tank, the breath it lends
# its rider, how far it strays, feeding, drying out, and charging at whoever hurts it.
#
# Run it as horse_bot.py (they share mountlib.py):
#   python3 tools/nautilus_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mountlib import *

OWNED = 'Owner:[I;0,0,0,1]'
IRON = 'equipment:{saddle:{id:"minecraft:saddle",count:1},body:{id:"minecraft:iron_nautilus_armor",count:1}}'
MID = y + 5
ok = True


def get(tag, path):
    return data(f'@e[tag={tag},limit=1]', path)


def pos(tag):
    return nums(get(tag, 'Pos'))


def health(tag):
    return nums(get(tag, 'Health'))[0]


def hold(item, n=1):
    rcon.cmd(f'item replace entity {NAME} weapon.mainhand with {item or "air"} {n}'); a.pump(0.15)


def swim(kind, px, tag, nbt='', at=MID):
    """Summons a mob in the tank; returns its entity id."""
    before = set(kinds)
    rcon.cmd(f'summon {kind} {px} {at} {z + 0.5} {{Tags:["{tag}"],Rotation:[0f,0f]{"," if nbt else ""}{nbt}}}')
    a.pump(0.4)
    new = [e for e in kinds if e not in before and kinds[e] != ITEM_ENTITY]
    return new[0] if new else -1


def clear():
    rcon.cmd('kill @e[type=!player]'); a.pump(1.3)  # the dead lie about for a second


def place(px, py):
    rcon.cmd(f'tp {NAME} {px} {py} {z + 0.5}'); a.pump(0.3)


rcon.cmd(f'fill {x + 1} {y} {z - 6} {x + 15} {y + 12} {z + 6} glass')
rcon.cmd(f'fill {x + 2} {y} {z - 5} {x + 14} {y + 12} {z + 5} water')
a.pump(0.5)

# ---- Taming, gear and the screen.
place(x + 5.5, MID); hold(None)
c = swim('nautilus', x + 8.5, 'n', 'NoAI:1b')
interact(c)
hold('saddle'); interact(c)
ok &= expect(not rides and worn('n') == (None, None), f'a wild one takes neither riders nor saddles: {rides} {worn("n")}')
hold('cod'); interact(c)
ok &= expect(get('n', 'Owner') is None, 'and cod does not tame it')
hold('pufferfish', 64); n = len(a.events); tries = 0
while get('n', 'Owner') is None and tries < 60:
    interact(c); tries += 1
ok &= expect(get('n', 'Owner') is not None and heard('entity.nautilus.eat', n), f'pufferfish do: {"tamed" if get("n", "Owner") else "still wild"}')
hold('saddle'); n = len(a.events); interact(c)
ok &= expect(worn('n') == ('saddle', None) and heard('item.nautilus_saddle_underwater_equip', n), f'now a saddle goes on: {worn("n")}')
hold('iron_nautilus_armor'); interact(c)
ok &= expect(worn('n') == ('saddle', 'iron_nautilus_armor'), f'and armour: {worn("n")}')
hold(None); a.sneak(True); a.send(13); a.pump(0.2); interact(c, True); a.sneak(False); a.send(13); a.pump(0.2)
ok &= expect(bool(screens) and screens[-1][1:] == (0, c), f'a sneaking click opens its screen, with no chest: {screens[-1:]}')
clear(); rides.clear()

# ---- Riding.
c = swim('nautilus', x + 8.5, 'n', f'{OWNED},{IRON}')
place(x + 5.5, MID); interact(c); a.pump(0.3)
ok &= expect(bool(rides) and rides[-1] == (c, [a.id]), f'it takes a rider: {rides[-1:]}')
at, me = pos('n'), nums(data(NAME, 'Pos'))
print(f'  (seat {me[1] - at[1]:.4f} above its feet)')
fx = data(NAME, 'active_effects') or ''
ok &= expect('breath_of_the_nautilus' in fx and 'ambient: 1b' in fx, f'which lends its breath: {fx[:140]}')
at = pos('n')
for i in range(1, 11):
    steer([at[0], at[1] + 0.05 * i, at[2] + 0.2 * i]); a.pump(0.05)
a.pump(0.3)
ok &= expect(near(pos('n'), [at[0], at[1] + 0.5, at[2] + 2.0]), f'the client steers it: {pos("n")} from {at}')
n = len(a.events)
a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(JUMP) + vi(90)); a.pump(1.0)
dash = bools.get((c, 20), [])
ok &= expect(heard('entity.nautilus.dash', n) and dash[-2:] == [True, False], f'letting go of the jump key dashes: {dash}')
early = heard('entity.nautilus.dash_ready', n); a.pump(1.6)
ok &= expect(not early and heard('entity.nautilus.dash_ready', n), 'in two seconds it can again')
get_off(); a.pump(0.4)
ok &= expect(get('n', 'home_radius') == '16', f'left alone it stays within 16 blocks: {get("n", "home_radius")}')
clear()
swim('nautilus', x + 8.5, 'n', OWNED)
ok &= expect(get('n', 'home_radius') == '32', f'or 32 without a saddle: {get("n", "home_radius")}')
clear()

# ---- Feeding, and the young.
place(x + 5.5, MID); hold('cod', 8)
c = swim('nautilus', x + 8.5, 'n', f'NoAI:1b,Health:5f,{OWNED}'); interact(c)
ok &= expect(health('n') == 9.0, f'a cod mends it by four: {health("n")}')
hold('salmon_bucket'); interact(c)
ok &= expect(health('n') == 13.0, f'and one in a bucket: {health("n")}')
clear()
c = swim('nautilus', x + 8.5, 'n', 'NoAI:1b,Age:-24000'); hold('cod', 8); interact(c)
age = int(nums(get('n', 'Age'))[0])
ok &= expect(-21700 < age < -21500, f'a cod makes a young one grow: {age}')
hold(None); clear()

# ---- Its enemies, and dry land.
swim('zombie', x + 11.5, 'z', 'NoAI:1b,NoGravity:1b,equipment:{},Health:20f,attributes:[{id:"minecraft:armor",base:0.0d}]')
swim('nautilus', x + 5.5, 'n')
place(x + 20.5, y); a.pump(0.4)
rcon.cmd('damage @e[tag=n,limit=1] 1 minecraft:mob_attack by @e[tag=z,limit=1]')
for _ in range(40):
    a.pump(0.5)
    if health('z') < 20: break
ok &= expect(health('z') == 17.0, f'it charges at whoever hurt it: {health("z")}')
ok &= expect('charge_cooldown_ticks' in (get('n', 'Brain') or ''), f'and rests: {get("n", "Brain")}')
clear()
rcon.cmd(f'summon nautilus {x + 18.5} {y} {z + 0.5} {{Tags:["n"],Air:3s}}')
rcon.cmd(f'summon zombie_nautilus {x + 18.5} {y} {z + 4.5} {{Tags:["z"],Air:3s,equipment:{{body:{{id:"minecraft:iron_nautilus_armor",count:1}}}}}}')
full = health('z')
for _ in range(20):
    a.pump(0.3)
    if health('n') < 15.0: break
ok &= expect(health('n') < 15.0 and health('z') == full, f'one dries out on land, a zombie one does not: {health("n")} {health("z")}')
v = get('z', 'variant')
ok &= expect(v is not None and v.strip('"').startswith('minecraft:'), f'which has a variant: {v}')
clear()
rcon.cmd(f'fill {x + 1} {y} {z - 6} {x + 15} {y + 12} {z + 6} air')
place(x + 0.5, y)  # where the next run starts

print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
