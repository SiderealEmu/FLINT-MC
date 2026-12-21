#!/usr/bin/env python3
"""Melee by the combat rules, played by two Java clients.

    combat_bot.py ops                 prints the ops.json the test server needs
    combat_bot.py HOST PORT OUTDIR    plays the fights and prints one line each

The server: flat survival world, online_mode = false, spawn_protection = 0, the default
[combat] rules ("java"). The same fights are played by two Bedrock clients in
tools/bedrock_diff (scenario pvpj): with the default rules both must print the same
numbers, which is what "Java and Bedrock players feel the same" means. docs/combat.md has
the table.
"""
import hashlib, json, struct, sys, time, uuid
import javabot
from javabot import vi, rvi, st

ATTACK, PUNCH, PLAYER_COMMAND, CHAT_COMMAND, MOVE_POS_ROT = 1, 46, 42, 7, 31
SET_ENTITY_MOTION, SET_ACTION_BAR_TEXT = 104, 90
NAMES = ('JStriker', 'JTarget')

def offline_uuid(name):
    h = bytearray(hashlib.md5(('OfflinePlayer:' + name).encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

def lp_vec3(d, j):
    """A 26.x LpVec3: one zero byte, or three 15-bit numbers and a scale."""
    if d[j] == 0:
        return (0.0, 0.0, 0.0)
    v = d[j] | d[j + 1] << 8 | struct.unpack('>I', d[j + 2:j + 6])[0] << 16
    scale = v & 3
    if v & 4:
        more, _ = rvi(d, j + 6)
        scale |= more << 2
    part = lambda sh: (((v >> sh) & 32767) / 32766.0 * 2.0 - 1.0) * scale
    return (part(3), part(18), part(33))

class Bot(javabot.Client):
    def __init__(self, name, out):
        super().__init__(name, out)
        self.sock.settimeout(0.005)   # the fights are timed in ticks
        self.pushes = []
        self.bars = 0

    def on_packet(self, pid, data):
        if self.state == 'play':
            if pid == SET_ENTITY_MOTION:
                eid, j = rvi(data, 0)
                if eid == self.id:
                    self.pushes.append(lp_vec3(data, j))
            elif pid == SET_ACTION_BAR_TEXT:
                self.bars += 1
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.25):
        self.send(CHAT_COMMAND, st(cmd))
        self.pump(secs)

    def stand(self, x, y, z, yaw):
        self.pos = [x, y, z]
        self.send(MOVE_POS_ROT, struct.pack('>dddffB', x, y, z, yaw, 0.0, 1))
        self.send(13)

    def ticks(self, n):
        self.pump(n * 0.05)

    def sprint(self, on):
        self.send(PLAYER_COMMAND, vi(self.id) + vi(1 if on else 2) + vi(0))

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid(n), 'name': n, 'level': 4, 'bypassesPlayerLimit': False} for n in NAMES], indent=2))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    a, v = Bot(NAMES[0], f'{out}/{NAMES[0]}'), Bot(NAMES[1], f'{out}/{NAMES[1]}')
    for _ in range(100):
        a.pump(0.05); v.pump(0.05)
        if a.pos and a.id and v.pos and v.id: break
    a.pump(1.7); v.pump(1.7)   # the 3 seconds of protection after joining
    a.run('gamerule natural_health_regeneration false')
    a.run('gamerule pvp true')
    # Nothing else may hit or push the two (a flat world is full of slimes).
    a.run('gamerule spawn_mobs false')
    a.run('kill @e[type=!player]')
    a.run(f'clear {NAMES[0]}')
    x, y, z = 420.5, -60.0, 320.5

    def both(secs):
        end = time.time() + secs
        while time.time() < end:
            a.pump(0.02); v.pump(0.02)

    def ready(gap):
        """Heal the victim and stand both still, the attacker looking south at it."""
        a.run(f'effect give {NAMES[1]} instant_health 1 10 true', 0.05)
        a.run(f'tp {NAMES[0]} {x} {y} {z} 0 0', 0.05)
        a.run(f'tp {NAMES[1]} {x} {y} {z + gap} 180 0', 0.05)
        both(0.5)
        a.stand(x, y, z, 0.0); v.stand(x, y, z + gap, 180.0)
        both(1.6)   # the attack recharges, the victim can be hurt again

    def hit(wait=12):
        before = v.health
        n = len(v.pushes)
        a.send(ATTACK, vi(v.id)); a.send(PUNCH)   # the 26.4 client: attack, then punch
        end = time.time() + wait * 0.05
        while time.time() < end:
            a.pump(0.01); v.pump(0.01)
        push = 'none' if len(v.pushes) == n else '%.2f %.2f %.2f' % v.pushes[n]
        return 'damage %.2f push %s' % (before - v.health, push)

    def arm(item):
        a.run(f'clear {NAMES[0]}', 0.1)
        a.run(f'give {NAMES[0]} {item}', 0.3)

    lines = []
    def line(name, got):
        lines.append(f'{name}: {got}')
        print(f'  {name}: {got}', flush=True)

    ready(2)
    line('fist', hit())
    arm('iron_sword')
    ready(2)
    line('iron sword, recharged', hit())
    ready(2)
    first = hit(10)
    # Not recharged yet (an iron sword needs 12.5 ticks): 4.59 after 10 ticks, 5.26 after 11.
    line('iron sword again 10 ticks later', first + ' | ' + hit())
    ready(2)
    a.sprint(True); a.ticks(2)
    line('iron sword while sprinting', hit())
    a.sprint(False)
    ready(2)
    # A hop: up, then on the way down (off the ground and falling).
    for dy in (0.42, 0.75, 1.0, 1.17, 1.25, 1.17, 1.02, 0.78):
        a.send(MOVE_POS_ROT, struct.pack('>dddffB', x, y + dy, z, 0.0, 0.0, 0)); a.send(13); a.ticks(1)
    line('iron sword while falling', hit())
    a.stand(x, y, z, 0.0)
    arm('iron_sword[enchantments={knockback:2}]')
    ready(2)
    line('iron sword with knockback 2', hit())
    ok = a.bars == 0
    print(f'  {"ok  " if ok else "FAIL"} no server-drawn cooldown meter for Java clients ({a.bars} action bar texts)')
    with open(f'{out}/combat_java.txt', 'w') as f:
        f.write('\n'.join(lines) + '\n')
    sys.exit(0 if ok else 1)

if __name__ == '__main__':
    main()
