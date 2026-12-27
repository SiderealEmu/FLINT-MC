# The Nether without a loading screen (src/java/stay.rs): a bot that says it is the game itself, and
# one with mods, go to the Nether and back. The first is to get no Respawn packet, the Nether's
# chunks in the heights of the Overworld, and to arrive only once there is land.
#
#   python3 tools/stay_bot.py host port outdir console_file [server process id, for a live update]
#
# The server: a new world, allow_flight = true, no resource pack, and a data pack that asks for it (the file at the top of
# src/java/stay.rs). The console is a file that the server reads as stdin.
import signal, sys, os, time, struct
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, st, expect

host, port, out, console = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
javabot.setup(host, port, out, {})
RESPAWN, CHUNK, FORGET, POSITION, LOGIN, TIME, REMOVE = 85, 47, 39, 74, 51, 113, 79

def say(cmd):
    with open(console, 'a') as f:
        f.write(cmd + '\n')

def sections(d):
    """How many sections a level chunk has."""
    n, j = rvi(d, 8)
    for _ in range(n):
        _, j = rvi(d, j); k, j = rvi(d, j); j += 8 * k
    size, j = rvi(d, j)
    end, count = j + size, 0
    while j < end:
        j += 4
        for _ in range(2):
            bits = d[j]; j += 1
            if bits == 0:
                _, j = rvi(d, j)
                continue
            if bits <= 8:
                k, j = rvi(d, j)
                for _ in range(k): _, j = rvi(d, j)
            j += 8 * -(-4096 // (64 // bits))
        count += 1
    assert j == end, 'the sections are as long as they say'
    return count

class Bot(javabot.Client):
    def __init__(self, name, brand):
        self.brand, self.said_brand, self.log = brand, False, []
        super().__init__(name, f'{out}/{name}')

    def on_packet(self, pid, data):
        if self.state == 'config' and not self.said_brand:
            self.said_brand = True
            self.send(2, st('minecraft:brand') + st(self.brand))
        super().on_packet(pid, data)
        if self.state != 'play':
            return
        if pid == CHUNK:
            self.log.append(('chunk', struct.unpack('>ii', data[:8]), sections(data)))
        elif pid == RESPAWN:
            _, j = rvi(data, 0); n, j = rvi(data, j)
            self.log.append(('respawn', data[j:j+n].decode()))
        elif pid == POSITION:
            self.log.append(('position', struct.unpack('>ddd', data[rvi(data, 0)[1]:][:24])))
        elif pid == FORGET:
            z, x = struct.unpack('>ii', data[:8]); self.log.append(('forget', (x, z)))

    def went(self, kind):
        return [e for e in self.log if e[0] == kind]

ok = True
plain, modded = Bot('Plain', 'vanilla'), Bot('Modded', 'fabric')
def both(secs):
    end = time.time() + secs
    while time.time() < end:
        plain.pump(0.05); modded.pump(0.05)
both(5)

for turn in range(2):
    for where, heights in (('minecraft:the_nether', (24, 16)), ('minecraft:overworld', (24, 24))):
        had = set()
        for e in plain.log:
            if e[0] == 'chunk': had.add(e[1])
            if e[0] == 'forget': had.discard(e[1])
        plain.log.clear(); modded.log.clear()
        for name in ('Plain', 'Modded'):
            say(f'execute in {where} run tp {name} 200.5 90 200.5')
        both(8)
        ok &= expect(not plain.went('respawn'), f'to {where}: no Respawn packet for the plain game')
        ok &= expect([e[1] for e in modded.went('respawn')] == [where], f'to {where}: one for the game with mods ({modded.went("respawn")})')
        for bot, n in zip((plain, modded), heights):
            c = bot.went('chunk')
            ok &= expect(len(c) >= 100 and all(e[2] == n for e in c), f'{bot.brand}: {len(c)} chunks of {n} sections')
        at = next((i for i, e in enumerate(plain.log) if e[0] == 'position'), None)
        before = {e[1] for e in plain.log[:at] if e[0] == 'chunk'}
        ok &= expect(at is not None and all((x, z) in before for x in (11, 12, 13) for z in (11, 12, 13)), 'it is moved once the land around it is there')
        ok &= expect(at is not None and abs(plain.log[at][1][0] - 200.5) < 0.01, 'to where it was sent')
        first = next(i for i, e in enumerate(plain.log) if e[0] == 'chunk')
        gone = {e[1] for e in plain.log[:first] if e[0] == 'forget'}
        ok &= expect(had <= gone, f'and lets go of all {len(had)} old chunks just before')

# A live update (the server's process id as a fifth argument) while the plain game stays: it hears of no other
# level, is sent the Nether anew in the same height, and still walks out without a Respawn packet.
if len(sys.argv) > 5:
    say('execute in minecraft:the_nether run tp Plain 200.5 90 200.5')
    both(8)
    plain.log.clear()
    os.kill(int(sys.argv[5]), signal.SIGHUP)
    both(15)
    c = plain.went('chunk')
    ok &= expect(not plain.went('respawn') and all(e[2] == 24 for e in c), f'an update: no Respawn packet, {len(c)} chunks of 24 sections')
    plain.log.clear()
    say('execute in minecraft:overworld run tp Plain 200.5 90 200.5')
    both(8)
    c = plain.went('chunk')
    ok &= expect(not plain.went('respawn') and len(c) >= 100 and all(e[2] == 24 for e in c), f'and out again after it: {len(c)} chunks')

print('ALL PASS' if ok else 'SOME FAILED')
