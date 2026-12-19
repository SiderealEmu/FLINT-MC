# Scripted Java 26.4.1 test of beacons against a creative-mode Flint.
#
# Phase 1 (fresh world): a level-1 beacon (3x3 of iron blocks) and a level-4 one (the full
# 164-block pyramid). The screen shows each beacon's levels, refuses choices without a
# payment or beyond the pyramid, takes one payment item per choice (shift-click and plain
# clicks, as vanilla's BeaconMenu), and both players nearby get the effects every four
# seconds: speed I from the small beacon, haste II (the same effect twice at level 4), then
# resistance and regeneration from the big one.
#
#   python3 tools/beacon_bot.py <host> <port> <out-dir> 1
#   (stop the server with SIGINT, start it again on the same world)
#   python3 tools/beacon_bot.py <host> <port> <out-dir> 2
#
# Phase 2: the saved effects come back (levels are counted again), a block over the small
# beacon stops its effects, and breaking a beacon plays its deactivate sound.
import sys, os, struct, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, rvi

HOST, PORT, OUT, PHASE = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ITEM = {'beacon': 547, 'iron_block': 131, 'iron_ingot': 1041, 'emerald': 1036, 'diamond': 1035,
        'obsidian': 406, 'stone': 1}
javabot.setup(HOST, PORT, OUT, ITEM)
SPEED, HASTE, STRENGTH, REGEN, RESISTANCE = 0, 2, 4, 9, 10
BEACON_MENU, BEACON_BE, ITEM_ENTITY = 10, 15, 74

orig = javabot.Client.on_packet
def on_packet(self, pid, data):
    orig(self, pid, data)
    if self.state == 'play' and pid == 136:
        e, j = rvi(data, 0); eff, j = rvi(data, j); amp, j = rvi(data, j); dur, j = rvi(data, j)
        if e == self.id: self.events.append(('effect', eff, amp, dur, data[j]))
    elif self.state == 'play' and pid == 128:
        self.events.append(('take',))
javabot.Client.on_packet = on_packet

def set_beacon(c, primary, secondary=None):
    opt = lambda e: b'\x00' if e is None else b'\x01' + vi(e)
    c.send(53, opt(primary) + opt(secondary))

def effects(c, since, eff):
    return [e for e in c.events[since:] if e[0] == 'effect' and e[1] == eff]

def sounds(c, since):
    return [e[1] for e in c.events[since:] if e[0] == 'sound']

def wait_for(c, cond, secs):
    end = time.time() + secs
    while time.time() < end and not cond():
        c.pump(0.1)
    return cond()

a = join('Beaconer')
w = join('Watcher')
SPAWN = [int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)] if PHASE == '1' else None
if PHASE == '1':
    open(f'{OUT}/spawn', 'w').write(' '.join(map(str, SPAWN)))
else:
    SPAWN = list(map(int, open(f'{OUT}/spawn').read().split()))
x, y, z = SPAWN
SX, BX = x - 5, x + 8    # small (level 1) and big (level 4) beacons, both at row z

def pump_both(secs):
    end = time.time() + secs
    while time.time() < end:
        a.pump(0.05); w.pump(0.05)

def hover_place(bx, by, bz):
    """Hover above the spot and click the top of the block under it."""
    a.move(bx + 0.5, by + 5, bz + 0.5, False)
    a.use_on(bx, by - 1, bz); a.pump(0.02)

def open_beacon(bx, by, bz, levels, what):
    a.sneak(False); a.pump(0.1)
    n = len(a.events)
    a.use_on(bx, by, bz); a.pump(0.4)
    o = [e for e in a.events[n:] if e[0] == 'open_screen']
    expect(bool(o) and o[-1][2] == BEACON_MENU, f'{what} opens the beacon screen (menu {BEACON_MENU}): {[e[2] for e in o]}')
    win = a.window
    got = wait_for(a, lambda: a.data.get((win, 0)) == levels, 5)
    expect(got, f'{what} shows level {levels} within four seconds: {a.data.get((win, 0))}')
    return win

def held(item):
    return sum(c for (wn, s), (i, c) in a.slots.items() if wn == 0 and 9 <= s <= 45 and i == ITEM[item])

def wait_effect(c, since, eff, amp, dur, what):
    ok = wait_for(c, lambda: any(e[2] == amp for e in effects(c, since, eff)), 5)
    got = effects(c, since, eff)
    e = got[-1] if got else None
    expect(ok and e[3] == dur and e[4] & 1 and e[4] & 2, f'{what}: {got[-3:]}')

if PHASE == '1':
    # ---- build: the big pyramid layer by layer, the small one, then the beacons ----
    a.creative(36, 'iron_block', 1); a.pump(0.2)
    for cx, levels in ((BX, 4), (SX, 1)):
        for k in range(levels):
            h = levels - k
            for dx in range(-h, h + 1):
                for dz in range(-h, h + 1):
                    hover_place(cx + dx, y + k, z + dz)
    a.creative(36, 'beacon', 1); a.pump(0.2)
    hover_place(BX, y + 4, z)
    hover_place(SX, y + 1, z)
    a.move(x + 0.5, y, z + 0.5); pump_both(0.5)
    placed = [e for e in a.events if e[0] == 'block_update' and e[2] != 0]
    expect(len(placed) >= 164 + 9 + 2, f'pyramids built ({len(placed)} block updates)')

    # ---- the small beacon: payments and refusals ----
    a.creative(37, 'iron_ingot', 1); a.creative(38, 'emerald', 1); a.creative(39, 'diamond', 2); a.pump(0.3)
    start = len(a.events)
    win = open_beacon(SX, y + 1, z, 1, 'level-1 beacon')
    expect(any('beacon.activate' in s for s in sounds(a, 0)), f'activate sound when the pyramid counts: {set(sounds(a, 0))}')
    set_beacon(a, SPEED); a.pump(0.3)
    expect(a.data.get((win, 1), 0) == 0, 'a choice without a payment is refused')
    a.click(31, 0, 1); a.pump(0.3)
    expect(a.slot(0) == (0, 0) and a.slot(31) == (0, 0), f'shift-click: two diamonds skip the payment slot (one item only): {a.slot(0)} {a.slot(31)}')
    a.click(29, 0, 1); a.pump(0.3)
    expect(a.slot(0) == (ITEM['iron_ingot'], 1), f'shift-click puts the iron ingot in the payment slot: {a.slot(0)}')
    set_beacon(a, STRENGTH); a.pump(0.3)
    expect(a.data.get((win, 1), 0) == 0 and a.slot(0) == (ITEM['iron_ingot'], 1), 'strength (needs level 3) refused, payment kept')
    set_beacon(a, SPEED, SPEED); a.pump(0.3)
    expect(a.data.get((win, 1), 0) == 0, 'a secondary effect below level 4 is refused')
    n, nw = len(a.events), len(w.events)
    set_beacon(a, SPEED); a.pump(0.4)
    expect(a.data.get((win, 1)) == SPEED + 1, f'speed chosen (data slot 1 = id + 1): {a.data.get((win, 1))}')
    expect(a.slot(0) == (0, 0), f'the payment is used up: {a.slot(0)}')
    expect(any('beacon.power_select' in s for s in sounds(a, n)), f'power select sound: {sounds(a, n)}')
    wait_effect(a, n, SPEED, 0, 220, 'speed I for 11 s (ambient, visible) reaches the chooser')
    wait_effect(w, nw, SPEED, 0, 220, 'and the other player nearby')
    expect(any('beacon.ambient' in s for s in sounds(a, n)), 'ambient sound with each pulse')
    # An emerald put in by hand and left there is dropped at the player on close (vanilla
    # BeaconMenu.removed), to be picked up again two seconds later.
    a.click(30); a.pump(0.2); a.click(0); a.pump(0.3)
    expect(a.slot(0) == (ITEM['emerald'], 1), f'emerald placed in the payment slot: {a.slot(0)}')
    n = len(a.events)
    a.close(); a.pump(0.4)
    expect(any(e[0] == 'add_entity' and e[2] == ITEM_ENTITY for e in a.events[n:]), 'closing drops the payment as an item')
    back = lambda: [e for e in a.events[n:] if e[0] == 'set_slot' and e[1] == 0 and e[3] == ITEM['emerald']]
    a.pump(1.0)
    for dz in (1.5, 2.5, 3.5):   # it is thrown ahead, as from the player's hand, and lands ~3 blocks out
        a.move(x + 0.5, y, z + dz); a.pump(0.1)
    got = wait_for(a, lambda: back() and any(e[0] == 'take' for e in a.events[n:]), 4)
    a.move(x + 0.5, y, z + 0.5)
    expect(got, f'and the player picks it up again: {back()}')

    # ---- the big beacon: level 4, a secondary effect ----
    a.creative(37, 'diamond', 1); a.creative(38, 'emerald', 1); a.pump(0.3)
    a.move(x + 3.5, y, z + 0.5); a.pump(0.2)
    win = open_beacon(BX, y + 4, z, 4, 'level-4 beacon')
    a.click(29); a.pump(0.2); a.click(0); a.pump(0.3)
    expect(a.slot(0) == (ITEM['diamond'], 1), f'diamond in the payment slot: {a.slot(0)}')
    set_beacon(a, REGEN); a.pump(0.3)
    expect(a.data.get((win, 1), 0) == 0 and a.slot(0)[1] == 1, 'regeneration as the primary effect is refused')
    n, nw = len(a.events), len(w.events)
    set_beacon(a, HASTE, HASTE); a.pump(0.4)
    expect(a.data.get((win, 1)) == HASTE + 1 and a.data.get((win, 2)) == HASTE + 1, f'haste twice chosen: {a.data.get((win, 1))} {a.data.get((win, 2))}')
    wait_effect(a, n, HASTE, 1, 340, 'haste II for 17 s from the level-4 beacon')
    wait_effect(w, nw, HASTE, 1, 340, 'haste II for the other player too')
    a.click(30); a.pump(0.2); a.click(0); a.pump(0.3)
    n = len(a.events)
    set_beacon(a, RESISTANCE, REGEN); a.pump(0.4)
    expect(a.data.get((win, 1)) == RESISTANCE + 1 and a.data.get((win, 2)) == REGEN + 1, f'resistance + regeneration chosen: {a.data.get((win, 1))} {a.data.get((win, 2))}')
    wait_effect(a, n, RESISTANCE, 0, 340, 'resistance I')
    wait_effect(a, n, REGEN, 0, 340, 'regeneration I as the secondary effect')
    a.close(); a.pump(0.3)
    be = [e for e in a.events if e[0] == 'block_entity' and e[1] == (BX, y + 4, z) and e[2] == BEACON_BE]
    expect(bool(be) and b'minecraft:resistance' in be[-1][3], 'the beacon block entity carries the chosen effects')
else:
    # ---- phase 2: saved effects, a blocked beam, breaking ----
    a.move(x + 3.5, y, z + 0.5); a.pump(0.2)
    n, nw = len(a.events), len(w.events)
    win = open_beacon(BX, y + 4, z, 4, 'saved level-4 beacon')
    expect(a.data.get((win, 1)) == RESISTANCE + 1 and a.data.get((win, 2)) == REGEN + 1, f'the saved choice comes back: {a.data.get((win, 1))} {a.data.get((win, 2))}')
    wait_effect(a, n, RESISTANCE, 0, 340, 'resistance again after the restart')
    a.close(); a.pump(0.2)
    a.move(x + 0.5, y, z + 0.5); a.pump(0.2)
    wait_effect(w, nw, SPEED, 0, 220, 'the small beacon gives speed again')
    a.sneak(True); a.creative(36, 'obsidian', 1); a.pump(0.3)
    a.use_on(SX, y + 1, z); pump_both(0.5)
    n, nw = len(a.events), len(w.events)
    pump_both(9)
    expect(not effects(w, nw, SPEED) and effects(w, nw, RESISTANCE), f'obsidian over the small beacon stops its speed (others go on): {len(effects(w, nw, SPEED))} speed, {len(effects(w, nw, RESISTANCE))} resistance')
    n = len(a.events)
    a.dig(SX, y + 1, z); a.pump(0.5)
    expect(any('beacon.deactivate' in s for s in sounds(a, n)), f'breaking a beacon plays its deactivate sound: {sounds(a, n)}')
