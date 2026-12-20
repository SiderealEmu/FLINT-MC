# Java ender dragon fight test: one bot in a fresh End (normal world, seed 12345,
# creative). The console sends the bot to the End above the podium, where the fight builds the exit
# podium, spawns the dragon and shows its boss bar. The bot hits the dragon's body part
# (the boss bar drops by 1.25 of 200), /kill ends the fight (portal lit, egg, first
# gateway at -92 75 -30), and four end crystals on the portal ring summon a new dragon.
# Prints PASS/FAIL lines.
#
#   python3 tools/dragon_bot.py host port outdir console_file
import sys, os, time, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import rvi, vi, expect

host, port, out, console = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
END_CRYSTAL_ITEM = 1458
DRAGON, CRYSTAL = 44, 46
END_PORTAL, DRAGON_EGG = 11615, 11625
javabot.setup(host, port, out, {'end_crystal': END_CRYSTAL_ITEM})

def say(cmd):
    with open(console, 'a') as f:
        f.write(cmd + '\n')

def end(cmd):
    say('execute in minecraft:the_end run ' + cmd)

class Bot(javabot.Client):
    def on_packet(self, pid, data):
        playing = self.state == 'play'
        super().on_packet(pid, data)
        if not playing:
            return
        if pid == 1:  # add_entity: where
            eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
            self.events.append(('add_at', eid, ty, struct.unpack('>ddd', data[j:j + 24])))
        elif pid == 85:  # respawn
            ty, j = rvi(data, 0); ln, j = rvi(data, j)
            self.events.append(('respawn', data[j:j + ln].decode()))
        elif pid == 10:  # boss_event
            op, j = rvi(data, 16)
            if op == 0:
                # name (text component), progress, color, style, flags: the tail is fixed size.
                self.events.append(('bar_add', data[-1]))
            elif op == 1:
                self.events.append(('bar_remove',))
            elif op == 2:
                self.events.append(('bar_progress', struct.unpack('>f', data[j:j + 4])[0]))

    def wait_for(self, test, secs, start=None):
        start = len(self.events) if start is None else start
        stop = time.time() + secs
        while time.time() < stop:
            self.pump(0.05)
            for e in self.events[start:]:
                if test(e):
                    return e
        return None

def join(name):
    c = Bot(name, f'{out}/{name}')
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.5)
    return c

ok = True
a = join('DragonA')
mark = len(a.events)
end(f'tp {a.name} 0.5 90 0.5')
ok &= expect(a.wait_for(lambda e: e == ('respawn', 'minecraft:the_end'), 10, mark) is not None, 'the bot is in the End')
bar = a.wait_for(lambda e: e[0] == 'bar_add', 10, mark)
ok &= expect(bar is not None and bar[1] == 6, f'the dragon boss bar shows (darken sky + boss music: {bar})')
dragon = a.wait_for(lambda e: e[0] == 'add_entity' and e[2] == DRAGON, 10, mark)
ok &= expect(dragon is not None, 'the dragon spawns')
a.pump(1.0)
crystals = {e[1] for e in a.events[mark:] if e[0] == 'add_entity' and e[2] == CRYSTAL}
ok &= expect(len(crystals) == 10, f'ten crystals on the pillars ({len(crystals)})')
did = dragon[1] if dragon else 0

# Hit the body part (dragon id + 3) right after a teleport to the dragon.
hit = None
for _ in range(5):
    m = len(a.events)
    n = len(getattr(a, 'teleports', []))
    end(f'tp {a.name} @e[type=minecraft:ender_dragon,limit=1]')
    stop = time.time() + 3
    p0 = list(a.pos)
    while time.time() < stop and a.pos == p0:
        a.pump(0.02)
    a.send(1, vi(did + 3))
    hit = a.wait_for(lambda e: e[0] == 'bar_progress' and e[1] < 0.999, 1.5, m)
    if hit:
        break
ok &= expect(hit is not None and abs(hit[1] - 198.75 / 200) < 1e-4, f'a punch on the body part costs 1.25 health ({hit})')

# /kill: the dragon goes at once; the portal lights up, the egg appears, a gateway opens.
a.move(0.5, 75, 40.5); a.pump(0.3)
m = len(a.events)
end('kill @e[type=minecraft:ender_dragon]')
ok &= expect(a.wait_for(lambda e: e[0] == 'remove' and did in e[1], 5, m) is not None, '/kill removes the dragon')
ok &= expect(a.wait_for(lambda e: e[0] == 'bar_remove', 5, m) is not None, 'the boss bar goes')
a.pump(1.0)
portal = [e[1] for e in a.events[m:] if e[0] == 'block_update' and e[2] == END_PORTAL]
egg = [e[1] for e in a.events[m:] if e[0] == 'block_update' and e[2] == DRAGON_EGG]
ok &= expect(len(portal) == 20, f'the exit portal is lit ({len(portal)} blocks)')
ok &= expect(len(egg) == 1, f'the dragon egg sits on the podium ({egg})')
xs = sorted({p[0] for p in portal}); zs = sorted({p[2] for p in portal})
cx = (xs[0] + xs[-1]) // 2 if xs else 0; cz = (zs[0] + zs[-1]) // 2 if zs else 0
y = portal[0][1] if portal else 60
log = os.path.join(os.path.dirname(console), 'server.log')
size = os.path.getsize(log)
end('execute if block -92 75 -30 minecraft:end_gateway')
time.sleep(1.0)
ok &= expect('Test passed' in open(log, errors='replace').read()[size:], 'the first gateway (seed 12345) is at -92 75 -30')

# Four crystals on the ring bring a new dragon (and its bar) back.
a.creative(36, 'end_crystal', 4); a.pump(0.3)
m = len(a.events)
for dx, dz in [(3, 0), (-3, 0), (0, 3), (0, -3)]:
    bx, bz = cx + dx, cz + dz
    a.move(bx + 0.5 + dx // 3 * 2, y + 1, bz + 0.5 + dz // 3 * 2); a.pump(0.1)
    a.look_at(bx + 0.5, y + 1, bz + 0.5)
    a.use_on(bx, y, bz, 1); a.pump(0.3)
placed = {e[1] for e in a.events[m:] if e[0] == 'add_at' and e[2] == CRYSTAL and abs(e[3][1] - (y + 1)) < 0.01}
ok &= expect(len(placed) == 4, f'four crystals on the portal ring ({len(placed)})')
gone = a.wait_for(lambda e: e[0] == 'block_update' and e[2] == 0 and e[1][1] == y, 5, m)
ok &= expect(gone is not None, 'the exit portal goes out')
a.move(cx + 0.5, 100, cz + 6.5); a.pump(0.2)
roar = a.wait_for(lambda e: e[0] == 'level_event' and e[1] == 3001, 10, m)
ok &= expect(roar is not None, 'the summoning roar')
new = a.wait_for(lambda e: e[0] == 'add_entity' and e[2] == DRAGON, 45, m)
ok &= expect(new is not None and new[1] != did, 'a new dragon is summoned')
ok &= expect(a.wait_for(lambda e: e[0] == 'bar_add', 5, m) is not None, 'its boss bar shows')
a.pump(1.0)
blown = [e for e in a.events[m:] if e[0] == 'remove' and placed & set(e[1])]
ok &= expect(len(blown) > 0, 'the summoning crystals are used up')
print('ALL PASS' if ok else 'SOME FAILED')
