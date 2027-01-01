# Minimal scripted Java 26.4.1 client for Flint's test bots (offline mode, creative or
# survival): login, configuration, keep-alive, teleport confirm, and the play packets the
# container tests look at. Every clientbound packet is recorded for tools/validator.
#
# Use: import javabot; javabot.setup(host, port, out); c = javabot.join('Name')
import socket, struct, zlib, os, time, uuid

HOST, PORT, OUT = '127.0.0.1', 25565, '/tmp/cap'
FROM = None  # the (address, port) to connect from
PROTO = 779
ITEM = {}

# sound registry id -> name (src/assets/java_sounds.z has them in registry order)
SOUNDS = dict(enumerate('minecraft:' + n for n in zlib.decompress(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '../src/assets/java_sounds.z'), 'rb').read()).decode().split('\n')))

def setup(host, port, out, items):
    global HOST, PORT, OUT
    HOST, PORT, OUT = host, port, out
    ITEM.update(items)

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
    return struct.pack('>Q', ((x & 0x3FFFFFF) << 38) | ((z & 0x3FFFFFF) << 12) | (y & 0xFFF))

def unpos(v):
    sx = lambda n, bits: n - (1 << bits) if n & (1 << (bits - 1)) else n
    return sx((v >> 38) & 0x3FFFFFF, 26), sx(v & 0xFFF, 12), sx((v >> 12) & 0x3FFFFFF, 26)

def section_blocks(data):
    """section_blocks_update: the blocks of one chunk section that changed together, as
    (position, state)."""
    sec = struct.unpack('>Q', data[:8])[0]
    signed = lambda v, bits: (v & (1 << bits) - 1) - ((v >> bits - 1 & 1) << bits)
    sx, sz, sy = signed(sec >> 42, 22), signed(sec >> 20, 22), signed(sec, 20)
    n, j = rvi(data, 8)
    out = []
    for _ in range(n):
        v = shift = 0
        while True:
            b = data[j]; j += 1
            v |= (b & 0x7f) << shift; shift += 7
            if not b & 0x80: break
        out.append(((sx * 16 + (v >> 8 & 15), sy * 16 + (v & 15), sz * 16 + (v >> 4 & 15)), v >> 12))
    return out

def stack(item, count, comps=()):
    """A creative-slot stack; comps are (component type id, encoded value) pairs."""
    if not count:
        return vi(0)
    out = vi(count) + vi(ITEM[item]) + vi(len(comps)) + vi(0)
    for t, v in comps:
        out += vi(t) + vi(len(v)) + v
    return out

class Client:
    def __init__(self, name, out):
        self.name, self.out = name, out
        self.sock = socket.create_connection((HOST, PORT), source_address=FROM); self.sock.settimeout(0.05)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)  # (as the game does)
        self.buf = b''; self.comp = -1; self.state = 'login'; self.seq = 0; self.dig_seq = 100
        self.id = None; self.pos = None; self.rot = [0.0, 0.0]; self.events = []
        self.sounds = []  # (name, source, (x, y, z), volume, pitch) of direct sound events
        self.state_id = 0; self.window = 0; self.slots = {}; self.comps = {}; self.data = {}
        os.makedirs(out, exist_ok=True)
        uid = uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes
        self.send(0, vi(PROTO) + st(HOST) + struct.pack('>H', PORT) + vi(2))
        self.send(0, st(name) + uid)

    def send(self, pid, data=b''):
        body = vi(pid) + data
        if self.comp >= 0:
            if len(body) >= self.comp: body = vi(len(body)) + zlib.compress(body)
            else: body = vi(0) + body
        # (A short time limit for reading is none for writing.)
        limit = self.sock.gettimeout(); self.sock.settimeout(10)
        self.sock.sendall(vi(len(body)) + body)
        self.sock.settimeout(limit)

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
            if pid == 46: self.send(28, data)
            elif pid == 121: self.send(16); self.state = 'config'  # told of the registries again
            elif pid == 51: self.id = struct.unpack('>i', data[:4])[0]
            elif pid == 74:
                tid, j = rvi(data, 0); at = list(struct.unpack('>ddd', data[j:j+24]))
                yaw, pitch, rel = struct.unpack('>ffi', data[j+48:j+60])
                # The parts in the bits add to what the client has (x, y, z, yaw, pitch).
                self.pos = [v + (self.pos[i] if rel >> i & 1 else 0) for i, v in enumerate(at)]
                self.rot = [yaw + (self.rot[0] if rel & 8 else 0), pitch + (self.rot[1] if rel & 16 else 0)]
                # 26.x accept_teleportation carries the position and rotation too.
                self.send(0, vi(tid) + struct.pack('>dddff', *self.pos, *self.rot)); self.send(44)
            elif pid == 75:
                yaw, by, pitch, up = struct.unpack('>f?f?', data[:10])
                self.rot = [yaw + (self.rot[0] if by else 0), pitch + (self.rot[1] if up else 0)]
                self.send(32, struct.pack('>ffB', *self.rot, 0))   # (as the game answers)
            elif pid == 12: self.send(11, struct.pack('>f', 9.0))
            elif pid == 1:
                eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
                self.events.append(('add_entity', eid, ty))
            elif pid == 107:
                hp = struct.unpack('>f', data[:4])[0]
                self.health = hp
                self.events.append(('health', hp))
            elif pid == 7:
                p = struct.unpack('>q', data[:8])[0]; ty, j = rvi(data, 8)
                self.events.append(('block_entity', unpos(p), ty, data[j:]))
            elif pid == 48:
                ev, p, d = struct.unpack('>iqi', data[:16])
                self.events.append(('level_event', ev, unpos(p), d))
            elif pid == 79:
                n, j = rvi(data, 0); gone = []
                for _ in range(n):
                    e, j = rvi(data, j); gone.append(e)
                self.events.append(('remove', gone))
            elif pid == 8:
                p = struct.unpack('>q', data[:8])[0]
                self.events.append(('block_event', unpos(p), data[8], data[9]))
            elif pid == 9:
                p = struct.unpack('>q', data[:8])[0]; state, _ = rvi(data, 8)
                self.events.append(('block_update', unpos(p), state))
            elif pid == 87:
                self.events += [('block_update', p, state) for p, state in section_blocks(data)]
            elif pid in (119, 120):  # 119: a sound that follows an entity
                h, j = rvi(data, 0)
                name = ''
                if h == 0:
                    n, j = rvi(data, j); name = data[j:j+n].decode(); j += n
                    if data[j]: j += 5  # fixed range
                    else: j += 1
                else:
                    name = SOUNDS.get(h - 1, '')  # by registry id, as vanilla sends them
                if name and pid == 120:
                    src, j = rvi(data, j)
                    x, y, z, vol, pitch = struct.unpack('>iiiff', data[j:j+20])
                    self.sounds.append((name, src, (x / 8, y / 8, z / 8), round(vol, 4), round(pitch, 4)))
                self.events.append(('sound', name))
            elif pid == 21:
                win, j = rvi(data, 0); sid, j = rvi(data, j); slot = struct.unpack('>h', data[j:j+2])[0]; j += 2
                cnt, j = rvi(data, j); item = 0; comps = b''
                if cnt:
                    item, j = rvi(data, j); comps = data[j:]
                self.state_id = sid
                self.slots[(win, slot)] = (item, cnt)
                self.comps[(win, slot)] = comps
                self.events.append(('set_slot', win, slot, item, cnt))
            elif pid == 20:
                win, j = rvi(data, 0); prop, val = struct.unpack('>hh', data[j:j+4])
                self.data[(win, prop)] = val
                self.events.append(('data', win, prop, val))
            elif pid == 19:
                win, j = rvi(data, 0); sid, j = rvi(data, j); n, j = rvi(data, j)
                self.state_id = sid
                for k in range(n):
                    self.slots[(win, k)] = (0, 0)
                for k in range(n):
                    cnt, j = rvi(data, j)
                    if not cnt: continue
                    item, j = rvi(data, j); add, j = rvi(data, j); rem, j = rvi(data, j)
                    self.slots[(win, k)] = (item, cnt)
                    if add or rem: break  # components: not needed by this test
                self.events.append(('set_content', win, n))
            elif pid == 61:
                win, j = rvi(data, 0); ty, j = rvi(data, j)
                self.window = win
                self.events.append(('open_screen', win, ty, data[j:]))
            elif pid == 18:
                win, _ = rvi(data, 0)
                self.events.append(('close', win)); self.window = 0

    def move(self, x, y, z, ground=True):
        # 26.x vanilla disconnects a client that sends two positions in one client tick: end
        # the tick after each move (CLIENT_TICK_END, 13), as the real client does.
        self.pos = [x, y, z]
        self.send(30, struct.pack('>dddB', x, y, z, 1 if ground else 0))
        self.send(13)

    def use_on(self, x, y, z, face=1):
        self.dig_seq += 1
        self.send(66, vi(0) + pos_long(x, y, z) + vi(face) + struct.pack('>fff', 0.5, 1.0, 0.5) + b'\x00\x00' + vi(self.dig_seq))

    def use_item(self, yaw, pitch):
        """Use the held item in the air (right click), looking at yaw/pitch."""
        self.dig_seq += 1
        self.send(67, vi(0) + vi(self.dig_seq) + struct.pack('>ff', yaw, pitch))

    def look_at(self, tx, ty, tz):
        """Turn to look at a point from the eyes; returns (yaw, pitch)."""
        import math
        ex, ey, ez = self.pos[0], self.pos[1] + 1.62, self.pos[2]
        dx, dy, dz = tx - ex, ty - ey, tz - ez
        yaw = -math.degrees(math.atan2(dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.look(yaw, pitch)
        return yaw, pitch

    def place(self, item, x, y, z):
        """Place a block at (x, y, z) from hotbar slot 0, clicking the top of the block below."""
        self.creative(36, item, 1); self.pump(0.1)
        self.use_on(x, y - 1, z, 1); self.pump(0.2)

    def dig(self, x, y, z):
        self.dig_seq += 1
        self.send(41, vi(0) + pos_long(x, y, z) + bytes([1]) + vi(self.dig_seq))

    def sneak(self, on):
        self.send(43, bytes([0x20 if on else 0]))

    def look(self, yaw, pitch):
        self.rot = [yaw, pitch]
        self.send(32, struct.pack('>ffB', yaw, pitch, 1))

    def drop_one(self):
        """Drop one of the held item (the Q key)."""
        self.send(41, vi(5) + pos_long(0, 0, 0) + bytes([0]) + vi(0))

    def creative(self, slot, item, count, comps=()):
        self.send(57, struct.pack('>h', slot) + stack(item, count, comps))

    def click(self, slot, button=0, mode=0):
        self.send(18, vi(self.window) + vi(self.state_id) + struct.pack('>h', slot) + bytes([button]) + vi(mode) + vi(0) + b'\x00')

    def close(self):
        self.send(19, vi(self.window)); self.window = 0

    def slot(self, i, win=None):
        return self.slots.get((self.window if win is None else win, i), (0, 0))

    def opened(self):
        return [e for e in self.events if e[0] == 'open_screen']

def read_delta(d, j):
    # MOVE_ENTITY_POS(_ROT) body after the entity id: properties (bit 0 on ground, the rest the
    # step count), then three shorts, or a start flag and (ticks, three shorts) per step, each
    # step relative to the one before. Returns ((dx, dy, dz) in blocks, on_ground, offset).
    props, j = rvi(d, j)
    n = props >> 1
    if n <= 0:
        dx, dy, dz = struct.unpack('>hhh', d[j:j+6]); j += 6
    else:
        j += 1
        dx = dy = dz = 0
        for _ in range(n):
            _, j = rvi(d, j)
            a, b, c = struct.unpack('>hhh', d[j:j+6]); j += 6
            dx += a; dy += b; dz += c
    return (dx / 4096, dy / 4096, dz / 4096), props & 1 == 1, j

def read_path(d, j):
    # A PositionPath (ENTITY_POSITION_SYNC): linear (0) end position, or stepped (1) positions
    # with ticks and a start flag. Returns (end position, offset).
    ty, j = rvi(d, j)
    if ty == 0:
        return list(struct.unpack('>ddd', d[j:j+24])), j + 24
    n, j = rvi(d, j)
    pos = None
    for _ in range(n):
        pos = list(struct.unpack('>ddd', d[j:j+24])); j += 24
        _, j = rvi(d, j)
    return pos, j + 1

def expect(cond, what):
    print(('PASS ' if cond else 'FAIL ') + what)
    return cond

def join(name):
    c = Client(name, f'{OUT}/{name}')
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.4)
    return c

