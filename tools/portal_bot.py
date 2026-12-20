# Java portal test: one bot on a normal world. The console (a file the server reads as
# stdin) builds an obsidian frame and lights it with fire; the bot walks into the portal and
# should arrive in the Nether (creative: at once), come back to the same portal, wait out
# the delay in survival, take an end portal to the End's platform, and get the credits on
# the way out of the End. Prints PASS/FAIL lines.
#
#   python3 tools/portal_bot.py host port outdir console_file
import sys, os, time, struct
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, expect

host, port, out, console = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
javabot.setup(host, port, out, {})

def say(cmd):
    with open(console, 'a') as f:
        f.write(cmd + '\n')

class Bot(javabot.Client):
    def __init__(self, name):
        super().__init__(name, f'{out}/{name}')
        self.respawns = []    # (dimension name, keep)
        self.yaw = None

    def on_packet(self, pid, data):
        super().on_packet(pid, data)
        if self.state != 'play':
            return
        if pid == 85:  # respawn
            ty, j = rvi(data, 0); ln, j = rvi(data, j)
            self.respawns.append((data[j:j+ln].decode(), data[-1]))
            self.events.append(('respawn', data[j:j+ln].decode()))
        elif pid == 74:  # position: id, xyz, velocity, yaw, pitch
            tid, j = rvi(data, 0)
            self.yaw = struct.unpack('>f', data[j+48:j+52])[0]
        elif pid == 40:  # game event
            self.events.append(('game_event', data[0], struct.unpack('>f', data[1:5])[0]))

    def wait_for(self, what, secs):
        """Pump until an event of kind `what` arrives (after this call starts)."""
        start = len(self.events)
        end = time.time() + secs
        while time.time() < end:
            self.pump(0.05)
            for e in self.events[start:]:
                if e[0] == what:
                    return e
        return None

def join(name):
    c = Bot(name)
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.5)
    return c

ok = True
p = join('Portaler')

# A stone floor in the air above spawn, an obsidian frame on it (portal blocks at x 91..92,
# y 201..203, z -40), and fire inside it.
say('fill 88 199 -43 95 199 -37 minecraft:stone')
say('fill 90 200 -40 93 204 -40 minecraft:obsidian')
say('fill 91 201 -40 92 203 -40 minecraft:air')
say('setblock 91 201 -40 minecraft:fire')
p.pump(1.5)

# Creative: through at once.
p.move(92.0, 201.0, -39.5)
r = p.wait_for('respawn', 8)
ok &= expect(r is not None and r[1] == 'minecraft:the_nether', f'walking into the lit portal goes to the Nether ({r})')
p.pump(1.0)
ok &= expect(p.respawns and p.respawns[-1][1] == 3, f'travel keeps the player\'s data ({p.respawns[-1:]})')
ok &= expect(any(e[0] == 'level_event' and e[1] == 1032 for e in p.events), 'the portal travel sound (level event 1032) plays')
exit_pos = list(p.pos)
print('NETHER_EXIT', exit_pos)
# Nether coordinates are an eighth: the new portal is within 16 blocks of 11.5 -5.
ok &= expect(abs(exit_pos[0] - 11.5) <= 18 and abs(exit_pos[2] + 5) <= 18, f'the exit portal is near 92/8, -40/8 ({exit_pos})')

# Standing in the exit portal doesn't send the player back.
p.move(*exit_pos)
r = p.wait_for('respawn', 2)
ok &= expect(r is None, 'standing in the exit portal keeps the player in the Nether')

# Out of it, back in: home to the first portal, at the same spot.
p.move(exit_pos[0], exit_pos[1], exit_pos[2] + 3)
p.pump(1.0)
p.move(*exit_pos)
r = p.wait_for('respawn', 8)
p.pump(0.5)
ok &= expect(r is not None and r[1] == 'minecraft:overworld', f'back through: the overworld ({r})')
ok &= expect(p.pos and abs(p.pos[0] - 92.0) < 0.7 and abs(p.pos[1] - 201) < 1.3 and abs(p.pos[2] + 39.5) < 0.01, f'out of the first portal ({p.pos})')

# Survival waits 4 seconds in the portal.
p.move(92.0, 201.0, -37.5)
p.pump(1.0)
say('gamemode survival Portaler')
p.pump(0.5)
p.move(92.0, 201.0, -39.5)
r = p.wait_for('respawn', 3.0)
ok &= expect(r is None, 'survival players are still in the overworld after 3 s')
r = p.wait_for('respawn', 3.5)
ok &= expect(r is not None and r[1] == 'minecraft:the_nether', f'and in the Nether after 4 s ({r})')
say('gamemode creative Portaler')
p.pump(1.0)

# An end portal (in the overworld) leads to the End's obsidian platform, facing west.
say('execute in minecraft:overworld run setblock 96 210 -32 minecraft:end_portal')
p.pump(0.5)
say('execute in minecraft:overworld run tp Portaler 96.5 210 -29.5')
r = p.wait_for('respawn', 4)
ok &= expect(r is not None and r[1] == 'minecraft:overworld', 'the console brings the player back')
# Arrived: the portal cooldown (10 ticks) runs once the client has confirmed the teleport,
# moved, and stays out of portals.
p.pump(0.5)
p.move(96.5, 210.0, -29.5)
p.pump(1.0)
p.move(96.5, 210.0, -31.5)
r = p.wait_for('respawn', 4)
p.pump(1.0)
ok &= expect(r is not None and r[1] == 'minecraft:the_end', f'an end portal goes to the End ({r})')
ok &= expect(p.pos and [round(v, 2) for v in p.pos] == [100.5, 49.0, 0.5] and p.yaw == 90.0, f'on the platform at 100.5 49 0.5 facing west ({p.pos}, {p.yaw})')

# The first way out of the End rolls the credits; after them the player respawns.
say('execute in minecraft:the_end run setblock 100 49 0 minecraft:end_portal')
e = p.wait_for('game_event', 3)
ok &= expect(e is not None and e[1] == 4, f'the credits roll (game event 4: {e})')
p.send(12, vi(0))  # client command: perform respawn (the credits are over)
r = p.wait_for('respawn', 5)
p.pump(1.0)
ok &= expect(r is not None and r[1] == 'minecraft:overworld' and p.respawns[-1][1] == 3, f'then back to the overworld, keeping everything ({p.respawns[-1:]})')
print('ALL PASS' if ok else 'SOME FAILED')
