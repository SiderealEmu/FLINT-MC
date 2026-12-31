# Scripted Java 26.4.1 crafting test against a creative-mode Flint: the 2×2 inventory grid,
# placing and opening a crafting table, crafting and shift-crafting in it, items returned on
# close, the server closing the screen when the player walks away, and the recipe book.
# Records every clientbound packet for tools/validator.
#
#   python3 tools/craft_bot.py <host> <port> <out-dir>
import socket, struct, zlib, sys, os, time, uuid, gzip, io

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PROTO = 779
ITEM = {'crafting_table': 417, 'oak_log': 175, 'oak_planks': 75, 'stick': 1083}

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

def displays():
    # Recipe-book display ids in order, from Flint's own recipe dump.
    f = io.BytesIO(gzip.decompress(open(os.path.join(os.path.dirname(__file__), '../src/assets/recipes.nbt.gz'), 'rb').read()))
    def r(fmt): return struct.unpack('>' + fmt, f.read(struct.calcsize('>' + fmt)))[0]
    def s(): return f.read(r('H')).decode()
    def p(t):
        if t in (1, 2, 3, 4, 5, 6): return r('bhiqfd'[t - 1])
        if t == 7: return f.read(r('i'))
        if t == 8: return s()
        if t == 9: et = r('b'); return [p(et) for _ in range(r('i'))]
        if t == 10:
            d = {}
            while True:
                tt = r('b')
                if tt == 0: return d
                k = s(); d[k] = p(tt)
        if t == 11: return [r('i') for _ in range(r('i'))]
        if t == 12: return [r('q') for _ in range(r('i'))]
    t = r('b'); s(); root = p(t)
    out = {}
    for i, d in enumerate(root['displays']):
        out.setdefault(d['recipe'], i)
    return out

DISPLAY = displays()

def stack(item, count):
    return vi(count) + vi(ITEM[item]) + vi(0) + vi(0) if count else vi(0)

class Client:
    def __init__(self, name, out):
        self.name, self.out = name, out
        self.sock = socket.create_connection((HOST, PORT)); self.sock.settimeout(0.05)
        self.buf = b''; self.comp = -1; self.state = 'login'; self.seq = 0
        self.id = None; self.pos = None; self.events = []
        self.state_id = 0; self.window = 0; self.slots = {}; self.recipes = 0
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
                    cnt, j = rvi(data, j)
                    if not cnt:
                        self.slots[(win, k)] = (0, 0); continue
                    item, j = rvi(data, j); add, j = rvi(data, j); rem, j = rvi(data, j)
                    self.slots[(win, k)] = (item, cnt)
                    if add or rem: break  # components: not needed by this test
                self.events.append(('set_content', win, n))
            elif pid == 61:
                win, j = rvi(data, 0); ty, j = rvi(data, j)
                self.window = win
                self.events.append(('open_screen', win, ty))
            elif pid == 18:
                win, _ = rvi(data, 0)
                self.events.append(('close', win)); self.window = 0
            elif pid == 111:
                slot, j = rvi(data, 0)
                self.events.append(('player_inv', slot))
            elif pid == 137:
                self.events.append(('update_recipes', len(data)))
            elif pid == 76:
                n, _ = rvi(data, 0); self.recipes += n
                self.events.append(('recipe_book_add', n))
            elif pid == 78:
                self.events.append(('recipe_book_settings',))
            elif pid == 65:
                self.events.append(('ghost_recipe',))

    def move(self, x, y, z, ground=True):
        self.pos = [x, y, z]
        self.send(30, struct.pack('>dddB', x, y, z, 1 if ground else 0))
        self.send(13)  # one place a client tick, as the real client

    def use_on(self, x, y, z, face, seq):
        self.send(66, vi(0) + pos_long(x, y, z) + vi(face) + struct.pack('>fff', 0.5, 1.0, 0.5) + b'\x00\x00' + vi(seq))

    def creative(self, slot, item, count):
        self.send(57, struct.pack('>h', slot) + stack(item, count))

    def click(self, slot, button=0, mode=0, window=None):
        w = self.window if window is None else window
        # No predicted changes: the server sends what changed.
        self.send(18, vi(w) + vi(self.state_id) + struct.pack('>h', slot) + bytes([button]) + vi(mode) + vi(0) + b'\x00')

    def slot(self, win, i):
        return self.slots.get((win, i), (0, 0))

def expect(cond, what):
    print(('PASS ' if cond else 'FAIL ') + what)
    return cond

c = Client('Crafter', OUT)
for _ in range(60):
    c.pump(0.05)
    if c.pos and c.id: break
c.pump(0.5)
expect(any(e[0] == 'update_recipes' for e in c.events), 'recipe properties and stonecutter list sent on join')
expect(any(e[0] == 'recipe_book_settings' for e in c.events), 'recipe book settings sent on join')
x, y, z = int(c.pos[0] // 1), int(c.pos[1]), int(c.pos[2] // 1)

# 2×2 grid in the inventory: four planks make a crafting table.
c.creative(36, 'oak_planks', 4); c.creative(37, 'oak_log', 3); c.pump(0.3)
expect(c.recipes > 0, f'holding planks unlocked recipes in the book ({c.recipes})')
c.events.clear()
c.click(36)                      # pick up the planks
for g in (1, 2, 3, 4):
    c.click(g, button=1)         # one into each grid slot
c.pump(0.3)
expect(c.slot(0, 0) == (ITEM['crafting_table'], 1), f'2x2 grid shows a crafting table: {c.slot(0, 0)}')
c.click(0, mode=1); c.pump(0.3)  # shift-click the result
got = [e for e in c.events if e[0] == 'set_slot' and e[3] == ITEM['crafting_table'] and e[2] >= 9]
expect(bool(got), f'crafted table moved into the inventory: {got}')
expect(all(c.slot(0, g) == (0, 0) for g in (1, 2, 3, 4)), 'grid used up')
table_slot = got[-1][2] if got else 36

# Put the table in the hotbar's first slot, place it and open it.
c.creative(table_slot, 'crafting_table', 0); c.creative(36, 'crafting_table', 1); c.pump(0.2)
c.use_on(x + 1, y - 1, z, 1, 30); c.pump(0.3)
c.events.clear()
c.use_on(x + 1, y, z, 1, 31); c.pump(0.4)
op = [e for e in c.events if e[0] == 'open_screen']
expect(bool(op) and op[0][2] == 13, f'crafting table opened (menu type 13): {op}')
expect(any(e[0] == 'set_content' and e[2] == 46 for e in c.events), 'table contents sent (46 slots)')
w = c.window

# Three logs in the table's grid, then shift-craft: 12 planks.
c.events.clear()
c.click(38)                      # hotbar slot 1 (logs) is screen slot 38
c.click(5)                       # centre of the 3×3 grid
c.pump(0.3)
expect(c.slot(w, 0) == (ITEM['oak_planks'], 4), f'table result shows 4 planks: {c.slot(w, 0)}')
c.click(0, mode=1); c.pump(0.4)
planks = [e for e in c.events if e[0] == 'set_slot' and e[1] == w and e[3] == ITEM['oak_planks'] and e[2] >= 10]
expect(any(e[4] == 12 for e in planks), f'shift-craft made 12 planks: {planks[-1:]}')
expect(c.slot(w, 5) == (0, 0) and c.slot(w, 0) == (0, 0), 'grid and result empty after crafting')

# Recipe book: no logs left, so the planks recipe only shows as a ghost; the stick recipe
# fills the grid from the inventory.
c.events.clear()
c.send(39, vi(w) + vi(DISPLAY['minecraft:oak_planks']) + b'\x00'); c.pump(0.3)
expect(any(e[0] == 'ghost_recipe' for e in c.events), 'recipe book showed a ghost recipe for missing logs')
c.send(39, vi(w) + vi(DISPLAY['minecraft:stick']) + b'\x00'); c.pump(0.3)
expect(c.slot(w, 0) == (ITEM['stick'], 4), f'recipe book filled the grid for sticks: {c.slot(w, 0)}')
filled = [g for g in range(1, 10) if c.slot(w, g)[0] == ITEM['oak_planks']]
expect(len(filled) == 2, f'two grid slots hold planks: {filled}')
c.send(39, vi(w) + vi(DISPLAY['minecraft:stick']) + b'\x01'); c.pump(0.3)
expect(all(c.slot(w, g)[1] == 6 for g in filled), f'shift-click on the recipe fills as many as possible: {[c.slot(w, g) for g in filled]}')
c.pump(0.2); c.events.clear()
c.send(19, vi(w)); c.pump(0.4)   # close
back = [e for e in c.events if e[0] == 'set_slot' and e[3] == ITEM['oak_planks']]
expect(bool(back) and back[-1][4] == 12, f'closing returned the grid planks: {back[-1:]}')

# Walking away closes the table.
c.use_on(x + 1, y, z, 1, 32); c.pump(0.3)
c.events.clear()
c.move(x + 20.5, y, z + 0.5); c.pump(0.6)
expect(any(e[0] == 'close' for e in c.events), 'server closed the table when the player walked away')
print('done')
