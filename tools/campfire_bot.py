# Scripted Java 26.4.1 test of campfires against a creative-mode Flint: placing one (lit,
# with signal smoke over a hay bale), putting food on it (shown through block entity data,
# four at most), the food cooking and dropping off after 30 seconds, a shovel putting it out
# (level event 1009), flint and steel lighting it again, a block placed against it, and its
# food spilling when broken. Phase "burn" runs on a survival server over the world phase 1
# left behind: standing in the lit campfire hurts.
#
#   python3 tools/campfire_bot.py <host> <port> <out-dir> [1|burn]
import sys, os, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PHASE = sys.argv[4] if len(sys.argv) > 4 else '1'
ITEM = {'campfire': 1553, 'beef': 1284, 'porkchop': 1120, 'chicken': 1286, 'mutton': 1440, 'cooked_beef': 1285,
        'wooden_shovel': 1049, 'flint_and_steel': 1028, 'hay_block': 596, 'dirt': 67}
javabot.setup(HOST, PORT, OUT, ITEM)
ITEM_ENTITY = 74
# Block states from vanilla's report, to read campfire properties.
BLOCKS = json.load(open(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json')))
STATE = {}
for name, b in BLOCKS.items():
    for st in b['states']:
        STATE[st['id']] = (name.split(':')[1], st.get('properties', {}))

a = join('Burner' if PHASE == 'burn' else 'Fire')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
row = z + 2
FX, HX, BX = x + 1, x + 3, x + 5      # campfire, campfire on hay, campfire to break

def block_at(pos):
    ups = [e[2] for e in a.events if e[0] == 'block_update' and e[1] == pos]
    return STATE.get(ups[-1]) if ups else None

def entity_items(pos):
    """Item ids named in the latest block entity data for a position."""
    bes = [e[3] for e in a.events if e[0] == 'block_entity' and e[1] == pos]
    return bes[-1] if bes else None

if PHASE == 'burn':
    a.pump(3.0)   # spawn protection (3 seconds) first
    a.move(FX + 0.5, y + 0.4375, row + 0.5); a.pump(0.2)   # standing on it
    a.events.clear()
    a.pump(2.5)
    hurt = [e[1] for e in a.events if e[0] == 'health']
    expect(bool(hurt) and min(hurt) < 20, f'standing in the lit campfire hurt: health {hurt[:6]}')
    expect(len(hurt) >= 3, f'again and again (every half second): {len(hurt)} hits in 2.5 s')
    a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
    print('done')
    sys.exit(0)

# ---- place a campfire; put food on it ----
a.move(FX + 0.5, y, z + 0.5); a.pump(0.1)
a.events.clear()
a.place('campfire', FX, y, row); a.pump(0.2)
st = block_at((FX, y, row))
expect(st and st[0] == 'campfire' and st[1]['lit'] == 'true' and st[1]['signal_fire'] == 'false', f'a lit campfire was placed: {st}')
a.events.clear()
a.creative(36, 'beef', 1); a.pump(0.15)
a.use_on(FX, y, row); a.pump(0.3)
be = entity_items((FX, y, row))
expect(be is not None and b'minecraft:beef' in be, f'the beef went on (block entity data with it): {be}')
for food in ('porkchop', 'chicken', 'mutton'):
    a.creative(36, food, 1); a.pump(0.15)
    a.use_on(FX, y, row); a.pump(0.25)
be = entity_items((FX, y, row))
expect(be is not None and all(f'minecraft:{f}'.encode() in be for f in ('beef', 'porkchop', 'chicken', 'mutton')), f'four foods on it: {be}')
a.events.clear()
a.creative(36, 'beef', 1); a.pump(0.15)
a.use_on(FX, y, row); a.pump(0.3)
expect(not any(e[0] == 'block_entity' for e in a.events), 'a fifth does not fit')
# (Vanilla resends the clicked block and the one above after every click: air there is fine.)
expect(not any(e[0] == 'block_update' and e[1] == (FX, y + 1, row) and e[2] != 0 for e in a.events), 'and food is never placed as a block')

# ---- a dirt block clicked onto it goes on top ----
a.creative(36, 'dirt', 1); a.pump(0.15)
a.events.clear()
a.use_on(BX - 1, y, row); a.pump(0.1)        # (a plain block, for comparison) nothing here
a.use_on(FX, y, row, 1); a.pump(0.3)
expect(any(e[0] == 'block_update' and e[1] == (FX, y + 1, row) and STATE.get(e[2], ('',))[0] == 'dirt' for e in a.events), 'dirt held against the campfire is placed on top of it')
a.dig(FX, y + 1, row); a.pump(0.2)

# ---- signal fire over hay ----
a.move(HX + 0.5, y, z + 0.5); a.pump(0.1)
a.place('hay_block', HX, y, row)
a.events.clear()
a.creative(36, 'campfire', 1); a.pump(0.1)
a.use_on(HX, y, row, 1); a.pump(0.3)
st = block_at((HX, y + 1, row))
expect(st and st[0] == 'campfire' and st[1]['signal_fire'] == 'true', f'a campfire on a hay bale makes signal smoke: {st}')
a.events.clear()
a.dig(HX, y, row); a.pump(0.3)
st = block_at((HX, y + 1, row))
expect(st and st[1]['signal_fire'] == 'false', f'and stops when the hay goes: {st}')

# ---- the food cooks and drops off ----
a.move(FX + 0.5, y, z + 0.5); a.pump(0.1)
a.events.clear()
print('waiting 30 seconds for the food to cook...')
a.pump(30.5)
drops = [e for e in a.events if e[0] == 'add_entity' and e[2] == ITEM_ENTITY]
be = entity_items((FX, y, row))
expect(len(drops) >= 4, f'thirty seconds later four cooked foods dropped off: {len(drops)} items')
expect(be is not None and b'minecraft:' not in be, f'and the campfire is empty: {be}')

# ---- a shovel puts it out, flint and steel lights it again ----
a.creative(36, 'wooden_shovel', 1); a.pump(0.15)
a.events.clear()
a.use_on(FX, y, row); a.pump(0.3)
st = block_at((FX, y, row))
expect(st and st[1]['lit'] == 'false', f'the shovel put it out: {st}')
expect(any(e[0] == 'level_event' and e[1] == 1009 for e in a.events), 'with the extinguish level event (1009)')
a.creative(36, 'beef', 1); a.pump(0.15)
a.use_on(FX, y, row); a.pump(0.3)          # food still goes on an unlit campfire
a.creative(36, 'flint_and_steel', 1); a.pump(0.15)
a.events.clear()
a.use_on(FX, y, row); a.pump(0.3)
st = block_at((FX, y, row))
expect(st and st[1]['lit'] == 'true', f'flint and steel lit it again: {st}')
expect(('sound', 'minecraft:item.flintandsteel.use') in a.events, 'with its sound')

# ---- breaking a campfire spills its food ----
a.move(BX + 0.5, y, z + 0.5); a.pump(0.1)
a.place('campfire', BX, y, row)
a.creative(36, 'chicken', 1); a.pump(0.15)
a.use_on(BX, y, row); a.pump(0.3)
a.events.clear()
a.dig(BX, y, row); a.pump(0.4)
expect(any(e[0] == 'add_entity' and e[2] == ITEM_ENTITY for e in a.events), 'breaking a campfire dropped the chicken on it')
a.move(x + 0.5, y, z + 0.5); a.pump(1.5)
print('done')
