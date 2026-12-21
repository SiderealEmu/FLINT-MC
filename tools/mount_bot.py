#!/usr/bin/env python3
# Scripted Java 26.4.1 test of the other animals players ride, against a creative-mode server
# on a flat world (Flint, or vanilla for comparison): pigs and striders steered with a carrot
# or a warped fungus on a stick, which spurs them on and wears out into a fishing rod.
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
    rcon.cmd('kill @e[type=!player]'); a.pump(0.4)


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

print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
