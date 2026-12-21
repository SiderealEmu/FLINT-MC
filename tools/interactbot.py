# Helpers shared by the block interaction bots (signs, books, jukeboxes, pots...): a javabot
# client that also reads block entity NBT, chat, the sign and book screens and sounds sent by registry
# id (as vanilla sends them), so the same script runs against Flint and a vanilla server.
#
# Item, sound and block ids come from vanilla's data generator reports (not in the repo):
#   java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports --output <dir>
# with VANILLA_REPORTS=<dir>/reports (default /tmp/gen/generated/reports).
import os, json, struct, hashlib, uuid
import javabot
from javabot import vi, rvi, st, pos_long, unpos

REPORTS = os.environ.get('VANILLA_REPORTS', '/tmp/gen/generated/reports')
_reg = json.load(open(f'{REPORTS}/registries.json'))
ITEM = {k.split(':')[1]: v['protocol_id'] for k, v in _reg['minecraft:item']['entries'].items()}
ITEM_NAME = {v: k for k, v in ITEM.items()}
SOUND = {v['protocol_id']: k for k, v in _reg['minecraft:sound_event']['entries'].items()}
COMPONENT = {k.split(':')[1]: v['protocol_id'] for k, v in _reg['minecraft:data_component_type']['entries'].items()}
BLOCK_ENTITY = {v['protocol_id']: k.split(':')[1] for k, v in _reg['minecraft:block_entity_type']['entries'].items()}
ENTITY = {k.split(':')[1]: v['protocol_id'] for k, v in _reg['minecraft:entity_type']['entries'].items()}
ENTITY = {k.split(':')[1]: v['protocol_id'] for k, v in _reg['minecraft:entity_type']['entries'].items()}
STATE = {}
for _name, _b in json.load(open(f'{REPORTS}/blocks.json')).items():
    for _s in _b['states']:
        STATE[_s['id']] = (_name.split(':')[1], _s.get('properties', {}))

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

def snbt(text):
    """What /data get printed, as Python values (compounds as dicts, so two answers compare
    equal whatever order their fields were printed in). None stays None."""
    if text is None:
        return None
    t = text.strip()
    def value(i):
        while t[i] == ' ': i += 1
        if t[i] == '{':
            d = {}; i += 1
            while True:
                while t[i] in ' ,': i += 1
                if t[i] == '}': return d, i + 1
                if t[i] == '"':
                    j = t.index('"', i + 1); k = t[i + 1:j]; i = j + 1
                else:
                    j = t.index(':', i); k = t[i:j]; i = j
                i = t.index(':', i) + 1
                d[k], i = value(i)
        if t[i] == '[':
            l = []; i += 1
            if t[i:i + 2] in ('B;', 'I;', 'L;'): i += 2
            while True:
                while t[i] in ' ,': i += 1
                if t[i] == ']': return l, i + 1
                v, i = value(i); l.append(v)
        if t[i] in '"\'':
            q = t[i]; j = i + 1; out = ''
            while t[j] != q:
                if t[j] == '\\': j += 1
                out += t[j]; j += 1
            return out, j + 1
        j = i
        while j < len(t) and t[j] not in ',}]': j += 1
        return t[i:j].strip(), j
    return value(0)[0]

def ops_json(*names):
    return json.dumps([{'uuid': offline_uuid(n), 'name': n, 'level': 4, 'bypassesPlayerLimit': False} for n in names], indent=2)

def nbt_payload(t, b, i):
    if t == 1: return struct.unpack('>b', b[i:i+1])[0], i + 1
    if t == 2: return struct.unpack('>h', b[i:i+2])[0], i + 2
    if t == 3: return struct.unpack('>i', b[i:i+4])[0], i + 4
    if t == 4: return struct.unpack('>q', b[i:i+8])[0], i + 8
    if t == 5: return struct.unpack('>f', b[i:i+4])[0], i + 4
    if t == 6: return struct.unpack('>d', b[i:i+8])[0], i + 8
    if t == 7:
        n = struct.unpack('>i', b[i:i+4])[0]; return list(b[i+4:i+4+n]), i + 4 + n
    if t == 8:
        n = struct.unpack('>H', b[i:i+2])[0]; return b[i+2:i+2+n].decode('utf8', 'replace'), i + 2 + n
    if t == 9:
        et = b[i]; n = struct.unpack('>i', b[i+1:i+5])[0]; i += 5; out = []
        for _ in range(n):
            v, i = nbt_payload(et, b, i); out.append(v)
        return out, i
    if t == 10:
        out = {}
        while True:
            et = b[i]; i += 1
            if et == 0: return out, i
            n = struct.unpack('>H', b[i:i+2])[0]; key = b[i+2:i+2+n].decode(); i += 2 + n
            out[key], i = nbt_payload(et, b, i)
    if t in (11, 12):
        n = struct.unpack('>i', b[i:i+4])[0]; i += 4; w = 4 if t == 11 else 8
        return list(struct.unpack('>' + ('i' if t == 11 else 'q') * n, b[i:i+n*w])), i + n * w
    raise ValueError(f'nbt tag {t}')

def nbt(b, i=0):
    """Network NBT (no root name): (value or None, next offset)."""
    t = b[i]
    if t == 0: return None, i + 1
    return nbt_payload(t, b, i + 1)

def nbt_string(s):
    """A string as network NBT (a plain text component on the wire)."""
    s = s.encode()
    return b'\x08' + struct.pack('>H', len(s)) + s

def plain(c):
    """The plain text of a text component read from NBT."""
    if isinstance(c, str): return c
    if isinstance(c, list): return ''.join(plain(x) for x in c)
    if isinstance(c, dict):
        if '' in c and len(c) == 1: return plain(c[''])   # a wrapped entry of a mixed list
        s = c.get('text', '')
        if 'translate' in c: s += c['translate'] + ''.join(' ' + plain(x) for x in c.get('with', []))
        return s + ''.join(plain(x) for x in c.get('extra', []))
    return str(c)

class Bot(javabot.Client):
    """A javabot client that also records block entity NBT, chat lines, sign editors opened,
    the action bar and sounds named through the sound registry."""
    def __init__(self, name, out):
        self.chat = []; self.signs = []; self.bars = []; self.swings = []
        self.registries = {}    # synced registries: name -> entry names in network order
        self.also = []      # bots that only watch: read along, so they do not fall behind
        super().__init__(name, out)

    def pump(self, secs):
        super().pump(secs)
        for o in self.also:
            javabot.Client.pump(o, 0.02)

    def on_packet(self, pid, data):
        if self.state == 'config' and pid == 7:
            try:
                self.registry(data)
            except Exception as e:
                print(self.name, 'could not read a registry', repr(e))
        if self.state == 'play':
            try:
                self.extra(pid, data)
            except Exception as e:      # a packet this bot reads wrongly must not stop the run
                print(self.name, 'could not read packet', pid, repr(e))
        super().on_packet(pid, data)

    def registry(self, data):
        n, j = rvi(data, 0); name = data[j:j+n].decode(); j += n
        count, j = rvi(data, j); names = []
        for _ in range(count):
            n, j = rvi(data, j); names.append(data[j:j+n].decode()); j += n
            j += 1
            if data[j-1]: _, j = nbt(data, j)
        self.registries[name] = names

    def extra(self, pid, data):
        if pid == 125:
            c, j = nbt(data); self.chat.append(plain(c)); self.events.append(('chat', plain(c), data[j]))
        elif pid == 90:
            c, _ = nbt(data); self.bars.append(plain(c)); self.events.append(('bar', plain(c)))
        elif pid == 62:
            p = unpos(struct.unpack('>q', data[:8])[0]); slot, _ = rvi(data, 8)
            self.signs.append((p, slot)); self.events.append(('sign_editor', p, slot))
        elif pid == 124:
            eid, j = rvi(data, 0); self.swings.append(eid); self.events.append(('swing', eid))
        elif pid == 60:
            self.events.append(('open_book', rvi(data, 0)[0]))     # the hand: 0 main, 1 off
        elif pid == 87:
            # Several blocks of one chunk section changed in the same tick: vanilla sends them
            # together. Recorded as single block updates.
            sec = struct.unpack('>Q', data[:8])[0]
            sx, sz, sy = sec >> 42, sec >> 20 & 0x3fffff, sec & 0xfffff
            if sx >= 1 << 21: sx -= 1 << 22
            if sz >= 1 << 21: sz -= 1 << 22
            if sy >= 1 << 19: sy -= 1 << 20
            n, j = rvi(data, 8)
            for _ in range(n):
                v = 0; shift = 0
                while True:
                    c = data[j]; j += 1; v |= (c & 0x7f) << shift; shift += 7
                    if not c & 0x80: break
                at = v & 0xfff
                self.events.append(('block_update', [sx * 16 + (at >> 8), sy * 16 + (at & 15), sz * 16 + (at >> 4 & 15)], v >> 12))
        elif pid == 120:
            h, j = rvi(data, 0)
            if h != 0:
                j0 = j; src, j = rvi(data, j)
                x, y, z, vol, pitch = struct.unpack('>iiiff', data[j:j+20])
                name = SOUND.get(h - 1, str(h - 1))
                self.sounds.append((name, src, (x / 8, y / 8, z / 8), round(vol, 4), round(pitch, 4)))
                self.events.append(('sound', name))

    def join(self):
        for _ in range(100):
            self.pump(0.05)
            if self.pos and self.id: break
        self.pump(0.5)
        self.origin = [int(v // 1) for v in self.pos]
        return self

    def fresh(self):
        """Read what is still on the way, then forget everything seen so far."""
        self.pump(0.15)
        if os.environ.get('BOT_TRACE'):     # what each step sent, to compare two servers
            kinds = {}
            for e in self.events:
                if e[0] in ('swing', 'block_update', 'block_entity', 'sign_editor', 'level_event', 'set_slot'):
                    k = e[0] + (':self' if e[0] == 'swing' and e[1] == self.id else '')
                    kinds[k] = kinds.get(k, 0) + 1
            print('TRACE', self.name, sorted(kinds.items()))
            if os.environ['BOT_TRACE'] == '2':      # and in full, relative to where the bot joined
                o = self.origin
                for e in self.events:
                    if e[0] in ('block_update', 'block_entity', 'level_event'):
                        at = e[2] if e[0] == 'level_event' else e[1]
                        what = STATE.get(e[2]) if e[0] == 'block_update' else BLOCK_ENTITY.get(e[2], e[2]) if e[0] == 'block_entity' else (e[1], e[3])
                        print('  ', self.name, e[0], tuple(at[i] - o[i] for i in range(3)), what)
        self.events.clear(); self.signs.clear(); self.chat.clear(); self.bars.clear(); self.swings.clear()

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd)); self.pump(secs)

    def wait(self, cond, secs=2.0):
        """Pump until cond() is true (returns it) or the time runs out (returns its last value)."""
        import time
        end = time.time() + secs
        while True:
            v = cond()
            if v or time.time() >= end: return v
            self.pump(0.05)

    def hold(self, item, count=1, comps=()):
        """Put an item (None: nothing) in hotbar slot 0, the held slot."""
        if item is None: self.send(57, struct.pack('>h', 36) + vi(0))
        else: self.creative(36, item, count, comps)
        self.pump(0.15)

    def click(self, pos, face=1, cursor=(0.5, 0.5, 0.5), hand=0):
        self.dig_seq += 1
        self.send(66, vi(hand) + pos_long(*pos) + vi(face) + struct.pack('>fff', *cursor) + b'\x00\x00' + vi(self.dig_seq))

    def sign_update(self, pos, lines, front=True):
        self.send(62, pos_long(*pos) + b''.join(st(l) for l in lines) + vi(1 if front else 0))

    def edit_book(self, slot, pages, title=None):
        """What the book and quill's editor sends when it closes: every page, and the title
        when the book is being signed."""
        self.send(24, vi(slot) + vi(len(pages)) + b''.join(st(p) for p in pages) + (b'\x01' + st(title) if title is not None else b'\x00'))

    def slot_click(self, slot, button=0, mode=0):
        """A click on a slot of the open screen (the inventory screen when none is open)."""
        javabot.Client.click(self, slot, button, mode)

    def button(self, button, window=None):
        """Press a button of the open screen (a lectern's page buttons, its take book button)."""
        self.send(17, vi(self.window if window is None else window) + vi(button))

    def block(self, pos):
        """The last block state sent for a position: (name, properties) or None."""
        u = [e[2] for e in self.events if e[0] == 'block_update' and tuple(e[1]) == tuple(pos)]
        return STATE.get(u[-1]) if u else None

    def entity(self, pos):
        """The last block entity data sent for a position: (type name, NBT dict) or None."""
        u = [e for e in self.events if e[0] == 'block_entity' and tuple(e[1]) == tuple(pos)]
        if not u: return None
        return BLOCK_ENTITY.get(u[-1][2], u[-1][2]), nbt(u[-1][3])[0]

    def heard(self, name):
        return any(e[0] == 'sound' and e[1] in (name, 'minecraft:' + name) for e in self.events)
