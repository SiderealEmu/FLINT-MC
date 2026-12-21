#!/usr/bin/env python3
# Scripted Java 26.4.1 test of leads against a server on a flat world (Flint, or vanilla
# for comparison): a lead goes onto a mob and the client is told who holds it; the next
# click takes it off and the lead drops; a click on a fence ties what the player holds to
# a knot (a new entity at the fence block), a client that joins later sees the lead, and a
# click on the knot takes the mob back; sneaking ties a held mob to another mob; shears
# cut leads; a lead snaps when its holder is too far; a knot goes with its fence; a
# monster takes no lead, a boat does; a creative player keeps the lead.
#
# The server needs RCON (the bot sets up mobs and reads entity data through it):
#   python3 tools/lead_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Leader'
LEASH_KNOT = 79
SET_ENTITY_LINK = 103
SB_INTERACT = 26
UP = 1
NEUTRAL, PLAYERS = 6, 7
javabot.setup(HOST, PORT, OUT, {})
# Vanilla names its sounds by registry id: the names come from its registries report.
REG = os.environ.get('VANILLA_REGISTRIES', '/tmp/gen/out/reports/registries.json')
if os.path.exists(REG):
    javabot.SOUNDS.update({v['protocol_id']: k for k, v in json.load(open(REG))['minecraft:sound_event']['entries'].items()})


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b'\0\0'
        self.s.sendall(struct.pack('<iii', len(body) + 8, self.id, kind) + body)
        n = struct.unpack('<i', self._read(4))[0]
        return self._read(n)[8:-2].decode(errors='replace')

    def _read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b


rcon = Rcon(RPORT, RPASS)
born = {}        # entity id -> the position it appeared at
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            born[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == SET_ENTITY_LINK:
            self.events.append(('link',) + struct.unpack('>ii', d[:8]))
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
a.send(54, struct.pack('>h', 0))   # the first hotbar slot in hand, whatever an earlier run left
rcon.cmd(f'clear {NAME}')
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode survival {NAME}')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 8} {y} {z - 10} {x + 8} {y + 7} {z + 30} air')
rcon.cmd(f'fill {x - 8} {y - 1} {z - 10} {x + 8} {y - 1} {z + 30} grass_block')
rcon.cmd('gamerule spawn_mobs false')
rcon.cmd('kill @e[type=!player]')
a.pump(0.3)
rcon.cmd('kill @e[type=item]')
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def hold(item):
    rcon.cmd(f'item replace entity {NAME} weapon.mainhand with {item}'); a.pump(0.2)


def held():
    """What the player holds: (name, count), or ('air', 0)."""
    name = data(NAME, 'SelectedItem.id')
    if name is None:
        return ('air', 0)
    return (name.strip('"').replace('minecraft:', ''), int(nums(data(NAME, 'SelectedItem.count'))[0]))


def summon(kind, px, pz, tag, nbt=''):
    """Summon something that stands still; returns its entity id."""
    mark = len(a.events)
    rcon.cmd(f'summon {kind} {px} {y} {pz} {{Tags:["{tag}"]{nbt}}}'); a.pump(0.4)
    new = [e[1] for e in a.events[mark:] if e[0] == 'add_entity']
    return new[0] if new else -1


def click(eid, sneaking=False):
    a.send(SB_INTERACT, vi(eid) + vi(0) + b'\x00' + (b'\x01' if sneaking else b'\x00')); a.pump(0.4)


def links(since, eid, who=None):
    """The holders the client was told for an entity (0: nobody)."""
    who = who or a
    return [e[2] for e in who.events[since:] if e[0] == 'link' and e[1] == eid]


def heard(name, since, source=None):
    return any(s[0].replace('minecraft:', '') == name and (source is None or s[1] == source) for s in a.sounds[since:])


def leads():
    out = rcon.cmd('execute if entity @e[type=item,nbt={Item:{id:"minecraft:lead"}}]')
    found = re.search(r'Count: (\d+)', out)
    return int(found.group(1)) if found else 0


def gone(eid, since=0):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events[since:])


def clean():
    rcon.cmd('kill @e[type=!player]'); a.pump(0.3); rcon.cmd('kill @e[type=item]'); rcon.cmd(f'clear {NAME}'); a.pump(0.3)


# ---- A lead goes on, and comes off with the next click.
cow = summon('cow', x + 3.5, z + 0.5, 'c1', ',NoAI:1b')
hold('lead 2')
mark, n = len(a.events), len(a.sounds)
click(cow)
ok &= expect(links(mark, cow) == [a.id], f'the client is told who holds the cow: {links(mark, cow)} (player {a.id})')
ok &= expect(heard('item.lead.tied', n, NEUTRAL), f'tying is heard: {[s[:2] for s in a.sounds[n:]]}')
ok &= expect(held() == ('lead', 1), f'one lead is used: {held()}')
uuid = nums(data('@e[tag=c1,limit=1]', 'leash.UUID'))
mine = nums(data(NAME, 'UUID'))
ok &= expect(len(uuid) == 4 and uuid == mine, f'the cow\'s data names its holder by UUID: {uuid} {mine}')
mark, n = len(a.events), len(a.sounds)
click(cow)
ok &= expect(links(mark, cow) == [0], f'the next click takes the lead off: {links(mark, cow)}')
ok &= expect(heard('item.lead.untied', n, NEUTRAL) and leads() == 1 and data('@e[tag=c1,limit=1]', 'leash') is None,
             f'heard, and the lead lies on the ground: {leads()} {data("@e[tag=c1,limit=1]", "leash")}')
rcon.cmd('kill @e[type=item]')

# ---- A fence takes what the player holds: a knot appears on it.
fx, fz = x + 1, z + 2
rcon.cmd(f'setblock {fx} {y} {fz} oak_fence')
click(cow)
mark, n = len(a.events), len(a.sounds)
a.use_on(fx, y, fz, UP); a.pump(0.5)
knots = [e[1] for e in a.events[mark:] if e[0] == 'add_entity' and e[2] == LEASH_KNOT]
knot = knots[0] if knots else -1
ok &= expect(len(knots) == 1 and born.get(knot) == [float(fx), float(y), float(fz)], f'a knot appears at the fence block: {[born.get(k) for k in knots]}')
ok &= expect(links(mark, cow) == [knot], f'and the cow hangs on it: {links(mark, cow)} (knot {knot})')
ok &= expect(heard('item.lead.tied', n, NEUTRAL), 'heard as tying')
tied = nums(data('@e[tag=c1,limit=1]', 'leash'))
ok &= expect(tied == [fx, y, fz], f'the cow\'s data names the fence block: {tied}')
kpos = nums(data('@e[type=leash_knot,limit=1]', 'Pos'))
ok &= expect(kpos == [fx + 0.5, y + 0.375, fz + 0.5], f'the knot sits low in the fence: {kpos}')

# ---- Someone who joins later sees the lead.
b = join('Leader2')
b.pump(0.5)
seen = [e[2] for e in b.events if e[0] == 'link' and e[1] == cow]
ok &= expect(seen == [knot], f'a client that joins later is told about the lead: {seen}')
b.sock.close()
a.pump(0.3)

# ---- A click on the knot takes the cow back; the empty knot goes.
mark, n = len(a.events), len(a.sounds)
click(knot)
ok &= expect(links(mark, cow) == [a.id] and gone(knot, mark), f'a click on the knot takes the cow back and the knot goes: {links(mark, cow)} {gone(knot, mark)}')
ok &= expect(leads() == 0 and held() == ('air', 0), f'no lead is dropped for that: {leads()} {held()}')

# ---- Sneaking ties what is held to another mob; shears cut it loose.
cow2 = summon('cow', x + 3.5, z - 1.5, 'c2', ',NoAI:1b')
a.sneak(True); a.pump(0.2)
mark, n = len(a.events), len(a.sounds)
click(cow2, True)
ok &= expect(links(mark, cow) == [cow2], f'sneaking, a click on another cow ties the first to it: {links(mark, cow)} (cow {cow2})')
ok &= expect(heard('item.lead.tied', n, NEUTRAL), 'heard as tying')
a.sneak(False); a.pump(0.2)
hold('shears')
mark, n = len(a.events), len(a.sounds)
click(cow2)
ok &= expect(links(mark, cow) == [0] and leads() == 1, f'shears on the holder cut the lead: {links(mark, cow)} {leads()}')
ok &= expect(heard('item.shears.snip', n, PLAYERS), f'with a snip: {[s[:2] for s in a.sounds[n:]]}')
damage = nums(data(NAME, 'SelectedItem.components."minecraft:damage"'))
ok &= expect(damage == [1.0], f'and the shears wear: {damage}')
clean()

# ---- A lead snaps when its holder is too far.
boat = summon('oak_boat', x + 3.5, z + 0.5, 'b1')
hold('lead')
mark = len(a.events)
click(boat)
ok &= expect(links(mark, boat) == [a.id] and held() == ('air', 0), f'a boat takes a lead: {links(mark, boat)} {held()}')
mark, n = len(a.events), len(a.sounds)
rcon.cmd(f'tp {NAME} {x + 0.5} {y} {z + 20.5}'); a.pump(0.6)
ok &= expect(links(mark, boat) == [0] and leads() == 1, f'twenty blocks away the lead has snapped: {links(mark, boat)} {leads()}')
ok &= expect(heard('item.lead.break', n, NEUTRAL), f'with its own sound: {[s[:2] for s in a.sounds[n:]]}')
rcon.cmd(f'tp {NAME} {x + 0.5} {y} {z + 0.5}'); a.pump(0.5)
clean()

# ---- A knot goes with its fence.
rcon.cmd(f'setblock {fx} {y} {fz} oak_fence')
mark = len(a.events)
cow = summon('cow', x + 2.5, z + 4.5, 'c3', f',NoAI:1b,leash:[I;{fx},{y},{fz}]')
a.pump(0.3)
knots = [e[1] for e in a.events[mark:] if e[0] == 'add_entity' and e[2] == LEASH_KNOT]
knot = knots[0] if knots else -1
ok &= expect(len(knots) == 1 and links(mark, cow) == [knot], f'a cow summoned with a lead to a fence gets its knot, and the client hears of the lead once: {knots} {links(mark, cow)}')
mark, n = len(a.events), len(a.sounds)
rcon.cmd(f'setblock {fx} {y} {fz} air'); a.pump(5.6)
ok &= expect(gone(knot, mark) and links(mark, cow) == [0], f'within a hundred ticks of losing its fence the knot is gone: {gone(knot, mark)} {links(mark, cow)}')
ok &= expect(heard('item.lead.untied', n, NEUTRAL) and leads() == 1, f'and the lead drops: {leads()}')
clean()

# ---- Monsters take no lead; a creative player keeps the lead.
zombie = summon('zombie', x + 3.5, z + 0.5, 'z1', ',NoAI:1b')
hold('lead')
mark = len(a.events)
click(zombie)
ok &= expect(links(mark, zombie) == [] and held() == ('lead', 1), f'a zombie takes no lead: {links(mark, zombie)} {held()}')
rcon.cmd('kill @e[tag=z1]')
rcon.cmd(f'gamemode creative {NAME}'); a.pump(0.3)
cow = summon('cow', x + 3.5, z - 1.5, 'c4', ',NoAI:1b')
mark = len(a.events)
click(cow)
click(cow)
ok &= expect(links(mark, cow) == [a.id, 0] and held() == ('lead', 1) and leads() == 0, f'a creative player keeps the lead and gets none back: {links(mark, cow)} {held()} {leads()}')
clean()
rcon.cmd(f'setblock {fx} {y} {fz} air')
if os.environ.get('LEAD_DEBUG'):
    print('sounds', [s_[:2] for s_ in a.sounds])
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
