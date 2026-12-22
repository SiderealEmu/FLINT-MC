# Scripted Java 26.4.1 survival test: two offline clients exercise mining, pickup, placing,
# dropping, fall and void damage, PvP, death and respawn, and record every clientbound packet
# so tools/validator (vanilla's own codecs) can check the encodings.
#
#   python3 tools/survival_bot.py <host> <port> <out-dir>
import socket, struct, zlib, sys, os, time, threading, uuid

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PROTO = 779

def vi(n):
    n &= 0xffffffff; o = b''
    while True:
        b = n & 0x7f; n >>= 7
        if n: o += bytes([b | 0x80])
        else: return o + bytes([b])

def rvi(b, i):
    r = 0; s = 0
    while True:
        c = b[i]; i += 1; r |= (c & 0x7f) << s; s += 7
        if not c & 0x80: break
    if r & 0x80000000: r -= 1 << 32
    return r, i

def st(s): s = s.encode(); return vi(len(s)) + s

def pos_long(x, y, z):
    return struct.pack('>q', ((x & 0x3FFFFFF) << 38) | ((z & 0x3FFFFFF) << 12) | (y & 0xFFF))

CB = {1: 'add_entity', 5: 'block_ack', 9: 'block_update', 19: 'set_content', 21: 'set_slot', 26: 'damage_event',
      35: 'entity_event', 48: 'level_event', 6: 'block_destruction', 70: 'combat_kill', 79: 'remove_entities',
      85: 'respawn', 99: 'set_cursor', 102: 'entity_data', 104: 'entity_motion', 105: 'set_equipment',
      106: 'set_experience', 107: 'set_health', 108: 'set_held_slot', 124: 'swing', 128: 'take_item', 36: 'pos_sync'}

class Client:
    def __init__(self, name, out):
        self.name, self.out = name, out
        self.sock = socket.create_connection((HOST, PORT)); self.sock.settimeout(0.05)
        self.buf = b''; self.comp = -1; self.state = 'login'; self.seq = 0
        self.lock = threading.Lock()
        self.id = None; self.pos = None; self.events = []; self.players = {}
        self.health = None; self.slots = {}
        os.makedirs(out, exist_ok=True)
        uid = uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes
        self.send(0, vi(PROTO) + st(HOST) + struct.pack('>H', PORT) + vi(2))
        self.send(0, st(name) + uid)

    def send(self, pid, data=b''):
        body = vi(pid) + data
        if self.comp >= 0:
            if len(body) >= self.comp: body = vi(len(body)) + zlib.compress(body)
            else: body = vi(0) + body
        with self.lock:
            self.sock.sendall(vi(len(body)) + body)

    def frames(self):
        while True:
            try:
                ln, i = rvi(self.buf, 0)
            except IndexError:
                return
            if len(self.buf) - i < ln:
                return
            f = self.buf[i:i+ln]; self.buf = self.buf[i+ln:]
            if self.comp >= 0:
                dl, j = rvi(f, 0); f = f[j:]
                if dl: f = zlib.decompress(f)
            pid, j = rvi(f, 0)
            yield pid, f[j:]

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            try:
                d = self.sock.recv(1 << 16)
                if not d: raise EOFError
                self.buf += d
            except socket.timeout:
                pass
            for pid, data in self.frames():
                self.seq += 1
                open(f'{self.out}/{self.seq:05d}_{self.state}_{pid:02x}.bin', 'wb').write(data)
                self.on_packet(pid, data)

    def on_packet(self, pid, data):
        if self.state == 'login':
            if pid == 3: self.comp_pending, _ = rvi(data, 0)
            elif pid == 2:
                self.send(3)
                if data[-1] & 2: self.comp = self.comp_pending
                self.state = 'config'
            elif pid == 0: print(self.name, 'DISCONNECT', data); raise EOFError
        elif self.state == 'config':
            if pid == 15: self.send(7, data)
            elif pid == 4: self.send(4, data)
            elif pid == 3: self.send(3); self.state = 'play'
        else:
            name = CB.get(pid)
            if pid == 46: self.send(28, data)
            elif pid == 51: self.id = struct.unpack('>i', data[:4])[0]
            elif pid == 74:
                tid, j = rvi(data, 0); x, y, z = struct.unpack('>ddd', data[j:j+24])
                self.pos = [x, y, z]
                self.send(0, vi(tid)); self.send(44)
            elif pid == 12: self.send(11, struct.pack('>f', 9.0))
            elif pid == 1:
                eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
                if ty == 161: self.players[eid] = True
                self.events.append(('add_entity', eid, ty))
            elif pid == 107:
                self.health = struct.unpack('>f', data[:4])[0]; food, _ = rvi(data, 4)
                self.events.append(('health', round(self.health, 2), food))
            elif pid == 21:
                win, j = rvi(data, 0); sid, j = rvi(data, j); slot = struct.unpack('>h', data[j:j+2])[0]; j += 2
                cnt, j = rvi(data, j); item = rvi(data, j)[0] if cnt else 0
                self.slots[slot] = (item, cnt)
                self.events.append(('set_slot', slot, item, cnt))
            elif name:
                self.events.append((name,))

    def move(self, x, y, z, ground=True):
        self.pos = [x, y, z]
        self.send(30, struct.pack('>dddB', x, y, z, 1 if ground else 0))
        self.send(13)  # one place a client tick, as the real client

    def dig(self, action, x, y, z, seq, face=1):
        self.send(41, vi(action) + pos_long(x, y, z) + bytes([face]) + vi(seq))

    def use_on(self, x, y, z, face, seq):
        self.send(66, vi(0) + pos_long(x, y, z) + vi(face) + struct.pack('>fff', 0.5, 1.0, 0.5) + b'\x00\x00' + vi(seq))

def expect(cond, what):
    print(('PASS ' if cond else 'FAIL ') + what)
    return cond

a = Client('Miner', OUT + '/miner')
b = Client('Fighter', OUT + '/fighter')
for _ in range(40):
    a.pump(0.05); b.pump(0.05)
    if a.pos and b.pos and a.id: break
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
print('Miner', a.id, 'at', a.pos, '| Fighter', b.id)
a.move(a.pos[0], a.pos[1], a.pos[2]); a.pump(3.2); b.pump(0.1)  # wait out spawn protection

# Mine two grass blocks next to us by hand (0.6 hardness: 18 ticks).
results = []
for i, (bx, bz) in enumerate([(x + 1, z), (x + 2, z)]):
    a.dig(0, bx, y - 1, bz, 10 + i * 2)
    a.pump(1.0)
    a.dig(3, bx, y - 1, bz, 11 + i * 2)
    a.pump(0.6)
# The drops fell into the holes: step down into one to collect them.
a.move(x + 1.5, y - 1, z + 0.5, True); a.pump(0.4)
a.move(x + 2.5, y - 1, z + 0.5, True); a.pump(0.4)
a.move(x + 0.5, y, z + 0.5, True); a.pump(0.3)
got = [e for e in a.events if e[0] == 'set_slot' and e[1] == 36]
expect(any(e[3] >= 1 for e in got), f'mined blocks were picked up into the hotbar: {got[-1:] }')
expect(any(e[0] == 'block_update' for e in a.events), 'block updates for mined blocks')
# Place one back.
a.events.clear()
a.use_on(x + 1, y - 2, z, 1, 20)
a.pump(0.5)
expect(any(e[0] == 'block_update' for e in a.events) and any(e[0] == 'set_slot' and e[1] == 36 for e in a.events), f'placed a block from the hotbar: {a.events}')
# Drop the other with Q.
a.events.clear()
a.dig(5, 0, 0, 0, 0, face=0)
a.pump(0.4); b.pump(0.1)
expect(any(e[0] == 'set_slot' and e[1] == 36 and e[3] == 0 for e in a.events), 'dropped the held item')
expect(any(e[0] == 'add_entity' for e in b.events), 'the other player saw the dropped item')

# Fall 8 blocks: 5 damage.
a.events.clear()
px, py, pz = a.pos
a.move(px, py + 8, pz, False); a.pump(0.1)
for k in range(8):
    a.move(px, py + 7 - k, pz, False); a.pump(0.05)
a.move(px, py, pz, True); a.pump(0.5)
hs = [e[1] for e in a.events if e[0] == 'health']
expect(15.0 in hs, f'fall damage took 5 hearts: {hs}')

# PvP: a fully charged punch does 1 damage.
b.pump(0.1); a.events.clear(); b.events.clear()
b.move(px + 1, py, pz); b.pump(1.2)
before = a.health
b.send(1, vi(a.id)); b.pump(0.3); a.pump(0.3)
hs = [e[1] for e in a.events if e[0] == 'health']
expect(any(abs(p - q - 1.0) < 0.01 for p, q in zip(hs, hs[1:])), f'punched for 1 damage: {hs}')
expect(any(e[0] == 'damage_event' for e in b.events), 'attacker saw the damage event')

# Into the void: death, death screen, respawn.
a.events.clear(); b.events.clear()
a.move(px, -140, pz, False)
a.pump(4.0); b.pump(0.2)
expect(any(e[0] == 'combat_kill' for e in a.events), 'died in the void')
expect(any(e[0] == 'entity_event' for e in b.events), 'the other player saw the death')
a.send(12, vi(0)); a.pump(1.0)
expect(any(e[0] == 'respawn' for e in a.events) and a.health == 20.0, f'respawned with full health: {a.health}')
b.pump(0.5)
print('done')
