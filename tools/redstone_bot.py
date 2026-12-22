# Scripted Java 26.4.1 test of redstone against a creative-mode Flint: placing wire between a
# lever and a lamp (the wire connects), pulling the lever (wire powers, lamp lights, the
# lamp's 4-tick turn-off delay), a repeater's delay cycling and its 2-tick delay, a note
# block playing when tuned, the lamp going out when the wire is broken, a piston
# pushing stone out and retracting (block events, head, moved block), a dispenser
# firing an item, tripwire hooks attaching across string and tripped by the player walking
# into it, rails joining and a powered rail switched by a lever, a dispenser hatching a
# spawn egg, buckets: a water bucket poured on the ground spreads, an empty bucket takes
# the source back, and fire: flint and steel lights netherrack and a nether portal in an
# obsidian frame.
#
#   VANILLA_BLOCKS=/tmp/gen/out/reports/blocks.json python3 tools/redstone_bot.py <host> <port> <out-dir>
import sys, os, json, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
REPORTS = os.path.dirname(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json'))
REG = json.load(open(os.path.join(REPORTS, 'registries.json')))
ITEM = {k.split(':')[1]: v['protocol_id'] for k, v in REG['minecraft:item']['entries'].items()}
BLOCKS = json.load(open(os.path.join(REPORTS, 'blocks.json')))
STATE = {}
for name, b in BLOCKS.items():
    for s in b['states']:
        STATE[s['id']] = (name.split(':')[1], s.get('properties', {}))
javabot.setup(HOST, PORT, OUT, ITEM)

a = join('Redstone')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
row = z + 2
LX, WX, RX, MX = x + 1, x + 2, x + 3, x + 4      # lever, wire, repeater, lamp

def block_at(pos):
    ups = [e[2] for e in a.events if e[0] == 'block_update' and e[1] == pos]
    return STATE.get(ups[-1]) if ups else None

def updates_of(pos):
    return [STATE.get(e[2]) for e in a.events if e[0] == 'block_update' and e[1] == pos]

# Look east so the repeater faces west (input from the west, output east).
a.look(-90.0, 0.0); a.pump(0.1)
a.place('lever', LX, y, row)
a.place('redstone_lamp', MX, y, row)
a.place('redstone', WX, y, row)
a.place('repeater', RX, y, row)
a.pump(0.3)
w = block_at((WX, y, row))
expect(bool(w) and w[0] == 'redstone_wire' and w[1]['east'] == 'side' and w[1]['west'] == 'side', f'the wire connects to the lever and the repeater: {w}')
r = block_at((RX, y, row))
expect(bool(r) and r[0] == 'repeater' and r[1]['facing'] == 'west', f'the repeater faces away from the player: {r}')

# Pull the lever: the wire powers at once, the lamp after the repeater's 2 ticks.
a.events.clear()
a.use_on(LX, y, row, 1); t0 = time.time(); a.pump(0.5)
lv = block_at((LX, y, row))
expect(bool(lv) and lv[1]['powered'] == 'true', f'the lever is on: {lv}')
w = block_at((WX, y, row))
expect(bool(w) and w[1]['power'] == '15', f'the wire carries 15: {w}')
r = block_at((RX, y, row))
expect(bool(r) and r[1]['powered'] == 'true', f'the repeater turned on: {r}')
m = block_at((MX, y, row))
expect(bool(m) and m[1]['lit'] == 'true', f'the lamp is lit: {m}')
# Each changed block is sent once per change, never with stale in-between states.
expect(len(updates_of((WX, y, row))) == 1, f'one update for the wire: {updates_of((WX, y, row))}')

# Off again: the lamp waits 4 ticks after the repeater (2 ticks).
a.events.clear()
a.use_on(LX, y, row, 1); a.pump(0.12)
m = block_at((MX, y, row))
expect(m is None or m[1]['lit'] == 'true', f'the lamp is still lit right after: {m}')
a.pump(0.6)
m = block_at((MX, y, row))
expect(bool(m) and m[1]['lit'] == 'false', f'the lamp went out: {m}')

# Right-click the repeater: delay 2.
a.events.clear()
a.use_on(RX, y, row, 1); a.pump(0.3)
r = block_at((RX, y, row))
expect(bool(r) and r[1]['delay'] == '2', f'the repeater delay cycles to 2: {r}')

# A note block on stone: tuning plays it (block event 0, note 1).
NX = x + 6
a.place('stone', NX, y, row)
a.place('note_block', NX, y + 1, row)
a.pump(0.2)
nb = block_at((NX, y + 1, row))
expect(bool(nb) and nb[1]['instrument'] == 'basedrum', f'a note block on stone is a bass drum: {nb}')
a.events.clear()
a.use_on(NX, y + 1, row, 2); a.pump(0.3)
nb = block_at((NX, y + 1, row))
expect(bool(nb) and nb[1]['note'] == '1', f'tuning raises the note: {nb}')
expect(any(e[0] == 'block_event' and e[1] == (NX, y + 1, row) for e in a.events), 'the note block played (block event)')

# Lever on, then break the wire: the lamp goes out.
a.use_on(LX, y, row, 1); a.pump(0.5)
m = block_at((MX, y, row))
expect(bool(m) and m[1]['lit'] == 'true', f'the lamp is lit again: {m}')
a.events.clear()
a.dig(WX, y, row); a.pump(0.8)
w = block_at((WX, y, row))
expect(bool(w) and w[0] == 'air', f'the wire was broken: {w}')
m = block_at((MX, y, row))
expect(bool(m) and m[1]['lit'] == 'false', f'the lamp went out without its wire: {m}')

# A piston (placed while looking east, so it faces west) pushes stone when its lever is
# pulled: the block event comes first, then the head and the moved stone two ticks later.
row2 = z + 4
PX = x + 3
a.place('stone', PX - 1, y, row2)
a.place('piston', PX, y, row2)
a.place('lever', PX + 1, y, row2)
a.pump(0.3)
pz = block_at((PX, y, row2))
expect(bool(pz) and pz[0] == 'piston' and pz[1]['facing'] == 'west', f'the piston faces the player: {pz}')
a.events.clear()
a.use_on(PX + 1, y, row2, 1); a.pump(0.6)
ev = [e for e in a.events if e[0] == 'block_event' and e[1] == (PX, y, row2)]
expect(bool(ev) and ev[0][2] == 0 and ev[0][3] == 4, f'the piston extends (block event 0, west): {ev}')
h = block_at((PX - 1, y, row2))
expect(bool(h) and h[0] == 'piston_head' and h[1]['facing'] == 'west', f'its head is out: {h}')
st_ = block_at((PX - 2, y, row2))
expect(bool(st_) and st_[0] == 'stone', f'the stone moved one block: {st_}')
pz = block_at((PX, y, row2))
expect(bool(pz) and pz[1]['extended'] == 'true', f'the piston is extended: {pz}')
a.events.clear()
a.use_on(PX + 1, y, row2, 1); a.pump(0.6)
ev = [e for e in a.events if e[0] == 'block_event' and e[1] == (PX, y, row2)]
expect(bool(ev) and ev[0][2] == 1, f'the piston retracts (block event 1): {ev}')
h = block_at((PX - 1, y, row2))
expect(bool(h) and h[0] == 'air', f'the head is gone: {h}')
expect(block_at((PX - 2, y, row2)) is None, 'the stone stays where it was pushed')
pz = block_at((PX, y, row2))
expect(bool(pz) and pz[1]['extended'] == 'false', f'the piston is retracted: {pz}')

# A dispenser (placed looking east, so it faces west) holding cobblestone fires when the
# lever beside it is pulled: the click and smoke level events, and one item flying out.
ITEM_ENTITY = 74
row3 = z + 6
DX = x + 3
for k in range(1, 4):                    # into reach (6 blocks from the eyes)
    a.move(a.pos[0], a.pos[1], a.pos[2] + 1); a.pump(0.05)
a.place('dispenser', DX, y, row3)
a.place('lever', DX + 1, y, row3)
a.pump(0.2)
d = block_at((DX, y, row3))
expect(bool(d) and d[0] == 'dispenser' and d[1]['facing'] == 'west', f'the dispenser faces the player: {d}')
a.creative(36, 'cobblestone', 3); a.pump(0.2)
a.events.clear()
a.use_on(DX, y, row3, 1); a.pump(0.4)
expect(bool(a.opened()), 'the dispenser screen opened')
a.click(36, mode=1); a.pump(0.3)
expect(a.slot(0) == (ITEM['cobblestone'], 3), f'shift-click put the cobblestone in the dispenser: {a.slot(0)}')
a.close(); a.pump(0.2)
a.events.clear()
a.use_on(DX + 1, y, row3, 1); a.pump(0.6)
lev = [e for e in a.events if e[0] == 'level_event' and e[2] == (DX, y, row3)]
expect(any(e[1] == 1000 for e in lev) and any(e[1] == 2000 and e[3] == 4 for e in lev), f'click and smoke out of the west face: {lev}')
drops = [e for e in a.events if e[0] == 'add_entity' and e[2] == ITEM_ENTITY]
expect(len(drops) == 1, f'one cobblestone flew out: {drops}')
d = block_at((DX, y, row3))
expect(bool(d) and d[1]['triggered'] == 'true', f'the dispenser is triggered while powered: {d}')
a.events.clear()
a.use_on(DX, y, row3, 1); a.pump(0.4)
expect(a.slot(0) == (ITEM['cobblestone'], 2), f'two cobblestone are left: {a.slot(0)}')
a.close(); a.pump(0.2)

# Tripwire: hooks on two walls facing each other attach when the second one goes in (with
# string between them); the player walking into the string powers them, and once off it
# they let go 10 ticks later. First walk (a block at a time) to just south of where the
# string goes, so it is in reach.
row4 = z + 8
TX = x + 2
px, py, pz = a.pos
for k in range(1, int(row4 + 2.5 - pz) + 1):
    a.move(px, py, pz + k); a.pump(0.05)
for k in range(1, int(TX + 2.5 - px) + 1):
    a.move(px + k, py, row4 + 2.5); a.pump(0.05)
a.look(-90.0, 0.0); a.pump(0.1)          # looking east: the hook faces west
a.place('stone', TX - 1, y, row4)
a.place('stone', TX + 5, y, row4)
a.place('tripwire_hook', TX + 4, y, row4)
for i in range(1, 4):
    a.place('string', TX + i, y, row4)
a.look(90.0, 0.0); a.pump(0.1)           # looking west: the hook faces east
a.events.clear()
a.place('tripwire_hook', TX, y, row4)
a.pump(0.3)
h1, h2 = block_at((TX, y, row4)), block_at((TX + 4, y, row4))
expect(bool(h1) and h1[1]['facing'] == 'east' and h1[1]['attached'] == 'true', f'the second hook faces east and attaches: {h1}')
expect(bool(h2) and h2[1]['facing'] == 'west' and h2[1]['attached'] == 'true', f'and the first hook attaches too: {h2}')
strs = [block_at((TX + i, y, row4)) for i in range(1, 4)]
expect(all(s_ and s_[1]['attached'] == 'true' and s_[1]['east'] == 'true' and s_[1]['west'] == 'true' for s_ in strs), f'the string is attached and joined up: {strs}')
expect(('sound', 'minecraft:block.tripwire.attach') in a.events, 'with the attach click')
# Step onto the middle string.
a.move(TX + 2.5, y, row4 + 1.5); a.pump(0.1)
a.events.clear()
a.move(TX + 2.5, y, row4 + 0.5); a.pump(0.4)
s2 = block_at((TX + 2, y, row4))
h1 = block_at((TX, y, row4))
expect(bool(s2) and s2[1]['powered'] == 'true', f'the string is pressed under the player: {s2}')
expect(bool(h1) and h1[1]['powered'] == 'true', f'and the hooks are powered: {h1}')
expect(('sound', 'minecraft:block.tripwire.click_on') in a.events, 'with the click-on sound')
a.events.clear()
a.move(TX + 2.5, y, row4 + 1.5); a.pump(0.2)
a.move(TX + 2.5, y, row4 + 2.5); a.pump(1.0)
h1 = block_at((TX, y, row4))
expect(bool(h1) and h1[1]['powered'] == 'false' and h1[1]['attached'] == 'true', f'stepping off lets the hooks go: {h1}')
expect(('sound', 'minecraft:block.tripwire.click_off') in a.events, 'with the click-off sound')

# Rails placed looking east run east-west; a lever beside a powered rail powers it and the
# rail joined to it.
row5 = row4 + 4
a.look(-90.0, 0.0); a.pump(0.1)
a.place('rail', TX, y, row5)
a.place('powered_rail', TX + 2, y, row5)
a.place('powered_rail', TX + 3, y, row5)
a.place('lever', TX + 4, y, row5)
r1, p1 = block_at((TX, y, row5)), block_at((TX + 2, y, row5))
expect(bool(r1) and r1[1]['shape'] == 'east_west', f'the rail runs east-west: {r1}')
expect(bool(p1) and p1[1]['shape'] == 'east_west', f'and so do the powered rails: {p1}')
a.use_on(TX + 4, y, row5, 1); a.pump(0.4)
p1, p2 = block_at((TX + 2, y, row5)), block_at((TX + 3, y, row5))
expect(bool(p2) and p2[1]['powered'] == 'true', f'the lever powers the powered rail next to it: {p2}')
expect(bool(p1) and p1[1]['powered'] == 'true', f'and the one joined to it: {p1}')

# A dispenser holding a pig spawn egg hatches a pig in front of it.
PIG = REG['minecraft:entity_type']['entries']['minecraft:pig']['protocol_id']
row6 = row5 + 2
EX = TX + 2
a.look(-90.0, 0.0); a.pump(0.1)
a.place('dispenser', EX, y, row6)
a.place('lever', EX + 1, y, row6)
a.creative(36, 'pig_spawn_egg', 1); a.pump(0.2)
a.use_on(EX, y, row6, 1); a.pump(0.4)
a.click(36, mode=1); a.pump(0.3)
a.close(); a.pump(0.2)
a.events.clear()
a.use_on(EX + 1, y, row6, 1); a.pump(0.6)
pigs = [e for e in a.events if e[0] == 'add_entity' and e[2] == PIG]
expect(len(pigs) == 1, f'the spawn egg hatched a pig: {[e for e in a.events if e[0] == "add_entity"]}')

# Buckets: walk somewhere open, pour water (it spreads), then take the source back.
for k in range(1, 9):
    a.move(TX + 2.5, y, row4 + 2.5 + k); a.pump(0.05)
BZ = row6 + 7
a.creative(36, 'water_bucket', 1); a.pump(0.2)
a.events.clear()
yaw, pitch = a.look_at(TX + 2.5, y, BZ + 0.5); a.pump(0.1)
a.use_item(yaw, pitch); a.pump(0.8)
src = block_at((TX + 2, y, BZ))
expect(bool(src) and src[0] == 'water' and src[1]['level'] == '0', f'the water bucket poured a source: {src}')
side = block_at((TX + 3, y, BZ))
expect(bool(side) and side[0] == 'water' and side[1]['level'] == '1', f'and the water spread: {side}')
a.creative(36, 'bucket', 1); a.pump(0.2)
a.events.clear()
yaw, pitch = a.look_at(TX + 2.5, y + 0.8, BZ + 0.5); a.pump(0.1)
a.use_item(yaw, pitch); a.pump(0.4)
ups = updates_of((TX + 2, y, BZ))
expect(bool(ups) and ups[0] and ups[0][0] == 'air', f'the empty bucket took the source: {ups[:2]}')
got = [k for k, v in a.slots.items() if v[0] == ITEM['water_bucket']]
expect(bool(got), f'and the player got a water bucket: {got}')

# Fire, away from the water: flint and steel on netherrack lights a fire on top; inside an
# obsidian frame (2 wide, 3 tall inside) it lights a nether portal along x.
a.pump(2.5)
FX, FZ = x - 1, row4 + 8
a.place('netherrack', FX, y, FZ)
a.creative(36, 'flint_and_steel', 1); a.pump(0.2)
a.events.clear()
a.use_on(FX, y, FZ, 1); a.pump(0.4)
f = block_at((FX, y + 1, FZ))
expect(bool(f) and f[0] == 'fire' and f[1]['age'] == '0', f'flint and steel lit a fire on the netherrack: {f}')
OX, OZ = x - 1, row4 + 6
for k in range(1, 4):                    # the frame's far corner has to be in reach
    a.move(a.pos[0] - 1, a.pos[1], a.pos[2]); a.pump(0.05)
for dx in range(4):
    a.place('obsidian', OX + dx, y, OZ)
for dx in (0, 3):
    for dy in range(1, 5):
        a.place('obsidian', OX + dx, y + dy, OZ)
a.creative(36, 'obsidian', 1); a.pump(0.1)
a.use_on(OX, y + 4, OZ, 5); a.pump(0.2)
a.use_on(OX + 3, y + 4, OZ, 4); a.pump(0.2)
a.creative(36, 'flint_and_steel', 1); a.pump(0.2)
a.events.clear()
a.use_on(OX + 1, y, OZ, 1); a.pump(0.5)
inside = [block_at((OX + dx, y + dy, OZ)) for dx in (1, 2) for dy in (1, 2, 3)]
expect(all(b and b[0] == 'nether_portal' and b[1]['axis'] == 'x' for b in inside), f'flint and steel in the frame lit a nether portal: {inside}')
