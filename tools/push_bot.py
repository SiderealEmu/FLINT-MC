#!/usr/bin/env python3
# Scripted Java 26.4.1 test of how hits and harm move a player, against a creative-mode server on
# a flat world (Flint, or vanilla for comparison): the speed the server sends the victim after
# each kind of damage, a zombie's blow, an arrow and a real fall, and after another player's hit
# while it stands, jumps, falls, floats in water or climbs. The bot does not move from it.
#
# The server needs RCON:
#   python3 tools/push_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, socket, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from combat_bot import Bot
from javabot import expect, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
ATTACK, SWING = 1, 46
javabot.setup(HOST, PORT, OUT, {})


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b'\0\0'
        self.s.sendall(struct.pack('<iii', len(body) + 8, self.id, kind) + body)
        n = struct.unpack('<i', self._read(4))[0]
        return self._read(n)[8:-2].decode(errors='replace')

    def _read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b


rcon = Rcon(RPORT, RPASS)


def join(name):
    b, t = Bot(name, OUT), time.time()
    while b.state != 'play' or not getattr(b, 'id', None):
        b.pump(0.05)
        if time.time() - t > 20: raise SystemExit(f'{name} could not join')
    b.pump(0.5)
    return b


a, v = join('Hitter'), join('Victim')
X, Y, Z = 80, -60, 40
G = -0.0784  # what gravity leaves somebody who stands
for rule in ('spawn_mobs', 'natural_health_regeneration', 'advance_time'):
    rcon.cmd(f'gamerule {rule} false')
for name in ('Hitter', 'Victim'):
    rcon.cmd(f'gamemode survival {name}')
rcon.cmd('gamerule fall_damage true')
rcon.cmd('time set midnight')
# A flat world is full of slimes, and one that is killed leaves smaller ones: this takes all.
rcon.cmd('difficulty peaceful'); time.sleep(0.3)
rcon.cmd('kill @e[type=!player]')
rcon.cmd('difficulty normal')


def pump(secs):
    end = time.time() + secs
    while time.time() < end:
        a.pump(0.004); v.pump(0.004)


def clear():
    rcon.cmd(f'fill {X-5} {Y} {Z-5} {X+5} {Y+8} {Z+5} air')


def stand(secs):
    for _ in range(int(secs * 20)):
        v.move(X + 0.5, Y, Z + 2.5, ground=True); pump(0.05)


def fresh(hitter=True):
    """The victim stands two blocks south of the hitter, in good health."""
    rcon.cmd('effect give Victim instant_health 1 10 true')
    rcon.cmd(f'tp Hitter {X}.5 {Y} {Z if hitter else Z - 20}.5 0 0')
    rcon.cmd(f'tp Victim {X}.5 {Y} {Z+2}.5 0 0')
    stand(0.7); v.pushes.clear()


def fell(height):
    """Where a player is, tick by tick, that falls `height` blocks."""
    ys, vy = [height], 0.0
    while ys[-1] > 0:
        vy = (vy - 0.08) * 0.98
        ys.append(max(0.0, ys[-1] + vy))
    return ys


ok = True


def check(what, ups, flat=0.4, times=1):
    """The victim was sent `times` pushes, `flat` away from the hitter and one of `ups` up."""
    global ok
    got = [tuple(round(c, 4) for c in p) for p in v.pushes]
    good = len(got) >= times if times > 1 else len(got) == times
    good &= all(abs(p[2] - flat) < 0.001 and abs(p[0]) < 0.001 and any(abs(p[1] - u) < 0.001 for u in ups) for p in got)
    ok &= expect(good, f'{what}: {got}')


clear(); pump(0.5)
print('every kind of harm')
STOP, PUSH, NOTHING = dict(ups=[G], flat=0.0), dict(ups=[0.3608]), dict(ups=[], times=0)
for kind, want in (
    ('on_fire', STOP), ('generic', STOP), ('magic', STOP), ('starve', STOP), ('cactus', STOP), ('fall', STOP), ('wither', STOP), ('explosion by Hitter', STOP),
    ('drown', NOTHING),
    ('mob_attack by Hitter', PUSH), (f'mob_attack at {X}.5 {Y} {Z}.5', PUSH), ('indirect_magic by Hitter', PUSH), ('thorns by Hitter', PUSH), ('arrow by Hitter', PUSH),
):
    fresh(); rcon.cmd(f'damage Victim 1 minecraft:{kind}'); stand(0.3); check(kind, **want)
fresh(); rcon.cmd('damage Victim 1 minecraft:mob_attack'); stand(0.3)
got = v.pushes[-1] if v.pushes else (0.0, 0.0, 0.0)
ok &= expect(len(v.pushes) == 1 and abs(got[1] - 0.3608) < 0.001 and abs((got[0] ** 2 + got[2] ** 2) ** 0.5 - 0.4) < 0.001, f'mob_attack from nowhere, any way: {got}')

print('mobs, arrows, falls')
fresh(hitter=False)
rcon.cmd(f'summon zombie {X}.5 {Y} {Z+1}.7 {{attributes:[{{id:"movement_speed",base:0}}],IsBaby:0b,equipment:{{head:{{id:"stone_button"}}}}}}')
stand(2.5); check("a zombie's blows", [0.3608], times=2)
rcon.cmd('kill @e[type=!player]')
fresh(hitter=False); rcon.cmd(f'summon arrow {X}.5 {Y+1} {Z}.0 {{Motion:[0.0,0.0,1.0],damage:1.0}}'); stand(0.6); check('an arrow', [0.3608])
fresh()
for i, y in enumerate(fell(5.0)):
    v.move(X + 0.5, Y + y, Z + 2.5, ground=y <= 0); pump(0.05)
stand(0.3); check('a fall of five blocks', [G], flat=0.0)
rcon.cmd('difficulty peaceful')


def play(what, path, at, ground, ups):
    """Hits the victim just after step `at` of its way (heights, one a tick)."""
    fresh(); t = time.time()
    for i, y in enumerate(path):
        v.move(X + 0.5, Y + y, Z + 2.5, ground=ground(i))
        if i == at:
            pump(0.012); a.send(SWING); a.send(ATTACK, vi(v.id))
        t += 0.05; pump(max(0.0, t - time.time()))
    pump(0.2); check(what, ups)


print('hits by a player')
play('standing', [0.0] * 14, 8, lambda i: True, [0.3608])
# A jump leaves 0.42, then what gravity makes of it; which tick the hit falls in is a matter
# of luck.
speeds = [0.42]
for _ in range(14): speeds.append((speeds[-1] - 0.08) * 0.98)
jump = [0.0]
for s in speeds:
    if jump[-1] + s <= 0: break
    jump.append(jump[-1] + s)
n = len(jump)
for at in (2, 5, 9):
    play(f'jumping, step {at}', jump + [0.0] * 5, at, lambda i: i == 0 or i >= n, speeds[at - 1:at + 2] + [speeds[at - 2]])
play('just landed', jump + [0.0] * 5, n + 1, lambda i: i == 0 or i >= n, [0.3608])
rcon.cmd(f'fill {X-2} {Y} {Z+1} {X+2} {Y+2} {Z+3} glass'); rcon.cmd(f'fill {X-1} {Y} {Z+2} {X+1} {Y+2} {Z+2} water')
play('standing in water', [0.0] * 20, 14, lambda i: True, [0.3975])
sinking = [0.0]
for _ in range(20): sinking.append(sinking[-1] * 0.8 - 0.005)
play('floating in water', [0.5] * 20, 14, lambda i: False, sinking[1:])
clear()
rcon.cmd(f'fill {X} {Y} {Z+3} {X} {Y+5} {Z+3} stone'); rcon.cmd(f'fill {X} {Y} {Z+2} {X} {Y+5} {Z+2} ladder[facing=north]')
play('up a ladder', [i * 0.1176 for i in range(16)], 10, lambda i: False, [-0.2254])
clear()
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
