# Scripted Java 26.4.1 test of far terrain (src/world/far.rs) against a Flint with
#
#   online_mode = false
#   level_type = "normal"
#   seed = "12345"
#   gamemode = "creative"
#   [rcon]
#   enabled = true
#   password = "test"
#   [far_terrain]
#   enabled = true
#   real_distance = 4
#   view_distance = 16
#
#   python3 tools/far_bot.py <host> <port> <out-dir> [rcon-port]
#
# Checks: a client that asks for 16 chunks gets all of the view (one chunk further, corners rounded, as vanilla); the simulation distance it is
# told is the real distance; chunks past the real distance are surface chunks (much
# smaller packets); when the player moves, the chunks that come within the real distance
# are sent again as real chunks and nothing else is; a client that asks for less than the
# real distance gets only real chunks.
import sys, os, struct, time, socket, statistics
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, vi, rvi, st

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
RCON = int(sys.argv[4]) if len(sys.argv) > 4 else 25575
javabot.setup(HOST, PORT, OUT, {})
LOGIN, CHUNK, BATCH_DONE, FORGET, RADIUS, SIM = 51, 47, 12, 39, 98, 114
REAL, VIEW = int(os.environ.get('FAR_BOT_REAL', 4)), int(os.environ.get('FAR_BOT_VIEW', 16))
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

def rcon(cmd):
    s = socket.create_connection((HOST, RCON)); s.settimeout(2)
    def pkt(i, t, body):
        b = struct.pack('<ii', i, t) + body.encode() + b'\0\0'
        s.sendall(struct.pack('<i', len(b)) + b)
    def read():
        n = struct.unpack('<i', s.recv(4))[0]; d = b''
        while len(d) < n: d += s.recv(n - len(d))
        return d[8:-2].decode()
    pkt(1, 3, 'test'); read()
    pkt(2, 2, cmd); out = read(); s.close()
    return out

class Bot(javabot.Client):
    def __init__(self, name, view):
        self.view = view
        self.size = {}; self.times = {}; self.login = None; self.sim = []; self.radius = []; self.wire = 0
        super().__init__(name, f'{OUT}/{name}')

    def pump(self, secs):
        # Like javabot's, without writing every chunk packet to disk.
        end = time.time() + secs
        while time.time() < end:
            try:
                d = self.sock.recv(1 << 16)
                if not d: raise EOFError
                self.buf += d; self.wire += len(d)
            except socket.timeout:
                pass
            for pid, data in self.frames():
                self.on_packet(pid, data)

    def on_packet(self, pid, data):
        if self.state == 'config' and pid == 3:
            # locale, view distance, chat mode, chat colours, skin parts, main hand, text
            # filtering, allow listing, particle status
            self.send(0, st('en_us') + struct.pack('b', self.view) + vi(0) + b'\x01' + b'\x7f' + vi(1) + b'\x00' + b'\x01' + vi(0))
        if self.state == 'play':
            if pid == LOGIN:
                j = 5; n, j = rvi(data, j)
                for _ in range(n):
                    ln, j = rvi(data, j); j += ln
                _, j = rvi(data, j); view, j = rvi(data, j); sim, j = rvi(data, j)
                self.login = (view, sim)
            elif pid == CHUNK:
                p = struct.unpack('>ii', data[:8])
                self.size[p] = len(data); self.times[p] = self.times.get(p, 0) + 1
            elif pid == FORGET:
                z, x = struct.unpack('>ii', data[:8]); self.size.pop((x, z), None); self.times.pop((x, z), None)
            elif pid == RADIUS:
                self.radius.append(rvi(data, 0)[0])
            elif pid == SIM:
                self.sim.append(rvi(data, 0)[0])
            elif pid == BATCH_DONE:
                self.send(11, struct.pack('>f', 9.0)); return
        super().on_packet(pid, data)

    def center(self):
        return (int(self.pos[0] // 16), int(self.pos[2] // 16))

    def wait_chunks(self, r, secs):
        c = self.center(); end = time.time() + secs
        want = view(c, r)
        while time.time() < end and not want <= set(self.size):
            self.pump(0.2)
        return len(want - set(self.size))

def join(name, view):
    b = Bot(name, view)
    for _ in range(200):
        b.pump(0.05)
        if b.pos and b.id: break
    return b

def seen(p, c, r):
    """Whether vanilla sends chunk p to a player in chunk c with view distance r (`ChunkTrackingView`)."""
    return max(0, abs(p[0] - c[0]) - 2) ** 2 + max(0, abs(p[1] - c[1]) - 2) ** 2 < r * r

def view(c, r): return {(x, z) for x in range(c[0] - r - 1, c[0] + r + 2) for z in range(c[1] - r - 1, c[1] + r + 2) if seen((x, z), c, r)}

t = time.time()
a = join('FarA', VIEW)
check(a.login == (VIEW, REAL), f'login names view distance {VIEW} and simulation distance {REAL} (got {a.login})')
missing = a.wait_chunks(VIEW, 240)
print(f'  {len(a.size)} chunks after {time.time() - t:.1f} s, {a.wire / 1e6:.1f} MB on the wire')
if os.environ.get('FAR_BOT_MEASURE'):
    # Only the numbers (for comparing with a server that has far terrain off).
    sys.exit(0)
check(missing == 0, f'all {len(view(a.center(), VIEW))} chunks of the view arrive ({missing} missing)')
c0 = a.center()
near = [s for p, s in a.size.items() if seen(p, c0, REAL)]
far = [s for p, s in a.size.items() if not seen(p, c0, REAL)]
mn, mf = statistics.median(near), statistics.median(far)
print(f'  packet size: real chunks median {mn:.0f} bytes, surface chunks median {mf:.0f} bytes; total {sum(near) + sum(far)} bytes')
check(mf < 0.6 * mn, 'chunks past the real distance are surface chunks (packets well under real ones)')
check(all(n == 1 for n in a.times.values()), 'every chunk is sent once while the player stands still')

# Move 5 chunks east: the chunks that are near now get their real chunk.
x, y, z = a.pos
rcon(f'tp FarA {x + 80:.1f} {y + 60:.1f} {z:.1f}')
a.pump(1.0)
c1 = a.center()
check(c1 == (c0[0] + 5, c0[1]), f'teleported 5 chunks east ({c0} -> {c1})')
missing = a.wait_chunks(VIEW, 120)
a.pump(3.0)
check(missing == 0, f'the view around the new place is complete ({missing} missing)')
newly_near = [p for p in a.size if seen(p, c1, REAL) and not seen(p, c0, REAL)]
others = [p for p in a.size if not (seen(p, c1, REAL) and not seen(p, c0, REAL))]
end = time.time() + 60
while time.time() < end and not all(a.times[p] == 2 for p in newly_near):
    a.pump(0.2)
check(len(newly_near) == len(view(c1, REAL) - view(c0, REAL)) and all(a.times[p] == 2 for p in newly_near), f'the {len(newly_near)} chunks that came within the real distance were sent again')
check(all(a.times[p] == 1 for p in others), 'no other chunk was sent twice')
grown = sum(1 for p in newly_near if a.size[p] > mf * 1.3)
check(grown >= len(newly_near) * 0.8, f'and they are real chunks now ({grown} of {len(newly_near)} packets grew)')
check(set(a.size) == view(c1, VIEW), f'chunks left behind were forgotten ({len(a.size)} held)')

# A client that asks for less than the real distance sees only real chunks.
b = join('FarB', 3)
check(b.login == (3, 3), f'a client asking for 3 gets view 3, simulation 3 (got {b.login})')
missing = b.wait_chunks(3, 120)
check(missing == 0 and len(b.size) == 81, f'and its 81 chunks ({len(b.size)} held, {missing} missing)')
print('RESULT', 'PASS' if ok else 'FAIL')
sys.exit(0 if ok else 1)
