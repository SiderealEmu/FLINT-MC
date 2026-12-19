# Scripted Java 26.4.1 test of hoppers against a creative-mode Flint: a chest emptying
# through a hopper into a furnace's input, a side hopper fuelling it, a hopper underneath
# taking the cooked output (and leaving the fuel), a hopper picking up a dropped item, a
# hopper under a double chest pulling from both halves, and hoppers feeding a brewing
# stand's reagent and fuel slots. Phase 2 (after a restart on the same world) checks that
# a hopper's items were saved.
#
#   python3 tools/hopper_bot.py <host> <port> <out-dir> [1|2]
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PHASE = int(sys.argv[4]) if len(sys.argv) > 4 else 1
ITEM = {'hopper': 857, 'chest': 416, 'furnace': 419, 'raw_iron': 1040, 'coal': 1033, 'iron_ingot': 1041, 'dirt': 67,
        'stone': 1, 'cobblestone': 74, 'brewing_stand': 1300, 'nether_wart': 1293, 'blaze_powder': 1298}
javabot.setup(HOST, PORT, OUT, ITEM)
ITEM_ENTITY = 74
WEST, NORTH = 4, 2

a = join('Hop')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
row = z + 2
AX, DX, CX, PX = x + 1, x + 4, x + 6, x + 10    # furnace column, drop test, double chest, brewing stand

def open_at(bx, by, bz, face=1):
    a.events.clear()
    a.use_on(bx, by, bz, face); a.pump(0.4)
    return a.opened()

def put(item, n, hotbar_slot):
    """Shift-click n of an item from the hotbar into the open screen."""
    a.creative(36, item, n); a.pump(0.15)
    a.click(hotbar_slot, mode=1); a.pump(0.2)

if PHASE == 2:
    a.move(AX + 0.5, y, z + 0.5); a.pump(0.1)
    op = open_at(AX, y - 1, row, NORTH)
    expect(bool(op) and op[0][2] == 17, 'after a restart the hopper under the furnace opens')
    expect(a.slot(0)[0] == ITEM['iron_ingot'], f'and still holds the iron it took: {a.slot(0)}')
    a.close(); a.pump(0.2)
    print('done')
    sys.exit(0)

# ---- a furnace with a hopper above (chest on top), one at the side and one below ----
a.move(AX + 0.5, y, z + 0.5); a.pump(0.1)
a.sneak(True); a.pump(0.1)                       # so clicks on containers place blocks
a.dig(AX, y - 1, row); a.pump(0.2)
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(AX, y - 2, row, 1); a.pump(0.2)         # hopper in the ground, facing down
a.creative(36, 'furnace', 1); a.pump(0.1)
a.use_on(AX, y - 1, row, 1); a.pump(0.2)         # furnace on top of it
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(AX, y, row, 1); a.pump(0.2)             # hopper on the furnace, facing down into it
a.creative(36, 'chest', 1); a.pump(0.1)
a.use_on(AX, y + 1, row, 1); a.pump(0.2)         # chest on the hopper
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(AX, y, row, WEST); a.pump(0.3)          # hopper west of the furnace, facing it
a.sneak(False); a.pump(0.1)

op = open_at(AX, y + 2, row)
expect(bool(op) and op[0][2] == 2, f'the chest on top opened: {[o[2] for o in op]}')
put('raw_iron', 3, 54)
expect(a.slot(0)[0] == ITEM['raw_iron'] and a.slot(0)[1] in (2, 3), f'raw iron in the chest (the hopper may already have taken one): {a.slot(0)}')
a.close(); a.pump(2.0)
op = open_at(AX, y + 2, row)
expect(a.slot(0) == (0, 0), f'two seconds later the hopper had emptied the chest: {a.slot(0)}')
a.close(); a.pump(0.2)
op = open_at(AX, y, row, NORTH)
expect(bool(op) and op[0][2] == 15, 'the furnace opened')
expect(a.slot(0) == (ITEM['raw_iron'], 3) and a.slot(1) == (0, 0), f'the raw iron went into its input slot, nothing into the fuel slot: {a.slot(0)} {a.slot(1)}')
a.close(); a.pump(0.2)

op = open_at(AX - 1, y, row)
expect(bool(op) and op[0][2] == 17 and b'container.hopper' in op[0][3], 'the side hopper opened (menu type 17)')
put('coal', 2, 32)
a.close(); a.pump(1.5)
op = open_at(AX, y, row, NORTH)
expect(a.slot(1) == (ITEM['coal'], 1), f'the side hopper fed the fuel slot (one coal burning, one waiting): {a.slot(1)}')
expect((a.c if False else a).data.get((a.window, 0), 0) > 0, f'the furnace is lit: {a.data.get((a.window, 0))}')
a.pump(10.0)
expect(a.slot(0) == (ITEM['raw_iron'], 2), f'ten seconds later one raw iron was cooked: {a.slot(0)}')
expect(a.slot(2) == (0, 0), f'and the hopper below took the ingot out: {a.slot(2)}')
a.close(); a.pump(0.2)
op = open_at(AX, y - 1, row, NORTH)
expect(a.slot(0) == (ITEM['iron_ingot'], 1), f'the hopper below holds the ingot: {a.slot(0)}')
expect(all(a.slot(k) == (0, 0) for k in range(1, 5)), 'and took no coal from the fuel slot')
a.close(); a.pump(0.2)

# ---- a hopper picks up an item dropped on it ----
a.move(DX + 0.5, y, z + 0.5); a.pump(0.1)
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(DX, y - 1, row, 1); a.pump(0.3)
a.move(DX + 0.5, y + 1, row + 0.5); a.look(0, 90); a.pump(0.3)
a.creative(36, 'cobblestone', 5); a.pump(0.2)
a.events.clear()
a.drop_one(); a.pump(1.0)
spawned = [e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ITEM_ENTITY]
gone = [i for e in a.events if e[0] == 'remove' for i in e[1]]
expect(bool(spawned) and spawned[0] in gone, f'the dropped cobblestone vanished into the hopper: spawned {spawned}, removed {gone}')
a.move(DX + 0.5, y, z + 0.5); a.look(0, 0); a.pump(0.3)
op = open_at(DX, y, row, NORTH)
expect(a.slot(0) == (ITEM['cobblestone'], 1), f'the hopper holds it: {a.slot(0)}')
a.close(); a.pump(0.2)

# ---- a hopper under one half of a double chest takes from both halves ----
a.move(CX + 0.5, y, z + 0.5); a.pump(0.1)
a.creative(36, 'chest', 1); a.pump(0.1)
a.use_on(CX, y - 1, row, 1); a.pump(0.2)
a.creative(36, 'chest', 1); a.pump(0.1)
a.use_on(CX + 1, y - 1, row, 1); a.pump(0.2)
a.dig(CX + 1, y - 1, row); a.pump(0.2)
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(CX + 1, y - 2, row, 1); a.pump(0.2)
# Fill one slot of each half by hand while the hopper waits on its cooldown.
op = open_at(CX, y, row)
expect(bool(op) and op[0][2] == 5, f'the chests opened as a double chest (menu type 5): {[o[2] for o in op]}')
a.creative(36, 'dirt', 1); a.pump(0.15); a.click(81); a.pump(0.1); a.click(0); a.pump(0.1)
a.creative(36, 'stone', 1); a.pump(0.15); a.click(81); a.pump(0.1); a.click(27); a.pump(0.1)
a.close(); a.pump(1.5)
op = open_at(CX + 1, y - 1, row, NORTH)
expect(a.slot(0) == (ITEM['dirt'], 1) and a.slot(1) == (ITEM['stone'], 1), f'the hopper took the item from each half, first half first: {a.slot(0)} {a.slot(1)}')
a.close(); a.pump(0.2)

# ---- hoppers feed a brewing stand's reagent (from above) and fuel (from the side) ----
a.move(PX + 0.5, y, z + 0.5); a.pump(0.1)
a.creative(36, 'brewing_stand', 1); a.pump(0.1)
a.use_on(PX, y - 1, row, 1); a.pump(0.2)
a.sneak(True); a.pump(0.1)
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(PX, y, row, 1); a.pump(0.2)
a.creative(36, 'hopper', 1); a.pump(0.1)
a.use_on(PX, y, row, WEST); a.pump(0.2)
a.sneak(False); a.pump(0.1)
op = open_at(PX, y + 1, row)
put('nether_wart', 2, 32)
a.close(); a.pump(0.1)
op = open_at(PX - 1, y, row)
put('blaze_powder', 2, 32)
put('nether_wart', 1, 32)
a.close(); a.pump(1.5)
op = open_at(PX, y, row, NORTH)
expect(bool(op) and op[0][2] == 12, 'the brewing stand opened')
expect(a.slot(3) == (ITEM['nether_wart'], 2), f'nether wart from above went to the reagent slot: {a.slot(3)}')
expect(a.slot(4) == (ITEM['blaze_powder'], 1), f'blaze powder from the side went to the fuel slot (one already burned): {a.slot(4)}')
expect(all(a.slot(k) == (0, 0) for k in range(3)), 'nothing reached the bottle slots')
a.close(); a.pump(0.2)
op = open_at(PX - 1, y, row)
expect(a.slot(0) == (0, 0) and a.slot(1) == (ITEM['nether_wart'], 1), f'the side hopper kept the nether wart it cannot pass on: {a.slot(0)} {a.slot(1)}')
a.close(); a.pump(0.2)

a.move(x + 0.5, y, z + 0.5); a.pump(1.5)
print('done')
