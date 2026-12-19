# Scripted Java 26.4.1 test of crafters against a creative-mode Flint.
#
# Phase 1 (fresh world): crafters face the player when placed (orientation as vanilla's
# CrafterBlock), the screen (menu 7) shows the recipe result of its grid in slot 45 without
# letting it be taken, empty slots switch off and on (data slots 0-8), a switched-off slot
# refuses items, a filled slot can't be switched off, shift-clicks skip switched-off slots,
# and a hopper above spreads items one per slot, leaving switched-off slots empty.
#
#   python3 tools/crafter_bot.py <host> <port> <out-dir> 1
#   (stop the server with SIGINT, start it again on the same world)
#   python3 tools/crafter_bot.py <host> <port> <out-dir> 2
#
# Phase 2: the grid and the switched-off slots come back, and breaking a crafter spills
# its items.
import sys, os, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, PHASE = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ITEM = {'crafter': 1261, 'hopper': 857, 'oak_planks': 75, 'crafting_table': 417, 'stick': 1083,
        'dirt': 67, 'cobblestone': 74}
javabot.setup(HOST, PORT, OUT, ITEM)
CRAFTER_MENU, HOPPER_MENU, ITEM_ENTITY = 7, 17, 74
NORTH_UP, UP_SOUTH = 37621, 37613     # crafter states (crafting=false, triggered=false)
PLANK, TABLE, STICK, COBBLE = ITEM['oak_planks'], ITEM['crafting_table'], ITEM['stick'], ITEM['cobblestone']

a = join('Crafty')
if PHASE == '1':
    SPAWN = [int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)]
    open(f'{OUT}/spawn', 'w').write(' '.join(map(str, SPAWN)))
else:
    SPAWN = list(map(int, open(f'{OUT}/spawn').read().split()))
x, y, z = SPAWN
C1, C2 = (x + 2, y, z), (x + 4, y, z)
a.move(x + 0.5, y, z + 0.5); a.pump(0.2)

def open_at(pos, menu, what):
    n = len(a.events)
    a.use_on(*pos); a.pump(0.4)
    o = [e for e in a.events[n:] if e[0] == 'open_screen']
    expect(bool(o) and o[-1][2] == menu, f'{what} opens (menu {menu}): {[e[2] for e in o]}')
    return a.window, a.events[n:]

def toggle(win, slot, enabled):
    """container_slot_state_changed: switch a crafter slot on or off."""
    a.send(20, vi(slot) + vi(win) + bytes([1 if enabled else 0])); a.pump(0.3)

def grid():
    return [a.slot(i) for i in range(9)]

def off(win):
    return [k for k in range(9) if a.data.get((win, k), 0) == 1]

if PHASE == '1':
    # ---- placing: the front faces the player ----
    a.look(0, 0); a.pump(0.1)
    a.creative(36, 'crafter', 1); a.pump(0.15)
    n = len(a.events)
    a.use_on(C1[0], y - 1, z); a.pump(0.3)
    st = [e[2] for e in a.events[n:] if e[0] == 'block_update' and e[1] == C1]
    expect(st and st[-1] == NORTH_UP, f'a crafter placed looking south faces north (north_up): {st}')
    a.look(0, 90); a.pump(0.1)
    n = len(a.events)
    a.use_on(C2[0], y - 1, z); a.pump(0.3)
    st = [e[2] for e in a.events[n:] if e[0] == 'block_update' and e[1] == C2]
    expect(st and st[-1] == UP_SOUTH, f'looking down it faces up, its top towards the player\'s facing (up_south): {st}')
    a.look(0, 0); a.pump(0.1)

    a.creative(37, 'oak_planks', 4); a.creative(38, 'stick', 2); a.creative(39, 'dirt', 1)
    a.creative(40, 'cobblestone', 5); a.pump(0.3)

    # ---- the screen ----
    win, ev = open_at(C1, CRAFTER_MENU, 'the crafter')
    sc = [e for e in ev if e[0] == 'set_content' and e[1] == win]
    expect(sc and sc[-1][2] == 46, f'46 slots: grid, inventory and the result preview: {sc}')
    expect(all((win, k) in a.data for k in range(10)) and not off(win), f'ten data slots, all zero: {[a.data.get((win, k)) for k in range(10)]}')
    a.click(37); a.pump(0.15)
    for s in (0, 1, 3, 4):
        a.click(s, 1); a.pump(0.12)
    a.pump(0.3)
    expect([a.slot(s) for s in (0, 1, 3, 4)] == [(PLANK, 1)] * 4, f'four planks in the grid: {grid()}')
    expect(a.slot(45) == (TABLE, 1), f'slot 45 previews the crafting table: {a.slot(45)}')
    a.click(45); a.pump(0.2); a.click(41); a.pump(0.3)
    expect(a.slot(41) == (0, 0) and a.slot(45) == (TABLE, 1) and a.slot(0) == (PLANK, 1),
           f'the preview can\'t be taken: {a.slot(41)} {a.slot(45)}')

    # ---- switching slots off ----
    toggle(win, 2, False)
    expect(off(win) == [2], f'an empty slot switches off (data slot 2 = 1): {off(win)}')
    toggle(win, 0, False)
    expect(off(win) == [2], f'a slot holding an item can\'t be switched off: {off(win)}')
    a.click(39); a.pump(0.15); a.click(2); a.pump(0.25)
    expect(a.slot(2) == (0, 0), f'a switched-off slot refuses an item: {a.slot(2)}')
    a.click(39); a.pump(0.25)
    expect(a.slot(39) == (ITEM['dirt'], 1), f'the dirt goes back: {a.slot(39)}')
    toggle(win, 2, True)
    expect(off(win) == [], f'and switches on again: {off(win)}')
    toggle(win, 2, False); toggle(win, 8, False)
    expect(off(win) == [2, 8], f'slots 2 and 8 off: {off(win)}')

    # ---- shift-clicks ----
    a.click(38, 0, 1); a.pump(0.3)
    expect(a.slot(5) == (STICK, 2) and a.slot(2) == (0, 0), f'shift-click skips the switched-off slot 2 (sticks in 5): {grid()}')
    expect(a.slot(45) == (0, 0), f'no recipe, no preview: {a.slot(45)}')
    a.click(5, 0, 1); a.pump(0.3)
    expect(a.slot(5) == (0, 0) and a.slot(44) == (STICK, 2), f'shift-click back to the inventory: {a.slot(5)} {a.slot(44)}')
    expect(a.slot(45) == (TABLE, 1), f'preview back: {a.slot(45)}')
    a.close(); a.pump(0.2)
    win, _ = open_at(C1, CRAFTER_MENU, 'opened again, the crafter')
    expect([a.slot(s) for s in (0, 1, 3, 4)] == [(PLANK, 1)] * 4 and off(win) == [2, 8], f'keeps its grid and switches: {grid()} {off(win)}')
    a.close(); a.pump(0.2)

    # ---- a hopper above the second crafter ----
    win, _ = open_at(C2, CRAFTER_MENU, 'the second crafter')
    toggle(win, 1, False)
    a.close(); a.pump(0.2)
    a.sneak(True); a.pump(0.1)
    a.creative(36, 'hopper', 1); a.pump(0.15)
    a.use_on(C2[0], y, z); a.pump(0.3)
    a.sneak(False); a.pump(0.1)
    win, _ = open_at((C2[0], y + 1, z), HOPPER_MENU, 'the hopper on top')
    a.click(36, 0, 1); a.pump(0.3)
    a.close(); a.pump(3.0)
    win, _ = open_at(C2, CRAFTER_MENU, 'the fed crafter')
    want = [(COBBLE, 1) if s in (0, 2, 3, 4, 5) else (0, 0) for s in range(9)]
    expect(grid() == want, f'the hopper spreads five cobblestone one per slot, skipping switched-off slot 1: {grid()}')
    expect(off(win) == [1], f'slot 1 still off: {off(win)}')
    a.close(); a.pump(0.3)
    print('done')
    sys.exit(0)

# ---- phase 2: after a restart ----
win, _ = open_at(C1, CRAFTER_MENU, 'after a restart the crafter')
expect([a.slot(s) for s in (0, 1, 3, 4)] == [(PLANK, 1)] * 4, f'grid saved: {grid()}')
expect(off(win) == [2, 8], f'switched-off slots saved: {off(win)}')
expect(a.slot(45) == (TABLE, 1), f'preview shown again: {a.slot(45)}')
a.close(); a.pump(0.2)
win, _ = open_at(C2, CRAFTER_MENU, 'the fed crafter')
expect(sum(c for i, c in grid() if i == COBBLE) == 5 and off(win) == [1], f'five cobblestone and slot 1 off: {grid()} {off(win)}')
a.close(); a.pump(0.2)
n = len(a.events)
a.dig(*C2); a.pump(0.6)
drops = [e for e in a.events[n:] if e[0] == 'add_entity' and e[2] == ITEM_ENTITY]
expect(len(drops) >= 5, f'breaking the crafter spills its items ({len(drops)} item entities)')
print('done')
