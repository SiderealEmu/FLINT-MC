# Java dimension test: two bots on a normal world; the console (a file the server reads as
# stdin) sends them between the overworld, the Nether and the End. Checks the login's
# dimension list, Respawn packets, chunks of the new dimension, who sees whom, chat across
# dimensions, and dying in the Nether. Prints PASS/FAIL lines; captures go to outdir for
# tools/validator (`--chunk <capture> 16` decodes a Nether or End chunk).
#
#   python3 tools/dimension_bot.py host port outdir console_file
import sys, os, time, struct
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, st, expect

host, port, out, console = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
javabot.setup(host, port, out, {})

def say(cmd):
    with open(console, 'a') as f:
        f.write(cmd + '\n')

class Bot(javabot.Client):
    def __init__(self, name):
        super().__init__(name, f'{out}/{name}')
        self.dims = []
        self.chunks = []      # (seq, x, z) of level chunks since the last respawn
        self.respawns = []    # (dimension type id, name, keep)
        self.chat = []

    def on_packet(self, pid, data):
        super().on_packet(pid, data)
        if self.state != 'play':
            return
        if pid == 51:  # login: entity id, hardcore, dimension names...
            n, j = rvi(data, 5)
            for _ in range(n):
                ln, j = rvi(data, j); self.dims.append(data[j:j+ln].decode()); j += ln
        elif pid == 85:  # respawn
            ty, j = rvi(data, 0); ln, j = rvi(data, j)
            self.respawns.append((ty, data[j:j+ln].decode(), data[-1]))
            self.events.append(('respawn',))
            self.chunks = []
        elif pid == 47:
            x, z = struct.unpack('>ii', data[:8])
            self.chunks.append((self.seq, x, z))
        elif pid == 125:
            self.chat.append(data)

    def wait(self, secs):
        self.pump(secs)

def join(name):
    c = Bot(name)
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.5)
    return c

def both(a, b, secs):
    end = time.time() + secs
    while time.time() < end:
        a.pump(0.05); b.pump(0.05)

def sees(c, other):
    """Whether `other` was last added (true) or removed (false) on c's client."""
    state = False
    for e in c.events:
        if e[0] == 'add_entity' and e[1] == other.id: state = True
        if e[0] == 'remove' and other.id in e[1]: state = False
        if e[0] == 'respawn': state = False  # the client drops every entity
    return state

ok = True
a = join('DimA')
b = join('DimB')
both(a, b, 2)
ok &= expect(set(a.dims) == {'minecraft:overworld', 'minecraft:the_nether', 'minecraft:the_end'}, f'login lists every dimension ({a.dims})')
ok &= expect(sees(a, b) and sees(b, a), 'both see each other in the overworld')

say('execute in minecraft:the_nether run tp DimA 0.5 80 0.5')
both(a, b, 6)
r = a.respawns[-1] if a.respawns else None
ok &= expect(r is not None and r[1] == 'minecraft:the_nether' and r[2] == 3, f'Respawn into the Nether, keeping data ({r})')
ok &= expect(r is not None and r[0] == 3, 'Nether dimension type id is 3 (overworld, overworld_caves, the_end, the_nether)')
ok &= expect(a.pos and abs(a.pos[0] - 0.5) < 0.01 and abs(a.pos[1] - 80) < 0.01, f'placed at 0.5 80 0.5 ({a.pos})')
ok &= expect(len(a.chunks) >= 100, f'Nether chunks arrive after the respawn ({len(a.chunks)})')
c00 = [s for s, x, z in a.chunks if (x, z) == (0, 0)]
if c00:
    print('NETHER_CHUNK', f'{out}/DimA/{c00[0]:05d}_play_2f.bin')
ok &= expect(not sees(b, a), 'the overworld player no longer sees the traveller')
ok &= expect(not sees(a, b), 'the traveller no longer sees the overworld player')

say('say hello across dimensions')
both(a, b, 1)
ok &= expect(any(b'hello across dimensions' in m for m in a.chat) and any(b'hello across dimensions' in m for m in b.chat), '/say reaches both dimensions')

say('execute in minecraft:the_nether run tp DimB 3.5 80 3.5')
both(a, b, 6)
ok &= expect(b.respawns and b.respawns[-1][1] == 'minecraft:the_nether', 'the second bot follows into the Nether')
ok &= expect(sees(a, b) and sees(b, a), 'both see each other in the Nether')

say('execute in minecraft:the_end run tp DimA 100.5 50 0.5')
both(a, b, 6)
r = a.respawns[-1]
ok &= expect(r[1] == 'minecraft:the_end' and r[0] == 2, f'Respawn into the End ({r})')
ok &= expect(len(a.chunks) >= 100, f'End chunks arrive ({len(a.chunks)})')
c00 = [s for s, x, z in a.chunks if (x, z) == (6, 0)]
if c00:
    print('END_CHUNK', f'{out}/DimA/{c00[0]:05d}_play_2f.bin')
ok &= expect(not sees(b, a), 'the Nether player no longer sees the End traveller')

# Dying in the Nether respawns in the overworld.
say('kill DimB')
both(a, b, 1)
b.send(12, vi(0))  # client command: perform respawn
both(a, b, 5)
r = b.respawns[-1]
ok &= expect(r[1] == 'minecraft:overworld' and r[2] == 0, f'dying in the Nether respawns in the overworld, starting over ({r})')
ok &= expect(len(b.chunks) >= 100, f'overworld chunks arrive after the respawn ({len(b.chunks)})')

say('tp DimA 0.5 100 0.5')
both(a, b, 6)
ok &= expect(a.respawns[-1][1] == 'minecraft:overworld', 'the console\'s /tp brings a player back to the overworld')
ok &= expect(sees(a, b) and sees(b, a), 'both see each other in the overworld again')
print('ALL PASS' if ok else 'SOME FAILED')
