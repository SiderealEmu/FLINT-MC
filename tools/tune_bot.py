# Scripted Java 26.4.1 test of device-aware tuning (src/net/tune.rs) against a Flint with
#
#   online_mode = false
#   level_type = "flat"
#   generate_structures = false
#   view_distance = 12
#   gamemode = "creative"
#   [rcon]
#   enabled = true
#   password = "test"
#
#   python3 tools/tune_bot.py <host> <port> <out-dir> [rcon-port]
#
# Checks: a client never gets more view distance than it asks for or the server allows; a
# change of its setting is answered with set_chunk_cache_radius and the missing chunks;
# chunks go out in windows the client confirms (a client that confirms slowly is never
# sent more than a window ahead, and its view distance shrinks while it can't keep up); a
# client that confirms nothing still gets all chunks; a client set to minimal particles
# gets only forced particles; a client on a slow line gets a far mob's movement in fewer
# packets, one whose game is slow in as many as anybody, and either ends with it in the right
# place; dropped items are sent only within their tracking range (6 chunks), and taken away
# again when the player walks off; a client that has ended its configuration and has yet to say
# anything is asked for nothing it would answer before it can (the real game throws itself out),
# and is asked as soon as it speaks.
import sys, os, struct, time, socket
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, vi, rvi, st

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
RCON = int(sys.argv[4]) if len(sys.argv) > 4 else 25575
javabot.setup(HOST, PORT, OUT, {})
LOGIN, CHUNK, BATCH_DONE, FORGET, RADIUS, PARTICLES = 51, 47, 12, 39, 98, 49
ADD_ENTITY, MOVE_POS, MOVE_POS_ROT, POS_SYNC, REMOVE_ENTITIES = 1, 55, 56, 36, 79
ITEM_TYPE = 74  # minecraft:item in the 26.4 entity type registry
SERVER_VIEW, WINDOW = 12, 64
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
    """A client that states its settings and can confirm chunk batches late or never."""
    def __init__(self, name, view, particles=0, ack='now'):
        self.view, self.particles, self.ack = view, particles, ack
        self.chunks = set(); self.login_view = None; self.radius = []; self.got_particles = 0
        self.unconfirmed = 0; self.max_unconfirmed = 0; self.pending_acks = []
        self.mob_pos = {}; self.mob_moves = {}; self.mob_start = {}  # entity id -> position, movement packets, first y
        self.items = {}  # dropped items the client has: entity id -> position
        super().__init__(name, f'{OUT}/{name}')

    def settings(self, view=None, particles=None):
        if view is not None: self.view = view
        if particles is not None: self.particles = particles
        # locale, view distance, chat mode, chat colours, skin parts, main hand, text
        # filtering, allow listing, particle status
        return st('en_us') + struct.pack('b', self.view) + vi(0) + b'\x01' + b'\x7f' + vi(1) + b'\x00' + b'\x01' + vi(self.particles)

    def on_packet(self, pid, data):
        if self.state == 'config' and pid == 3:
            self.send(0, self.settings())
        if self.state == 'play':
            if pid == LOGIN:
                j = 5; n, j = rvi(data, j)
                for _ in range(n):
                    ln, j = rvi(data, j); j += ln
                _, j = rvi(data, j); self.login_view, j = rvi(data, j)
            elif pid == CHUNK:
                self.chunks.add(struct.unpack('>ii', data[:8])); self.unconfirmed += 1
                self.max_unconfirmed = max(self.max_unconfirmed, self.unconfirmed)
            elif pid == FORGET:
                z, x = struct.unpack('>ii', data[:8]); self.chunks.discard((x, z))
            elif pid == RADIUS:
                self.radius.append(rvi(data, 0)[0])
            elif pid == PARTICLES:
                self.got_particles += 1
            elif pid == ADD_ENTITY:
                eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
                self.mob_pos[eid] = list(struct.unpack('>ddd', data[j:j+24])); self.mob_moves[eid] = 0
                self.mob_start[eid] = self.mob_pos[eid][1]
                if ty == ITEM_TYPE: self.items[eid] = self.mob_pos[eid]
            elif pid == REMOVE_ENTITIES:
                n, j = rvi(data, 0)
                for _ in range(n):
                    eid, j = rvi(data, j); self.items.pop(eid, None)
            elif pid in (MOVE_POS, MOVE_POS_ROT):
                eid, j = rvi(data, 0); _, j = rvi(data, j)
                if eid in self.mob_pos:
                    for k, d in enumerate(struct.unpack('>hhh', data[j:j+6])): self.mob_pos[eid][k] += d / 4096
                    self.mob_moves[eid] += 1
            elif pid == POS_SYNC:
                eid, j = rvi(data, 0); _, j = rvi(data, j)
                if eid in self.mob_pos:
                    self.mob_pos[eid] = list(struct.unpack('>ddd', data[j:j+24])); self.mob_moves[eid] += 1
            elif pid == BATCH_DONE:
                n = rvi(data, 0)[0]
                if self.ack == 'now':
                    self.unconfirmed -= n; self.send(11, struct.pack('>f', 9.0))
                elif self.ack == 'slow':
                    # A weak device: 60 ms a chunk, one batch after the other.
                    start = max(time.time(), self.pending_acks[-1][0] if self.pending_acks else 0)
                    self.pending_acks.append((start + 0.06 * n, n))
                return
        super().on_packet(pid, data)

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            super().pump(0.05)
            while self.pending_acks and self.pending_acks[0][0] <= time.time():
                _, n = self.pending_acks.pop(0)
                self.unconfirmed -= n; self.send(11, struct.pack('>f', 0.5))

def join(*a, **k):
    b = Bot(*a, **k)
    for _ in range(100):
        b.pump(0.05)
        if b.pos and b.id: break
    return b

def square(r, kept=0):
    """How many chunks vanilla sends for a view distance (`ChunkTrackingView`), and `kept` rows more."""
    n, near = r + 1 + kept, 2 + kept
    return sum(max(0, abs(x) - near) ** 2 + max(0, abs(z) - near) ** 2 < r * r for x in range(-n, n + 1) for z in range(-n, n + 1))

def pump_all(bots, secs):
    end = time.time() + secs
    while time.time() < end:
        for b in bots: b.pump(0.05)

# 1. More than the server gives: capped at the server's view distance.
wide = join('TuneWide', 32)
wide.pump(1.5)
check(wide.login_view == SERVER_VIEW, f'asked for 32: view distance {wide.login_view} (server allows {SERVER_VIEW})')
check(len(wide.chunks) == square(SERVER_VIEW), f'asked for 32: {len(wide.chunks)} chunks of {square(SERVER_VIEW)}')
check(wide.max_unconfirmed <= max(WINDOW, 4096), 'chunks came in confirmed windows')

# 2. Less than the server gives: exactly what was asked for, and a new setting is followed.
narrow = join('TuneNarrow', 5)
narrow.pump(1.0)
check(narrow.login_view == 5, f'asked for 5: view distance {narrow.login_view}')
check(len(narrow.chunks) == square(5), f'asked for 5: {len(narrow.chunks)} chunks of {square(5)}')
narrow.send(14, narrow.settings(view=8)); narrow.pump(1.0)
check(narrow.radius == [8], f'setting changed to 8: set_chunk_cache_radius {narrow.radius}')
check(len(narrow.chunks) == square(8), f'setting changed to 8: {len(narrow.chunks)} chunks of {square(8)}')
narrow.send(14, narrow.settings(view=3)); narrow.pump(1.0)
check(narrow.radius == [8, 3], f'setting changed to 3: set_chunk_cache_radius {narrow.radius}')
# (It keeps the two rows of chunks just out of view: src/java/conn/held.rs.)
check(len(narrow.chunks) == square(3, 2), f'setting changed to 3: {len(narrow.chunks)} chunks of {square(3, 2)}')

# 3. Particles: a client on minimal particles gets only forced ones; others get them all.
x, y, z = [int(v) for v in narrow.pos]
plain, minimal = join('TunePlain', 6, particles=0), join('TuneMinimal', 6, particles=2)
for b in (plain, minimal): b.pump(0.5)
rcon(f'particle minecraft:flame {x} {y + 1} {z} 0.2 0.2 0.2 0 20 normal')
for b in (plain, minimal): b.pump(0.5)
check(plain.got_particles == 1 and minimal.got_particles == 0, f'normal particles: {plain.got_particles} to an ordinary client, {minimal.got_particles} to one on minimal')
rcon(f'particle minecraft:flame {x} {y + 1} {z} 0.2 0.2 0.2 0 20 force')
for b in (plain, minimal): b.pump(0.5)
check(plain.got_particles == 2 and minimal.got_particles == 1, f'forced particles: {plain.got_particles} and {minimal.got_particles} in all')

# 4. A client that confirms nothing still gets everything (after the server's 10 s wait).
mute = join('TuneMute', 12, ack='never')
mute.pump(1.0)
check(len(mute.chunks) == WINDOW, f'no confirmations: {len(mute.chunks)} chunks in the first second (one window of {WINDOW})')
mute.pump(10.0)
check(len(mute.chunks) == square(SERVER_VIEW), f'no confirmations: {len(mute.chunks)} chunks of {square(SERVER_VIEW)} after the wait')

# 5. A slow client is never sent more than a window ahead, and its view distance shrinks.
slow = join('TuneSlow', 12, ack='slow')
pump_all([slow, mute], 12.0)
check(slow.max_unconfirmed <= WINDOW, f'slow client: at most {slow.max_unconfirmed} chunks unconfirmed (window {WINDOW})')
check(len(slow.radius) >= 1 and slow.radius[-1] < SERVER_VIEW, f'slow client: view distance went to {slow.radius}')
pump_all([slow, mute], 20.0)
# (the view may have shrunk again meanwhile: the last one named is the one that counts)
r = slow.radius[-1] if slow.radius else SERVER_VIEW
check(len(slow.chunks) >= square(r), f'slow client: has its {square(r)} chunks at view distance {r} ({len(slow.chunks)})')

# 6. The slow client's detail is turned down. Its line is as good as the others', only its game takes long,
# so it hears of a far-away mob as often as a client at full detail. Once its line is slow as well, it
# hears of it in fewer packets (LINE: a command that makes the line slow, such as, as root on Linux,
# LINE='tc qdisc add dev lo root tbf rate 64kbit burst 2kb latency 3000ms'). Either way it ends in
# exactly the same place.
WEAK = os.environ.get('LINE')
if WEAK:
    os.system(WEAK)
    pump_all([slow, mute], 3.0)
x, y, z = [int(v) for v in slow.pos]
before = set(mute.mob_pos)
rcon(f'summon minecraft:pig {x + 40} {y + 30} {z}')
pump_all([slow, mute], 6.0)
pigs = [e for e in mute.mob_pos if e not in before and mute.mob_start[e] > y + 20]
check(len(pigs) == 1 and pigs[0] in slow.mob_pos, f'both clients see the falling pig ({pigs})')
if pigs and pigs[0] in slow.mob_pos:
    e = pigs[0]
    full, thin = mute.mob_moves[e], slow.mob_moves[e]
    check(full >= 6 and (thin * 2 <= full if WEAK else thin >= full - 1), f'far mob: {thin} movement packets to the slow client, {full} at full detail')
    a, b = mute.mob_pos[e], slow.mob_pos[e]
    check(max(abs(a[k] - b[k]) for k in range(3)) < 1e-3 and abs(a[1] - y) < 1.0, f'far mob: both clients have it at the same place ({[round(v, 3) for v in a]} / {[round(v, 3) for v in b]})')

# 7. Dropped items reach a player only within 6 chunks (vanilla's tracking range for items),
# and are taken away again when the player walks off.
items = join('TuneItems', SERVER_VIEW)
items.pump(1.0)
x, y, z = [int(v) for v in items.pos]
def item_at(b, ix):
    return any(abs(p[0] - ix - 0.5) < 2 and abs(p[2] - z - 0.5) < 2 for p in b.items.values())
rcon(f'setblock {x + 40} {y - 1} {z} air destroy')
rcon(f'setblock {x + 120} {y - 1} {z} air destroy')
items.pump(1.0)
check(item_at(items, x + 40) and not item_at(items, x + 120), f'items: the one 40 blocks away is sent ({item_at(items, x + 40)}), the one 120 blocks away is not ({item_at(items, x + 120)})')
rcon(f'tp TuneItems {x + 80} {y} {z}')
items.pump(1.5)
check(item_at(items, x + 40) and item_at(items, x + 120), f'items: 80 blocks nearer, both are sent ({item_at(items, x + 40)}, {item_at(items, x + 120)})')
rcon(f'tp TuneItems {x} {y} {z}')
items.pump(1.5)
check(item_at(items, x + 40) and not item_at(items, x + 120), f'items: back again, the far one is taken away ({item_at(items, x + 120)})')

# A client between "configuration is over" and its first word: what the game's network thread
# answers by itself (keep-alive, end of a chunk batch) would find it without a way to answer.
class Quiet(Bot):
    def __init__(self, *a, **k):
        self.speaks = False; self.early = []; self.asked = set(); self.after = []
        super().__init__(*a, **k)
    def on_packet(self, pid, data):
        if self.state == 'play' and pid in (46, BATCH_DONE):
            (self.asked.add(pid) if self.speaks else self.early.append(pid))
        if self.state == 'play' and not self.speaks:
            if pid == CHUNK: self.chunks.add(struct.unpack('>ii', data[:8]))
            self.after.append((pid, data)); return
        super().on_packet(pid, data)
    def speak(self):
        self.speaks = True
        for pid, data in self.after:
            if pid not in (46, BATCH_DONE, CHUNK): super().on_packet(pid, data)
quiet = Quiet('TuneQuiet', 8)
quiet.pump(2.5)
check(quiet.early == [], f'silent client: not asked for any answer in 2.5 s ({quiet.early})')
check(len(quiet.chunks) >= 9, f'silent client: has {len(quiet.chunks)} chunks meanwhile')
quiet.speak(); quiet.pump(1.5)
check(quiet.asked == {46, BATCH_DONE}, f'it speaks: asked for a keep-alive and for its chunk batches ({quiet.asked})')
quiet.pump(4)
check(len(quiet.chunks) == square(8), f'it speaks: {len(quiet.chunks)} chunks of {square(8)}')
silent = Quiet('TuneSilent', 5)
silent.pump(6.5)
check(set(silent.early) == {46, BATCH_DONE}, f'client that never speaks: asked after 5 s all the same ({set(silent.early)})')
quiet.sock.close(); silent.sock.close()

print('ALL PASS' if ok else 'SOME FAILED')

sys.exit(0 if ok else 1)
