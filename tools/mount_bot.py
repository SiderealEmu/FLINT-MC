#!/usr/bin/env python3
# Scripted Java 26.4.1 test of the other animals players ride, against a creative-mode server
# on a flat world (Flint, or vanilla for comparison): pigs and striders steered with a carrot
# or a warped fungus on a stick, which spurs them on and wears out into a fishing rod; and
# camels: two seats, sitting down and getting up, dashing, feeding, the screen.
#
# Run it as horse_bot.py (they share mountlib.py):
#   python3 tools/mount_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mountlib import *

ok = True


def pos(tag):
    return nums(data(f'@e[tag={tag},limit=1]', 'Pos'))


def clear():
    rcon.cmd('kill @e[type=!player]'); a.pump(1.3)  # the dead lie about for a second


# ---- Pigs and striders with something on a stick.
for kind, stick, wear, seat in (('pig', 'carrot_on_a_stick', 7, 0.86875 - 0.6), ('strider', 'warped_fungus_on_a_stick', 1, 1.7 - 0.6)):
    stand(x + 0.5, z + 0.5); hold(None)
    p = summon(kind, x + 2.5, z + 0.5, 'p', SADDLE)
    interact(p)
    ok &= expect(rides[-1] == (p, [a.id]), f'a saddled {kind} takes a rider: {rides[-1]}')
    at = pos('p')
    # Without the stick the client has no say in where it goes.
    steer([at[0], y, at[2] + 0.4]); a.pump(0.1)
    ok &= expect(abs(pos('p')[2] - at[2] - 0.4) > 1e-6, f'an empty hand does not steer it: {pos("p")}')
    hold(stick); a.pump(0.2)
    at = pos('p')
    up = nums(data(NAME, 'Pos'))[1] - at[1]
    ok &= expect(abs(up - seat) < 1e-4, f'the rider sits {up:.5f} above its feet')
    for i in range(1, 11):
        steer([at[0], y, at[2] + 0.1 * i], 0.0); a.pump(0.05)
    a.pump(0.3)
    ok &= expect(near(pos('p'), [at[0], y, at[2] + 1.0]), f'with the {stick} the client steers it: {pos("p")} from {at}')
    rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.2)
    a.use_item(0.0, 0.0); a.pump(0.4)
    s1 = data('@e[tag=p,limit=1]', 'item_based_steering') or ''
    worn1 = data(NAME, 'SelectedItem') or ''
    ok &= expect('boosting: 1b' in s1 and f'"minecraft:damage": {wear}' in worn1, f'using it spurs the {kind} on and wears it by {wear}: {s1} {worn1}')
    rcon.cmd(f'gamemode creative {NAME}')
    get_off()
    clear()


# ---- Camels.
def ticks_of(tag):
    return int(nums(data(f'@e[tag={tag},limit=1]', 'LastPoseTick'))[0])


for kind, food, wild in (('camel', 'cactus', True), ('camel_husk', 'rabbit_foot', False)):
    now = int(nums(rcon.cmd('time query gametime'))[-1])
    stand(x + 0.5, z + 0.5); hold(None)
    c = summon(kind, x + 2.5, z + 0.5, 'c', SADDLE + f',Health:20f,LastPoseTick:{now - 60}L')  # (it will not sit down for 20 s)
    tame = data('@e[tag=c,limit=1]', 'Tame')
    ok &= expect(tame == '1b', f'a {kind} is born tame: {tame}')
    n = len(a.events)
    hold(food, 2); interact(c)
    fed = (nums(data('@e[tag=c,limit=1]', 'Health'))[0], data('@e[tag=c,limit=1]', 'InLove') not in (None, '0'))
    ok &= expect(fed == (22.0, wild) and heard(f'entity.{kind}.eat', n), f'{food} heals it by two: {fed}')
    hold(None); n = len(screens)
    interact(c, sneaking=True)
    ok &= expect([s[1:] for s in screens[n:]] == [(0, c)], f'a sneaking player opens its screen: {screens[n:]}')
    a.close(); a.pump(0.2)
    interact(c)
    ok &= expect(rides[-1] == (c, [a.id]), f'it takes a rider: {rides[-1]}')
    rcon.cmd('summon armor_stand ~ ~ ~ {Tags:["second"]}'); rcon.cmd('ride @e[tag=second,limit=1] mount @e[tag=c,limit=1]'); a.pump(0.3)
    at = pos('c')
    one, two = nums(data(NAME, 'Pos')), nums(rcon.cmd('execute as @e[tag=second] at @s run tp @s ~ ~ ~'))
    ok &= expect(abs(one[1] - at[1] - 1.4) < 1e-4, f'the first rider sits {one[1] - at[1]:.4f} above its feet')
    ok &= expect(len(rides[-1][1]) == 2, f'and a second behind: {rides[-1]}')
    rcon.cmd('kill @e[tag=second]'); a.pump(0.2)
    at = pos('c')
    for i in range(1, 6):
        steer([at[0], y, at[2] + 0.1 * i]); a.pump(0.05)
    a.pump(0.3)
    ok &= expect(near(pos('c'), [at[0], y, at[2] + 0.5]), f'the client steers it: {pos("c")} from {at}')
    n = len(a.events); dash = dashes.setdefault(c, [])
    a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(JUMP) + vi(90)); a.pump(0.7)
    ok &= expect(heard(f'entity.{kind}.dash', n) and dash == [True, False], f'letting go of the jump key dashes: {dash}')
    a.pump(3.0)
    ok &= expect(heard(f'entity.{kind}.dash_ready', n), 'in three seconds it can again')
    get_off(); clear()

    # One that has been sitting for a while: low, and a rider's push gets it up.
    now = int(nums(rcon.cmd('time query gametime'))[-1])
    c = summon(kind, x + 2.5, z + 0.5, 'c', SADDLE + f',LastPoseTick:{-(now - 200)}L')
    rcon.cmd('ride ' + NAME + ' mount @e[tag=c,limit=1]'); a.pump(0.4)
    at = pos('c'); up = nums(data(NAME, 'Pos'))[1] - at[1]
    sat = ticks_of('c')
    ok &= expect(sat < 0 and abs(up - 0.17) < 1e-4, f'the rider of a sitting one sits {up:.4f} above its feet: {sat}')
    n = len(a.events)
    keys(FORWARD); a.pump(0.6)
    up = nums(data(NAME, 'Pos'))[1] - pos('c')[1]
    stood = ticks_of('c')
    a.pump(2.6)
    up = nums(data(NAME, 'Pos'))[1] - pos('c')[1]
    # Only the rider's own client gets it up on a vanilla server, which goes on believing that
    # it sits (`Player.zza` is never set there).
    if VANILLA:
        print(f'NOTE the forward key leaves it at {stood}, the rider at {up:.4f}')
    else:
        ok &= expect(stood > 0 and heard(f'entity.{kind}.stand', n), f'the forward key gets it up: {stood}')
        ok &= expect(abs(up - 1.4) < 1e-4, f'and the rider goes up with it: {up:.4f}')
    keys(0); get_off(); clear()

# A calf is small and carries nobody.
now = int(nums(rcon.cmd('time query gametime'))[-1])
c = summon('camel', x + 2.5, z + 0.5, 'c', f'Age:-24000,LastPoseTick:{now - 60}L')
interact(c)
ok &= expect(not rides[-1][1], f'nobody rides a calf: {rides[-1]}')
hold('cactus', 1); interact(c)
age = int(nums(data('@e[tag=c,limit=1]', 'Age'))[0])
ok &= expect(-23900 < age < -23600, f'a cactus makes it grow ten seconds: {age}')
rcon.cmd('summon armor_stand ~ ~ ~ {Tags:["second"]}'); print(rcon.cmd('ride @e[tag=second,limit=1] mount @e[tag=c,limit=1]')); a.pump(0.2)
clear()

print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
