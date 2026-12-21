# Java end gateway test: one bot. The console puts a gateway with no exit yet (like the
# ones the dragon fight builds) in the End at 96 75 0; walking into it sends the player
# about 1024 blocks out, where a gateway leading back was just built. The beam flashes (block
# event 1, seen by a second player standing by) for a pig, not for a player. A second trip
# through the first gateway, after its cooldown, lands at the same spot (the exit is
# remembered). Prints PASS/FAIL lines. Vanilla passes it too.
#
#   python3 tools/gateway_bot.py host port outdir console_file
import sys, os, time, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import rvi, expect

host, port, out, console = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
javabot.setup(host, port, out, {})

def say(cmd):
    with open(console, 'a') as f:
        f.write(cmd + '\n')

class Bot(javabot.Client):
    def __init__(self, name):
        super().__init__(name, f'{out}/{name}')
        self.teleports = []

    def on_packet(self, pid, data):
        playing = self.state == 'play'
        super().on_packet(pid, data)
        if not playing:
            return
        if pid == 85:  # respawn
            ty, j = rvi(data, 0); ln, j = rvi(data, j)
            self.events.append(('respawn', data[j:j + ln].decode()))
        elif pid == 74:  # position
            self.teleports.append(list(self.pos))

    def wait_for(self, test, secs):
        start = len(self.events)
        end = time.time() + secs
        while time.time() < end:
            self.pump(0.05)
            for e in self.events[start:]:
                if test(e):
                    return e
        return None

    def wait_teleport(self, secs):
        n = len(self.teleports)
        end = time.time() + secs
        while time.time() < end and len(self.teleports) == n:
            self.pump(0.05)
        return self.teleports[n] if len(self.teleports) > n else None

def join(name):
    c = Bot(name)
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.5)
    return c

ok = True
b = join('Gater')
w = join('Watcher')
for bot in (b, w):
    say(f'execute in minecraft:overworld run tp {bot.name} 0.5 -60 0.5')
say('execute in minecraft:the_end run forceload add 88 -8 100 8')
b.pump(1.0); w.pump(1.0)
b.events.clear()
say('execute in minecraft:the_end run fill 88 74 -4 100 74 6 minecraft:end_stone')
say('execute in minecraft:the_end run setblock 96 75 0 minecraft:air')
say('execute in minecraft:the_end run tp Gater 96.5 75 4.5')
say('execute in minecraft:the_end run tp Watcher 92.5 75 0.5')
r = b.wait_for(lambda e: e[0] == 'respawn', 6)
ok &= expect(r is not None and r[1] == 'minecraft:the_end', f'in the End ({r})')
w.pump(2.5)
b.pump(0.5)
say('execute in minecraft:the_end run setblock 96 75 0 minecraft:end_gateway')
b.pump(0.5)
gw = (96, 75, 0)
ok &= expect(any(e[0] == 'block_update' and e[1] == gw for e in b.events), 'the gateway block appears')
b.events.clear()
w.pump(0.2); w.events.clear()

# Trip one: the far gateway is found or built.
b.move(96.5, 75.0, 0.5)
t0 = time.time()
first = b.wait_teleport(15)
took = time.time() - t0
b.pump(0.5)
ok &= expect(first is not None and first[0] > 700 and abs(first[2]) < 48, f'walking in sends the player about 1024 blocks out along +x ({first}, {took:.1f} s)')
w.pump(0.5)
ok &= expect(not any(e[0] == 'block_event' and e[1] == gw for e in w.events), 'its beam does not flash for a player standing by (vanilla: only for things less than a block high)')
say('execute in minecraft:the_end run summon pig 96.5 75 0.5 {NoAI:1b}')
w.pump(4)
ok &= expect(any(e[0] == 'block_event' and e[1] == gw and e[2] == 1 for e in w.events), 'but does for a pig (block event 1)')
ok &= expect(not any(e[0] == 'respawn' for e in b.events), 'without changing dimension')
b.pump(2.0); w.pump(0.1)

# Trip two, after the cooldown: the same spot.
say('execute in minecraft:the_end run tp Gater 96.5 75 4.5')
b.wait_teleport(4)
b.pump(2.5)
b.events.clear()
b.move(96.5, 75.0, 0.5)
second = b.wait_teleport(6)
ok &= expect(second is not None and first is not None and [round(v, 3) for v in second] == [round(v, 3) for v in first], f'a second trip lands at the same spot ({second})')
w.pump(0.2)
print('ALL PASS' if ok else 'SOME FAILED')
