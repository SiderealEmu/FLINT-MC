# Scripted Java 26.4.1 storage test against a creative-mode Flint: chests (single, double,
# shared between two players, blocked by a block on top), barrels, ender chests, shulker
# boxes, hoppers, dispensers and droppers; lids, sounds, contents spilling when broken.
# Phase 2 (after a server restart on the same world) checks that contents were saved.
# Records every clientbound packet for tools/validator.
#
#   python3 tools/storage_bot.py <host> <port> <out-dir> [1|2]
import socket, struct, zlib, sys, os, time, uuid
import javabot

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PHASE = int(sys.argv[4]) if len(sys.argv) > 4 else 1
PROTO = 779
ITEM = {'chest': 416, 'barrel': 1532, 'ender_chest': 530, 'red_shulker_box': 693, 'hopper': 857,
        'dispenser': 858, 'dropper': 859, 'dirt': 67, 'stone': 1, 'diamond': 1035}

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

def unpos(v):
    sx = lambda n, bits: n - (1 << bits) if n & (1 << (bits - 1)) else n
    return sx((v >> 38) & 0x3FFFFFF, 26), sx(v & 0xFFF, 12), sx((v >> 12) & 0x3FFFFFF, 26)

def stack(item, count):
    return vi(count) + vi(ITEM[item]) + vi(0) + vi(0) if count else vi(0)

class Client:
    def __init__(self, name, out):
        self.name, self.out = name, out
        self.sock = socket.create_connection((HOST, PORT)); self.sock.settimeout(0.05)
        self.buf = b''; self.comp = -1; self.state = 'login'; self.seq = 0; self.dig_seq = 100
        self.id = None; self.pos = None; self.events = []
        self.state_id = 0; self.window = 0; self.slots = {}
        os.makedirs(out, exist_ok=True)
        uid = uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes
        self.send(0, vi(PROTO) + st(HOST) + struct.pack('>H', PORT) + vi(2))
        self.send(0, st(name) + uid)

    def send(self, pid, data=b''):
        body = vi(pid) + data
        if self.comp >= 0:
            if len(body) >= self.comp: body = vi(len(body)) + zlib.compress(body)
            else: body = vi(0) + body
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
            if pid == 46: self.send(28, data)
            elif pid == 51: self.id = struct.unpack('>i', data[:4])[0]
            elif pid == 74:
                tid, j = rvi(data, 0); x, y, z = struct.unpack('>ddd', data[j:j+24])
                self.pos = [x, y, z]
                self.send(0, vi(tid)); self.send(44)
            elif pid == 12: self.send(11, struct.pack('>f', 9.0))
            elif pid == 1:
                eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
                self.events.append(('add_entity', eid, ty))
            elif pid == 8:
                p = struct.unpack('>q', data[:8])[0]
                self.events.append(('block_event', unpos(p), data[8], data[9]))
            elif pid == 9:
                p = struct.unpack('>q', data[:8])[0]; state, _ = rvi(data, 8)
                self.events.append(('block_update', unpos(p), state))
            elif pid == 87:
                self.events += [('block_update', p, state) for p, state in javabot.section_blocks(data)]
            elif pid == 120:
                h, j = rvi(data, 0)
                name = ''
                if h == 0:
                    n, j = rvi(data, j); name = data[j:j+n].decode()
                else: name = javabot.SOUNDS.get(h - 1, '')
                self.events.append(('sound', name))
            elif pid == 21:
                win, j = rvi(data, 0); sid, j = rvi(data, j); slot = struct.unpack('>h', data[j:j+2])[0]; j += 2
                cnt, j = rvi(data, j); item = rvi(data, j)[0] if cnt else 0
                self.state_id = sid
                self.slots[(win, slot)] = (item, cnt)
                self.events.append(('set_slot', win, slot, item, cnt))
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
        self.pos = [x, y, z]
        self.send(30, struct.pack('>dddB', x, y, z, 1 if ground else 0))
        self.send(13)  # one place a client tick, as the real client

    def use_on(self, x, y, z, face=1):
        self.dig_seq += 1
        self.send(66, vi(0) + pos_long(x, y, z) + vi(face) + struct.pack('>fff', 0.5, 1.0, 0.5) + b'\x00\x00' + vi(self.dig_seq))

    def place(self, item, x, y, z):
        """Place a block at (x, y, z) from hotbar slot 0, clicking the top of the block below."""
        self.creative(36, item, 1); self.pump(0.1)
        self.use_on(x, y - 1, z, 1); self.pump(0.2)

    def dig(self, x, y, z):
        self.dig_seq += 1
        self.send(41, vi(0) + pos_long(x, y, z) + bytes([1]) + vi(self.dig_seq))

    def creative(self, slot, item, count):
        self.send(57, struct.pack('>h', slot) + stack(item, count))

    def click(self, slot, button=0, mode=0):
        self.send(18, vi(self.window) + vi(self.state_id) + struct.pack('>h', slot) + bytes([button]) + vi(mode) + vi(0) + b'\x00')

    def close(self):
        self.send(19, vi(self.window)); self.window = 0

    def slot(self, i, win=None):
        return self.slots.get((self.window if win is None else win, i), (0, 0))

    def opened(self):
        return [e for e in self.events if e[0] == 'open_screen']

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

a = join('Keeper')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
row = z + 2
DIRT, DIAMOND = ITEM['dirt'], ITEM['diamond']

if PHASE == 2:
    a.events.clear()
    a.use_on(x + 1, y, row); a.pump(0.5)
    expect(any(e[2] == 5 for e in a.opened()), 'after a restart the double chest still opens as one')
    expect(a.slot(27) == (DIRT, 32) and a.slot(28) == (DIRT, 32), f'its contents were saved: {a.slot(27)} {a.slot(28)}')
    a.close(); a.pump(0.2)
    a.move(x + 8.5, y, z + 0.5); a.pump(0.2)
    a.events.clear()
    a.use_on(x + 8, y, row); a.pump(0.5)
    expect(a.slot(0) == (DIAMOND, 1), f'the ender chest kept its diamond across the restart: {a.slot(0)}')
    print('done')
    sys.exit(0)

b = join('Visitor')

# ---- a single chest, shared by two players ----
a.place('chest', x + 1, y, row)
a.creative(36, 'dirt', 64); a.pump(0.2)
a.events.clear(); b.events.clear()
a.use_on(x + 1, y, row); a.pump(0.4); b.pump(0.1)
op = a.opened()
expect(bool(op) and op[0][2] == 2, f'chest opened as a 9x3 screen: {[o[2] for o in op]}')
expect(bool(op) and b'container.chest' in op[0][3], 'titled container.chest')
expect(any(e[0] == 'set_content' and e[2] == 63 for e in a.events), 'chest contents sent (27 + 36 slots)')
expect(any(e[0] == 'block_event' and e[1] == (x + 1, y, row) and e[2] == 1 and e[3] == 1 for e in b.events), 'the other player saw the lid open (block event, 1 viewer)')
expect(('sound', 'minecraft:block.chest.open') in a.events, 'chest open sound played')
a.click(54, mode=1); a.pump(0.3)
expect(a.slot(0) == (DIRT, 64), f'shift-click moved the hotbar dirt into the chest: {a.slot(0)}')

b.move(x + 0.5, y, z + 1.5); b.pump(0.1)
b.events.clear()
b.use_on(x + 1, y, row); b.pump(0.4)
expect(b.slot(0) == (DIRT, 64), f'the second player sees the same contents: {b.slot(0)}')
expect(any(e[0] == 'block_event' and e[3] == 2 for e in b.events), 'lid block event counts 2 viewers')
a.click(0, button=1); a.pump(0.2)    # pick up half
a.click(1); a.pump(0.3); b.pump(0.3)  # put it down in the next slot
expect(b.slot(0) == (DIRT, 32) and b.slot(1) == (DIRT, 32), f"the second player's screen follows the first's clicks: {b.slot(0)} {b.slot(1)}")
b.close(); a.pump(0.2)
a.events.clear()
a.close(); a.pump(0.3)
expect(any(e[0] == 'block_event' and e[3] == 0 for e in a.events), 'lid closed when the last viewer left')
expect(('sound', 'minecraft:block.chest.close') in a.events, 'chest close sound played')

# ---- a second chest joins the first ----
a.place('chest', x + 2, y, row)
a.events.clear()
a.use_on(x + 1, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 5, f'double chest opened as a 9x6 screen: {[o[2] for o in op]}')
expect(bool(op) and b'container.chestDouble' in op[0][3], 'titled container.chestDouble')
expect(any(e[0] == 'set_content' and e[2] == 90 for e in a.events), 'double chest contents sent (54 + 36 slots)')
expect(a.slot(27) == (DIRT, 32) and a.slot(28) == (DIRT, 32), f"the right half comes first, so the old chest's dirt is at 27 and 28: {a.slot(27)} {a.slot(28)}")
a.close(); a.pump(0.2)

# ---- a chest under a solid block does not open ----
a.place('stone', x + 4, y, row + 1)
a.creative(36, 'stone', 1); a.pump(0.1)
a.use_on(x + 4, y, row + 1, 1); a.pump(0.2)          # stone on top of it
a.use_on(x + 4, y + 1, row + 1, 2); a.pump(0.2)      # and one sticking out north, over the chest spot
a.place('chest', x + 4, y, row)
a.events.clear()
a.use_on(x + 4, y, row); a.pump(0.4)
expect(not a.opened(), 'a chest with a solid block on top stays shut')

# ---- barrel ----
a.move(x + 5.5, y, z + 0.5); a.pump(0.1)
a.place('barrel', x + 6, y, row)
a.events.clear()
a.use_on(x + 6, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 2 and b'container.barrel' in op[0][3], 'barrel opened as a titled 9x3 screen')
expect(any(e[0] == 'block_update' and e[1] == (x + 6, y, row) for e in a.events), 'barrel turned open')
expect(('sound', 'minecraft:block.barrel.open') in a.events, 'barrel open sound played')
a.creative(36, 'dirt', 40); a.pump(0.2)
a.click(54, mode=1); a.pump(0.2)
a.events.clear()
a.close(); a.pump(0.3)
expect(any(e[0] == 'block_update' and e[1] == (x + 6, y, row) for e in a.events), 'barrel turned closed')
a.events.clear()
a.dig(x + 6, y, row); a.pump(0.4)
expect(sum(1 for e in a.events if e[0] == 'add_entity') >= 2, f"breaking the barrel spilled its dirt: {sum(1 for e in a.events if e[0] == 'add_entity')} items")

# ---- ender chests share one inventory per player ----
a.move(x + 8.5, y, z + 0.5); a.pump(0.1)
a.place('ender_chest', x + 8, y, row)
a.place('ender_chest', x + 10, y, row)
a.creative(36, 'diamond', 1); a.pump(0.2)
a.events.clear()
a.use_on(x + 8, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 2 and b'container.enderchest' in op[0][3], 'ender chest opened as a titled 9x3 screen')
expect(('sound', 'minecraft:block.ender_chest.open') in a.events, 'ender chest open sound played')
a.click(54, mode=1); a.pump(0.2)
a.close(); a.pump(0.2)
a.events.clear()
a.use_on(x + 10, y, row); a.pump(0.4)
expect(a.slot(0) == (DIAMOND, 1), f'the other ender chest holds the same diamond: {a.slot(0)}')
a.close(); a.pump(0.2)

# ---- shulker box ----
a.move(x + 12.5, y, z + 0.5); a.pump(0.1)
a.place('red_shulker_box', x + 12, y, row)
a.events.clear()
a.use_on(x + 12, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 21 and b'container.shulkerBox' in op[0][3], 'shulker box opened (menu type 21)')
a.creative(36, 'red_shulker_box', 1); a.pump(0.2)
a.click(54, mode=1); a.pump(0.2)
expect(a.slot(0) == (0, 0), 'a shulker box does not fit inside another')
a.creative(36, 'dirt', 5); a.pump(0.2)
a.click(54, mode=1); a.pump(0.2)
expect(a.slot(0) == (DIRT, 5), f'dirt does: {a.slot(0)}')
a.close(); a.pump(0.2)
a.events.clear()
a.dig(x + 12, y, row); a.pump(0.4)
expect(any(e[0] == 'add_entity' for e in a.events), 'breaking a filled shulker box in creative drops it as an item')

# ---- hopper, dispenser, dropper ----
for name, bx, ty, title in (('hopper', 14, 17, b'container.hopper'), ('dispenser', 15, 6, b'container.dispenser'), ('dropper', 16, 6, b'container.dropper')):
    a.move(x + bx + 0.5, y, z + 0.5); a.pump(0.1)
    a.place(name, x + bx, y, row)
    a.events.clear()
    a.use_on(x + bx, y, row); a.pump(0.4)
    op = a.opened()
    expect(bool(op) and op[0][2] == ty and title in op[0][3], f'{name} opened (menu type {ty})')
    a.close(); a.pump(0.2)

# Walking away closes a chest screen.
a.move(x + 0.5, y, z + 0.5); a.pump(0.1)
a.use_on(x + 1, y, row); a.pump(0.3)
a.events.clear()
a.move(x + 20.5, y, z + 0.5); a.pump(0.6)
expect(any(e[0] == 'close' for e in a.events), 'server closed the chest when the player walked away')
a.move(x + 0.5, y, z + 0.5); a.pump(1.5)  # let the write-back happen
print('done')
