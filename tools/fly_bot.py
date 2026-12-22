# Fast creative flight of Java 26.4.1 players over ground nobody has seen, with a large render
# distance: nobody may be put back ("moved too quickly!"), and the game must keep its pace.
#
#   python3 tools/fly_bot.py HOST PORT [seconds] [blocks-per-second] [view] [players] [height]
#
# The server: online_mode = false, gamemode = "creative", level_type = "normal", a new world,
# [rcon] enabled = true, password = "test" (port 25575; to start in the open air).
# A creative player who sprints and flies goes 21.8 blocks a second; a spectator far faster.
# FLY_HITCH=0.6: every 4 seconds the game of each player stands still that long and then makes
# up for it, up to 10 ticks at once, as Minecraft does when a frame takes long.
# FLY_BACK=1: turns round half way, over ground that is there already.
# Prints how often each player was put back, the longest wait for an answer to a ping of the
# game itself (a command suggestion, answered by the game loop), and the chunks received.
import collections, sys, os, struct, time, socket, threading, zlib, uuid, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from javabot import PROTO, vi, rvi, st

HOST, PORT = sys.argv[1], int(sys.argv[2])
SECS = float(sys.argv[3]) if len(sys.argv) > 3 else 60
SPEED = float(sys.argv[4]) if len(sys.argv) > 4 else 21.8
VIEW = int(sys.argv[5]) if len(sys.argv) > 5 else 32
COUNT = int(sys.argv[6]) if len(sys.argv) > 6 else 1
HEIGHT = float(sys.argv[7]) if len(sys.argv) > 7 else 220
HITCH = float(os.environ.get('FLY_HITCH', 0))
CHUNK, FORGET = 47, 39


def rcon(cmd):
    s = socket.create_connection((HOST, 25575))
    for i, t, body in ((1, 3, 'test'), (2, 2, cmd)):
        b = struct.pack('<ii', i, t) + body.encode() + b'\0\0'
        s.sendall(struct.pack('<i', len(b)) + b)
        n = struct.unpack('<i', s.recv(4, socket.MSG_WAITALL))[0]
        s.recv(n, socket.MSG_WAITALL)
    s.close()


class Flyer:
    def __init__(self, name, angle):
        self.name, self.angle = name, angle
        self.sock = socket.create_connection((HOST, PORT))
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.comp, self.state, self.lock = -1, 'login', threading.Lock()
        self.pos = None
        self.placed = []       # when the server put the player somewhere, and how far off
        self.asked = {}        # pings of the game: number -> time
        self.waits = []        # (when, how long)
        self.have = set()
        self.chunks = self.wire = 0
        self.frames = collections.Counter()  # chunks by 60th of a second
        self.gone = None
        self.send(0, vi(PROTO) + st(HOST) + struct.pack('>H', PORT) + vi(2))
        self.send(0, st(name) + uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes)
        threading.Thread(target=self.read, daemon=True).start()

    def send(self, pid, data=b''):
        body = vi(pid) + data
        if self.comp >= 0:
            body = vi(len(body)) + zlib.compress(body) if len(body) >= self.comp else vi(0) + body
        with self.lock:
            self.sock.sendall(vi(len(body)) + body)

    def read(self):
        f = self.sock.makefile('rb', 1 << 20)
        try:
            while True:
                n = shift = 0
                while True:
                    b = f.read(1)
                    if not b:
                        raise EOFError('closed')
                    n |= (b[0] & 127) << shift
                    shift += 7
                    if b[0] < 128:
                        break
                d = f.read(n)
                self.wire += n
                if self.comp >= 0:
                    whole, j = rvi(d, 0)
                    # Of a chunk only its place is of interest.
                    d = d[j:] if not whole else zlib.decompressobj().decompress(d[j:], 64) if whole > 4096 else zlib.decompress(d[j:])
                pid, j = rvi(d, 0)
                self.on(pid, d[j:])
        except (EOFError, OSError) as e:
            self.gone = self.gone or str(e)

    def on(self, pid, d):
        if self.state == 'login':
            if pid == 3:
                self.pending = rvi(d, 0)[0]
            elif pid == 2:
                self.send(3)
                if d[-1] & 2:
                    self.comp = self.pending
                self.state = 'config'
            elif pid == 0:
                self.gone = repr(d)
        elif self.state == 'config':
            if pid == 15:
                self.send(7, d)
            elif pid == 4:
                self.send(4, d)
            elif pid == 3:
                self.send(0, st('en_us') + struct.pack('b', VIEW) + vi(0) + b'\x01\x7f' + vi(1) + b'\x00\x01' + vi(0))
                self.send(3)
                self.state = 'play'
        elif pid == CHUNK:
            self.have.add(struct.unpack('>ii', d[:8]))
            self.chunks += 1
            self.frames[int(time.time() * 60)] += 1
        elif pid == FORGET:
            z, x = struct.unpack('>ii', d[:8])
            self.have.discard((x, z))
        elif pid == 12:
            self.send(11, struct.pack('>f', 20.0))
        elif pid == 46:
            self.send(28, d)
        elif pid == 16:  # command suggestions: the answer to a ping
            n, _ = rvi(d, 0)
            t = self.asked.pop(n, None)
            if t:
                self.waits.append((t, time.time() - t))
        elif pid == 74:
            n, j = rvi(d, 0)
            at = list(struct.unpack('>ddd', d[j:j + 24]))
            rel = struct.unpack('>i', d[j + 56:j + 60])[0]
            was = self.pos
            at = [v + (was[i] if was and rel >> i & 1 else 0) for i, v in enumerate(at)]
            if was:
                self.placed.append((time.time(), math.dist(at, was)))
            self.pos = at
            self.send(0, vi(n) + struct.pack('>dddff', *at, 0.0, 0.0))
            self.send(44)

    def fly(self, step):
        x, y, z = self.pos
        self.pos = to = [x + math.cos(self.angle) * step, y, z + math.sin(self.angle) * step]
        self.send(30, struct.pack('>dddB', *to, 0))
        self.send(13)


flyers = [Flyer(f'Flyer{i}', 0.3 + i * 2 * math.pi / COUNT) for i in range(COUNT)]
for f in flyers:
    while f.pos is None and not f.gone:
        time.sleep(0.05)
    f.send(40, b'\x02')  # abilities: flying
    rcon(f'tp {f.name} ~ {HEIGHT} ~')
time.sleep(2)
for f in flyers:
    f.placed.clear()
    f.frames.clear()
    f.start = f.pos
begin = turn = time.time()
n = 0
under = 0
while time.time() - begin < SECS:
    for f in flyers:
        if f.gone:
            continue
        f.fly(SPEED / 20 * (-1 if os.environ.get('FLY_BACK') and time.time() - begin > SECS / 2 else 1))
        if (int(f.pos[0] // 16), int(f.pos[2] // 16)) not in f.have:
            under += 1
        n += 1
        if n % 2 == 0:
            f.asked[n] = time.time()
            f.send(15, vi(n) + st('/gamemod'))
    turn += 0.05
    if HITCH and n % (80 * COUNT) == 0:
        time.sleep(HITCH)
        turn = max(turn, time.time() - 0.5)
    late = turn - time.time()
    if late > 0:
        time.sleep(late)
time.sleep(1)
ok = True
for f in flyers:
    now = time.time()
    waits = sorted((w for _, w in f.waits), reverse=True)
    lost = [now - t for t in f.asked.values()]
    worst = ' '.join(f'{w * 1000:.0f}' for w in waits[:8])
    way = math.dist(f.pos, f.start)
    print(f'{f.name}: put back {len(f.placed)} times, flew {way:.0f} blocks, {f.chunks} chunks ({f.wire / 1e6:.0f} MB); '
          f'game answered {len(waits)} pings, slowest ms: {worst}; unanswered {len(lost)}; '
          f'most chunks in one frame: {" ".join(str(c) for _, c in f.frames.most_common(5))}{"; GONE " + f.gone if f.gone else ""}')
    ok &= not f.placed and not f.gone
print(f'moves made over ground not sent yet: {under} of {n}')
print('RESULT', 'PASS' if ok else 'FAIL')
sys.exit(0 if ok else 1)
