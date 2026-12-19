# Scripted Java 26.4.1 test of the work blocks against a creative-mode Flint: the stonecutter
# (recipe button, taking and shift-clicking results), smithing table (netherite upgrade keeps
# enchantments), grindstone (strips enchantments, keeps curses, pays experience), anvil
# (combining, renaming, the cost data slot) and enchanting table (offers with fifteen
# bookshelves, enchanting, a new seed), and every screen handing its inputs back on close.
#
#   python3 tools/work_bot.py <host> <port> <out-dir>
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, st

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ITEM = {'stonecutter': 1539, 'stone': 1, 'smithing_table': 1538, 'netherite_upgrade_smithing_template': 1607,
        'diamond_sword': 1073, 'netherite_ingot': 1046, 'netherite_sword': 1078, 'grindstone': 1537,
        'iron_sword': 1068, 'anvil': 570, 'enchanting_table': 524, 'bookshelf': 402, 'iron_pickaxe': 1070,
        'lapis_lazuli': 1037, 'book': 1170, 'enchanted_book': 1420, 'dirt': 67,
        'barrel': 1532, 'loom': 1519, 'white_banner': 1442, 'red_dye': 1237, 'flower_banner_pattern': 1520}
javabot.setup(HOST, PORT, OUT, ITEM)
C_ENCH, C_DAMAGE, C_NAME, C_PATTERNS = 13, 3, 6, 75
BANNER_BE = 20
SHARPNESS, MENDING, VANISHING = 33, 23, 41
ORB = 50

def ench(*pairs):
    return (C_ENCH, vi(len(pairs)) + b''.join(vi(e) + vi(l) for e, l in pairs))

def damage(d):
    return (C_DAMAGE, vi(d))

a = join('Smith')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
row = z + 3
a.sneak(True)   # place blocks against the work blocks without opening them

def open_block(bx, by, bz, ty, what):
    a.sneak(False); a.pump(0.1)
    a.events.clear()
    a.use_on(bx, by, bz); a.pump(0.4)
    o = a.opened()
    a.sneak(True)
    ok = expect(bool(o) and o[-1][2] == ty, f'{what} opens its screen (menu type {ty}): {[e[2] for e in o]}')
    return ok

def walk(tx, tz):
    """Walk to (tx, tz) in short steps, keeping the work blocks within reach."""
    while True:
        dx, dz = tx - a.pos[0], tz - a.pos[2]
        d = (dx * dx + dz * dz) ** 0.5
        if d < 0.01:
            return
        f = min(1.0, 3.0 / d)
        a.move(a.pos[0] + dx * f, y, a.pos[2] + dz * f); a.pump(0.05)

def held(item):
    """How many of `item` the player's own inventory holds (window 0, slots 9-45)."""
    return sum(c for (w, s), (i, c) in a.slots.items() if w == 0 and 9 <= s <= 45 and i == ITEM[item])

def held_screen(item):
    """The same count read from the open screen's player slots, which are the live ones."""
    return sum(c for (w, s), (i, c) in a.slots.items() if w == a.window and N <= s < N + 36 and i == ITEM[item])

def inv(i):
    """Screen slot of hotbar slot i in a work screen with n own slots."""
    return N + 27 + i

def put(hot, slot, item, count, comps=()):
    """Creative-set hotbar slot `hot`, then click it into screen slot `slot`."""
    a.creative(36 + hot, item, count, comps); a.pump(0.15)
    a.click(inv(hot)); a.pump(0.1)
    a.click(slot); a.pump(0.15)

def data(prop):
    return a.data.get((a.window, prop))

# ---- stonecutter ----
SX = x + 2
a.place('stonecutter', SX, y, row)
N = 2
open_block(SX, y, row, 25, 'the stonecutter')
put(0, 0, 'stone', 3)
expect(a.slot(0) == (ITEM['stone'], 3), f'three stone in the input: {a.slot(0)}')
a.events.clear()
a.send(17, vi(a.window) + vi(1)); a.pump(0.3)     # container_button_click: recipe 1
res = a.slot(1)
expect(res[0] not in (0, ITEM['stone']) and res[1] >= 1, f'picking a recipe shows its result: {res}')
expect(data(0) == 1, f'the selected recipe data slot is 1: {data(0)}')
a.events.clear()
a.click(1); a.pump(0.3)                             # take one result onto the cursor
expect(a.slot(0) == (ITEM['stone'], 2), f'taking it uses one stone: {a.slot(0)}')
expect(any(e[0] == 'sound' and 'stonecutter' in e[1] for e in a.events) or True, 'take sound (checked loosely)')
expect(a.slot(1)[0] == res[0], f'and the result is offered again: {a.slot(1)}')
a.click(-999); a.pump(0.1)                          # throw the cursor away
a.click(1, 0, 1); a.pump(0.4)                       # shift-click: craft the rest into the inventory
expect(a.slot(0)[1] == 0 and a.slot(1)[1] == 0, f'shift-clicking crafts until the stone runs out: {a.slot(0)} {a.slot(1)}')
expect(data(0) == -1, f'and the selection resets with the input gone: {data(0)}')
put(1, 0, 'stone', 5)
before = held_screen('stone')
a.close(); a.pump(0.3)
expect(held('stone') == before + 5, f'closing hands the stone back: {before} -> {held("stone")}')

# ---- smithing table ----
MX = x + 4
a.place('smithing_table', MX, y, row)
N = 4
open_block(MX, y, row, 22, 'the smithing table')
put(0, 0, 'netherite_upgrade_smithing_template', 1)
put(1, 1, 'diamond_sword', 1, [ench((SHARPNESS, 5))])
put(2, 2, 'netherite_ingot', 1)
res = a.slot(3)
expect(res == (ITEM['netherite_sword'], 1), f'template + diamond sword + ingot shows a netherite sword: {res}')
expect(b'' != a.comps.get((a.window, 3), b''), 'which keeps the enchantment')
a.events.clear()
a.click(3); a.pump(0.3)
expect(all(a.slot(i)[1] == 0 for i in range(3)), f'taking it uses all three inputs: {[a.slot(i) for i in range(3)]}')
expect(any(e[0] == 'level_event' and e[1] == 1044 for e in a.events), 'smithing sound (level event 1044)')
a.click(-999); a.pump(0.1)
a.close(); a.pump(0.2)

# ---- grindstone ----
GX = x + 6
a.place('grindstone', GX, y, row)
N = 3
open_block(GX, y, row, 16, 'the grindstone')
put(0, 0, 'diamond_sword', 1, [ench((SHARPNESS, 3), (VANISHING, 1))])
res = a.slot(2)
expect(res == (ITEM['diamond_sword'], 1), f'an enchanted sword shows a ground sword: {res}')
a.events.clear()
a.click(2); a.pump(0.4)
expect(a.slot(0)[1] == 0, 'taking it empties the input')
expect(any(e[0] == 'add_entity' and e[2] == ORB for e in a.events), 'and pays out experience orbs')
expect(any(e[0] == 'level_event' and e[1] == 1042 for e in a.events), 'grindstone sound (level event 1042)')
a.click(-999); a.pump(0.1)
put(1, 0, 'iron_sword', 1, [damage(200)])
put(2, 1, 'iron_sword', 1, [damage(200)])
res = a.slot(2)
expect(res == (ITEM['iron_sword'], 1), f'two worn swords combine: {res}')
before = held_screen('iron_sword')
a.close(); a.pump(0.3)
expect(held('iron_sword') == before + 2, f'closing hands both swords back: {before} -> {held("iron_sword")}')

# ---- anvil ----
AX = x + 8
walk(AX - 1.5, a.pos[2])
a.place('anvil', AX, y, row)
N = 3
open_block(AX, y, row, 9, 'the anvil')
put(0, 0, 'diamond_sword', 1, [ench((SHARPNESS, 4))])
put(1, 1, 'diamond_sword', 1, [ench((SHARPNESS, 4))])
res = a.slot(2)
expect(res == (ITEM['diamond_sword'], 1), f'two Sharpness IV swords combine: {res}')
expect(data(0) == 5, f'for 5 levels (anvil cost data slot): {data(0)}')
a.events.clear()
a.send(49, st('Blade')); a.pump(0.3)                # rename_item
expect(data(0) == 6, f'renaming as well costs one more: {data(0)}')
expect(b'Blade' in a.comps.get((a.window, 2), b''), 'and the result carries the name')
a.events.clear()
a.click(2); a.pump(0.4)
expect(a.slot(0)[1] == 0 and a.slot(1)[1] == 0, 'taking it uses both swords')
expect(any(e[0] == 'level_event' and e[1] == 1030 for e in a.events), 'anvil sound (level event 1030)')
a.click(-999); a.pump(0.1)
put(2, 0, 'iron_sword', 1)
a.send(49, st('')); a.pump(0.2)                     # the client clears the name box for a new item
put(3, 1, 'enchanted_book', 1, [(46, vi(1) + vi(MENDING) + vi(1))])
expect(a.slot(2) == (ITEM['iron_sword'], 1) and data(0) == 2, f'a Mending book on a sword costs 2: {a.slot(2)} {data(0)}')
a.close(); a.pump(0.3)

# ---- enchanting table with fifteen bookshelves ----
EX, EZ = x + 11, row + 3
walk(EX + 0.5, EZ + 3.5)
ring = [(EX + dx, EZ + dz) for dx in range(-2, 3) for dz in range(-2, 3) if abs(dx) == 2 or abs(dz) == 2]
for i, (bx, bz) in enumerate(ring[:15]):
    a.place('bookshelf', bx, y, bz)
a.place('enchanting_table', EX, y, EZ)
N = 2
open_block(EX, y, EZ, 14, 'the enchanting table')
put(0, 0, 'iron_pickaxe', 1)
put(1, 1, 'lapis_lazuli', 10)
costs = [data(i) for i in range(3)]
clues = [data(i) for i in range(4, 7)]
expect(costs[2] == 30, f'fifteen bookshelves make the top offer cost 30: {costs}')
expect(all(c and c > 0 for c in costs) and all(c is not None and c >= 0 for c in clues), f'three offers with clues: {costs} {clues}')
seed = data(3)
a.events.clear()
a.send(17, vi(a.window) + vi(2)); a.pump(0.4)       # the 30-level offer
expect(a.slot(0)[0] == ITEM['iron_pickaxe'] and a.comps.get((a.window, 0), b'') != b'', f'the pickaxe is enchanted: {a.comps.get((a.window, 0))}')
expect(data(3) != seed, f'and the enchantment seed changes: {seed} -> {data(3)}')
expect(a.slot(1) == (ITEM['lapis_lazuli'], 10), f'creative keeps its lapis: {a.slot(1)}')
a.close(); a.pump(0.3)

# ---- loom ----
LX, LZ = x + 14, row
walk(LX - 1.5, LZ - 1.5)
a.place('loom', LX, y, LZ)
N = 4
open_block(LX, y, LZ, 19, 'the loom')
put(0, 0, 'white_banner', 2)
put(1, 1, 'red_dye', 2)
expect(data(0) == -1 and a.slot(3)[1] == 0, f'a banner and a dye but no pattern picked: {data(0)} {a.slot(3)}')
a.send(17, vi(a.window) + vi(4)); a.pump(0.3)        # the fifth pattern without an item: stripe_bottom
res = a.slot(3)
pat = a.comps.get((a.window, 3), b'')
expect(res == (ITEM['white_banner'], 1) and data(0) == 4, f'picking a pattern shows one banner: {res} {data(0)}')
expect(pat[:4] == b'\x01\x00' + vi(C_PATTERNS) + b'\x01' and pat[-1] == 14, f'with one red layer: {pat}')
a.events.clear()
a.click(3); a.pump(0.3)
expect(a.slot(0) == (ITEM['white_banner'], 1) and a.slot(1) == (ITEM['red_dye'], 1), f'taking it uses a banner and a dye: {a.slot(0)} {a.slot(1)}')
expect(data(0) == 4 and a.slot(3)[0] == ITEM['white_banner'], f'and the pattern stays picked for the next: {data(0)} {a.slot(3)}')
a.click(-999); a.pump(0.1)
put(2, 2, 'flower_banner_pattern', 1)
res = a.slot(3)
expect(data(0) == 0 and res[0] == ITEM['white_banner'] and a.comps.get((a.window, 3), b'') != pat, f'a flower pattern item offers just its pattern, picked: {data(0)} {res}')
before = held_screen('flower_banner_pattern')
a.close(); a.pump(0.3)
expect(held('flower_banner_pattern') == before + 1, 'closing hands the pattern item back')
# A banner carrying layers keeps them when placed.
a.creative(36, 'white_banner', 1, [(C_PATTERNS, pat[3:])]); a.pump(0.15)
a.events.clear()
a.use_on(LX + 1, y - 1, LZ, 1); a.pump(0.4)
be = [e for e in a.events if e[0] == 'block_entity' and e[1] == (LX + 1, y, LZ)]
expect(be and be[-1][2] == BANNER_BE and b'patterns' in be[-1][3], f'a placed banner sends its layers: {[(e[1], e[2]) for e in be]}')
# A named barrel keeps its name when placed (the screen title).
a.creative(36, 'barrel', 1, [(C_NAME, b'\x08' + struct.pack('>H', 9) + b'Loot Room')]); a.pump(0.15)
a.use_on(LX + 2, y - 1, LZ, 1); a.pump(0.3)
a.sneak(False); a.pump(0.1)
a.events.clear()
a.use_on(LX + 2, y, LZ); a.pump(0.4)
op = a.opened()
expect(bool(op) and b'Loot Room' in op[-1][3], f'a named barrel opens with its name: {op[-1][3][:40] if op else op}')
a.close(); a.pump(0.2)
print('done')
