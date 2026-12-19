# Scripted Java 26.4.1 test of furnaces, blast furnaces, smokers and brewing stands against
# a creative-mode Flint: screens, shift-click routing, fuel burning, cooking, progress bars
# (container_set_data), the lit block state, experience when taking the output, contents
# spilling when broken, and brewing a potion. Phase 2 (after a restart on the same world)
# checks that a furnace's items and burning state were saved.
#
#   python3 tools/furnace_bot.py <host> <port> <out-dir> [1|2]
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PHASE = int(sys.argv[4]) if len(sys.argv) > 4 else 1
ITEM = {'furnace': 419, 'blast_furnace': 1534, 'smoker': 1533, 'brewing_stand': 1300, 'raw_iron': 1040, 'raw_gold': 1044,
        'coal': 1033, 'coal_block': 124, 'iron_ingot': 1041, 'gold_ingot': 1045, 'potion': 1295, 'nether_wart': 1293,
        'blaze_powder': 1298, 'beef': 1284, 'dirt': 67, 'stone': 1}
javabot.setup(HOST, PORT, OUT, ITEM)
XP_ORB, ITEM_ENTITY = 50, 74
POTION_CONTENTS = 54
WATER, AWKWARD = 0, 3

def water_bottle():
    # potion_contents: potion present (water), no custom colour, no effects, no name.
    return [(POTION_CONTENTS, b'\x01' + javabot.vi(WATER) + b'\x00' + javabot.vi(0) + b'\x00')]

def potion_of(c, slot):
    """The potion id in a set_slot's components (None when it has no potion_contents)."""
    comps = c.comps.get((c.window, slot), b'')
    if not comps:
        return None
    added, j = javabot.rvi(comps, 0)
    removed, j = javabot.rvi(comps, j)
    for _ in range(added):
        t, j = javabot.rvi(comps, j)
        if t != POTION_CONTENTS:
            return None
        if comps[j] != 1:
            return None
        p, j = javabot.rvi(comps, j + 1)
        return p
    return None

def data(c, prop):
    return c.data.get((c.window, prop))

a = join('Cook')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
row = z + 2
FX, BX, SX, PX = x + 1, x + 3, x + 5, x + 7     # furnace, blast furnace, smoker, brewing stand

if PHASE == 2:
    a.move(BX + 0.5, y, z + 0.5); a.pump(0.1)
    a.events.clear()
    a.use_on(BX, y, row); a.pump(0.6)
    expect(any(e[0] == 'open_screen' and e[2] == 11 for e in a.events), 'after a restart the blast furnace opens')
    expect(a.slot(0)[0] == ITEM['raw_gold'] and a.slot(2)[0] == ITEM['gold_ingot'], f'its input and output were saved: {a.slot(0)} {a.slot(2)}')
    expect((data(a, 0) or 0) > 0 and (a.slot(1) == (ITEM['coal_block'], 1) or data(a, 1) == 8000),
           f'and it is still burning, with the coal block waiting or burning: lit {data(a, 0)} of {data(a, 1)}, fuel {a.slot(1)}')
    a.close(); a.pump(0.2)
    print('done')
    sys.exit(0)

# ---- furnace: cook one raw iron with coal ----
a.place('furnace', FX, y, row)
a.creative(36, 'raw_iron', 2); a.creative(37, 'coal', 1); a.pump(0.2)
a.events.clear()
a.use_on(FX, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 15 and b'container.furnace' in op[0][3], f'furnace opened (menu type 15): {[o[2] for o in op]}')
expect(any(e[0] == 'set_content' and e[2] == 39 for e in a.events), 'furnace contents sent (3 + 36 slots)')
a.click(30, mode=1); a.pump(0.2)
expect(a.slot(0) == (ITEM['raw_iron'], 2), f'shift-click sent the raw iron to the input slot: {a.slot(0)}')
a.events.clear()
a.click(31, mode=1); a.pump(0.6)
expect(any(e[0] == 'set_slot' and e[2] == 1 and e[3] == ITEM['coal'] for e in a.events), 'shift-click sent the coal to the fuel slot')
expect(a.slot(1) == (0, 0), f'and the furnace burned it at once: {a.slot(1)}')
expect(data(a, 1) == 1600 and 1500 < (data(a, 0) or 0) <= 1600, f'progress bars: lit {data(a, 0)} of {data(a, 1)}')
expect(data(a, 3) == 200 and (data(a, 2) or 0) > 0, f'cooking {data(a, 2)} of {data(a, 3)} ticks')
expect(any(e[0] == 'block_update' and e[1] == (FX, y, row) for e in a.events), 'the furnace block turned lit')
a.pump(10.4)
expect(a.slot(2) == (ITEM['iron_ingot'], 1), f'ten seconds later an iron ingot came out: {a.slot(2)}')
expect(a.slot(0) == (ITEM['raw_iron'], 1), f'one raw iron used: {a.slot(0)}')
a.click(2, mode=1); a.pump(0.4)
expect(a.slot(38) == (ITEM['iron_ingot'], 1), f'shift-clicking the output moved the ingot to the end of the hotbar: {a.slot(38)}')
a.close(); a.pump(0.2)

# ---- blast furnace: twice as fast, fuel lasts half as long ----
a.move(BX + 0.5, y, z + 0.5); a.pump(0.1)
a.place('blast_furnace', BX, y, row)
a.creative(36, 'raw_gold', 1); a.creative(37, 'coal', 1); a.creative(38, 'beef', 1); a.pump(0.2)
a.events.clear()
a.use_on(BX, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 11 and b'container.blast_furnace' in op[0][3], 'blast furnace opened (menu type 11)')
a.click(32, mode=1); a.pump(0.2)
expect(a.slot(0) == (0, 0) and a.slot(3) == (ITEM['beef'], 1), f'beef does not smelt in a blast furnace, so shift-click sent it up into the inventory: {a.slot(3)}')
a.click(30, mode=1); a.pump(0.1); a.click(31, mode=1); a.pump(0.5)
expect(data(a, 1) == 800 and data(a, 3) == 100, f'coal burns 800 ticks here and gold takes 100: lit total {data(a, 1)}, cook total {data(a, 3)}')
a.pump(5.3)
expect(a.slot(2) == (ITEM['gold_ingot'], 1), f'five seconds later a gold ingot came out: {a.slot(2)}')
a.events.clear()
a.click(2); a.pump(0.3)                     # pick the ingot up (raw gold gives exactly 1 xp)
expect(any(e[0] == 'add_entity' and e[2] == XP_ORB for e in a.events), 'taking it popped an experience orb')
a.click(-999); a.pump(0.2)                  # and throw it away
# Leave it burning a coal block over a stack of gold for phase 2.
a.creative(36, 'raw_gold', 30); a.creative(37, 'coal_block', 1); a.pump(0.2)
a.click(30, mode=1); a.pump(0.1)
a.pump(1.2)   # the coal lasts 800 ticks; let it cook a little first
a.click(31, mode=1); a.pump(0.3)
a.close(); a.pump(0.2)

# ---- smoker ----
a.move(SX + 0.5, y, z + 0.5); a.pump(0.1)
a.place('smoker', SX, y, row)
a.creative(36, 'beef', 4); a.creative(37, 'coal', 1); a.pump(0.2)
a.events.clear()
a.use_on(SX, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 23 and b'container.smoker' in op[0][3], 'smoker opened (menu type 23)')
a.click(30, mode=1); a.pump(0.1); a.click(31, mode=1); a.pump(0.5)
expect(a.slot(0) == (ITEM['beef'], 4) and data(a, 3) == 100 and data(a, 1) == 800, f'smoker cooks beef: {a.slot(0)}, cook total {data(a, 3)}')
a.close(); a.pump(0.2)

# ---- breaking the furnace spills what is left ----
a.move(FX + 0.5, y, z + 0.5); a.pump(0.1)
a.events.clear()
a.dig(FX, y, row); a.pump(0.5)
expect(any(e[0] == 'add_entity' and e[2] == ITEM_ENTITY for e in a.events), 'breaking the furnace dropped its items')

# ---- brewing stand: water bottles + nether wart = awkward potions ----
a.move(PX + 0.5, y, z + 0.5); a.pump(0.1)
a.place('brewing_stand', PX, y, row)
a.events.clear()
a.use_on(PX, y, row); a.pump(0.4)
op = a.opened()
expect(bool(op) and op[0][2] == 12 and b'container.brewing' in op[0][3], 'brewing stand opened (menu type 12)')
a.events.clear()
for k in range(2):
    a.creative(36, 'potion', 1, water_bottle()); a.pump(0.15)
    a.click(32 + 0, mode=1); a.pump(0.2)   # hotbar slot 0 is screen slot 32
expect(any(e[0] == 'block_update' and e[1] == (PX, y, row) for e in a.events), 'the stand shows its bottles')
expect(a.slot(0)[0] == ITEM['potion'] and a.slot(1)[0] == ITEM['potion'] and a.slot(2) == (0, 0), f'water bottles went to the bottle slots one each: {a.slot(0)} {a.slot(1)} {a.slot(2)}')
expect(potion_of(a, 0) == WATER, f'as water: {potion_of(a, 0)}')
a.creative(36, 'nether_wart', 3); a.pump(0.15)
a.click(32, mode=1); a.pump(0.2)
expect(a.slot(3) == (ITEM['nether_wart'], 3), f'nether wart went to the reagent slot: {a.slot(3)}')
a.events.clear()
a.creative(36, 'blaze_powder', 2); a.pump(0.15)
a.click(32, mode=1); a.pump(0.6)
expect(a.slot(4) == (ITEM['blaze_powder'], 1), f'blaze powder went to the fuel slot and one was used: {a.slot(4)}')
expect(data(a, 1) == 19 and 380 < (data(a, 0) or 0) <= 400 and data(a, 2) is None and data(a, 3) is None,
       f'progress bars: fuel {data(a, 1)}, brewing {data(a, 0)} (Java menus have only these two): {data(a, 2)} {data(a, 3)}')
a.events.clear()
a.pump(20.4)
expect(potion_of(a, 0) == AWKWARD and potion_of(a, 1) == AWKWARD, f'twenty seconds later both are awkward potions: {potion_of(a, 0)} {potion_of(a, 1)}')
expect(a.slot(3) == (ITEM['nether_wart'], 2), f'one nether wart used: {a.slot(3)}')
expect(('sound', 'minecraft:block.brewing_stand.brew') in a.events, 'brewing sound played')
a.close(); a.pump(0.2)
a.move(x + 0.5, y, z + 0.5); a.pump(1.5)   # back to the start for phase 2; let the write-back happen
print('done')
