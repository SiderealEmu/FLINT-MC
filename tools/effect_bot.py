# Scripted Java 26.4.1 test of mob effects and attributes against Flint.
#
# Phase 1 (creative server, fresh world): drinking a potion of swiftness (the effect and
# the movement speed modifier), a golden apple (regeneration, absorption hearts), armor and
# an Efficiency pickaxe (armor, toughness, mining efficiency and attack speed attributes),
# milk (clears effects), an ominous bottle (bad omen, saved), and survival gear for phase 2.
#
#   python3 tools/effect_bot.py <host> <port> <out-dir> 1
#   python3 tools/effect_bot.py patch <world>/players/data     # make the saved player survival
#   python3 tools/effect_bot.py <host> <port> <out-dir> 2    # same world, server restarted
#
# Phase 2 (the saved player now in survival): saved effects come back, poison hurts down to
# half a heart at most, harming potions, and a totem of undying saving the player.
import sys, os, struct, gzip, glob
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

if sys.argv[1] == 'patch':
    tag = b'\x03\x00\x0eplayerGameType'
    for f in glob.glob(os.path.join(sys.argv[2], '*.dat')):
        raw = gzip.decompress(open(f, 'rb').read())
        i = raw.find(tag)
        if i >= 0:
            raw = raw[:i + len(tag)] + struct.pack('>i', 0) + raw[i + len(tag) + 4:]
            open(f, 'wb').write(gzip.compress(raw))
            print('patched', f)
    sys.exit(0)

import javabot
from javabot import expect, join, vi, rvi, st

HOST, PORT, OUT, PHASE = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ITEM = {'potion': 1295, 'golden_apple': 1123, 'milk_bucket': 1158, 'diamond_chestplate': 1108,
        'diamond_pickaxe': 1075, 'totem_of_undying': 1479, 'ominous_bottle': 1685, 'glass_bottle': 1294,
        'bucket': 1151, 'stone': 1}
javabot.setup(HOST, PORT, OUT, ITEM)
C_ENCH, C_POTION, C_OMINOUS = 13, 54, 66
POTION = {'swiftness': 13, 'strong_harming': 27, 'poison': 28, 'invisibility': 6}
EFFICIENCY = 8
# Mob effect registry ids
SPEED, REGENERATION, FIRE_RES, POISON, ABSORPTION, BAD_OMEN = 0, 9, 11, 18, 21, 30
# Attribute registry ids
ARMOR, TOUGHNESS, ATTACK_SPEED, MINING_EFF, MOVE_SPEED = 1, 2, 5, 24, 26

def potion(name):
    # PotionContents: optional potion, optional colour, custom effects, optional name
    return (C_POTION, b'\x01' + vi(POTION[name]) + b'\x00' + vi(0) + b'\x00')

def f64(b, j): return struct.unpack('>d', b[j:j+8])[0], j + 8

orig = javabot.Client.on_packet
def on_packet(self, pid, data):
    orig(self, pid, data)
    if self.state != 'play':
        return
    if pid == 136:
        e, j = rvi(data, 0); eff, j = rvi(data, j); amp, j = rvi(data, j); dur, j = rvi(data, j)
        if e == self.id: self.events.append(('effect', eff, amp, dur, data[j]))
    elif pid == 80:
        e, j = rvi(data, 0); eff, j = rvi(data, j)
        if e == self.id: self.events.append(('effect_gone', eff))
    elif pid == 135:
        e, j = rvi(data, 0); n, j = rvi(data, j)
        for _ in range(n):
            a, j = rvi(data, j); base, j = f64(data, j); m, j = rvi(data, j); mods = []
            for _ in range(m):
                ln, j = rvi(data, j); mid = data[j:j+ln].decode(); j += ln
                amt, j = f64(data, j); op, j = rvi(data, j); mods.append((mid, round(amt, 6), op))
            self.events.append(('attr', a, base, mods))
    elif pid == 102:
        e, j = rvi(data, 0)
        look = {}
        while j < len(data) and data[j] != 0xff:
            idx = data[j]; ser, j = rvi(data, j + 1)
            if ser == 3:
                v = struct.unpack('>f', data[j:j+4])[0]; j += 4
                if e == self.id and idx == 17: self.events.append(('absorption', v))
            elif ser in (0, 8):
                look[idx] = data[j]; j += 1
            elif ser == 1:
                look[idx], j = rvi(data, j)
            elif ser == 17:
                n, j = rvi(data, j); parts = []
                for _ in range(n):
                    ty, j = rvi(data, j)
                    if ty == 28: parts.append((ty, struct.unpack('>I', data[j:j+4])[0])); j += 4
                    else: parts.append((ty, 0))
                look[idx] = parts
            else: break
        if 10 in look: self.events.append(('look', e, look.get(0, 0), look[10], look.get(11)))
    elif pid == 35:
        e, ev = struct.unpack('>iB', data[:5])
        self.events.append(('entity_event', e, ev))
    elif pid == 26:
        e, j = rvi(data, 0); ty, j = rvi(data, j)
        if e == self.id: self.events.append(('damage', ty))
javabot.Client.on_packet = on_packet

def ev(kind):
    return [e for e in a.events if e[0] == kind]

def attr(i):
    xs = [e for e in ev('attr') if e[1] == i]
    return xs[-1] if xs else None

def use(slot):
    """Select a hotbar slot and eat or drink what is there (the use key held down)."""
    a.send(54, struct.pack('>h', slot)); a.pump(0.1)
    a.send(67, vi(0) + vi(1) + struct.pack('>ff', 0.0, 0.0))

a = join('Brewer')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

if PHASE == '1':
    # ---- potion of swiftness ----
    a.creative(36, 'potion', 1, [potion('swiftness')]); a.pump(0.2)
    a.events.clear()
    use(0); a.pump(2.0)
    eff = [e for e in ev('effect') if e[1] == SPEED]
    expect(eff and eff[-1][2:4] == (0, 3600) and eff[-1][4] & 8, f'drinking swiftness gives Speed I for 3:00 (blending in): {eff}')
    sp = attr(MOVE_SPEED)
    expect(sp and ('minecraft:effect.speed', 0.2, 2) in sp[3] and abs(sp[2] - 0.1) < 1e-6, f'and the movement speed modifier: {sp}')
    expect(a.slot(36, 0)[0] == ITEM['glass_bottle'] or a.slot(36, 0) == (ITEM['potion'], 1), f'the bottle is left (creative keeps the potion): {a.slot(36, 0)}')

    # ---- golden apple ----
    a.creative(36, 'golden_apple', 1); a.pump(0.2)
    a.events.clear()
    use(0); a.pump(2.0)
    effs = {e[1]: e[2:4] for e in ev('effect')}
    expect(effs.get(REGENERATION) == (1, 100) and effs.get(ABSORPTION) == (0, 2400), f'a golden apple gives Regeneration II and Absorption: {effs}')
    ab = ev('absorption')
    expect(ab and ab[-1][1] == 4.0, f'two absorption hearts appear: {ab}')
    ma = attr(22)
    expect(ma and ('minecraft:effect.absorption', 4.0, 0) in ma[3], f'max absorption rises: {ma}')

    # ---- another player sees the effects ----
    s = join('Seer')
    s.pump(0.5)
    lk = [e for e in s.events if e[0] == 'look' and e[1] == a.id]
    expect(lk and len(lk[-1][3]) == 3 and lk[-1][2] == 0, f'a player joining later sees swirling particles (3 effects): {lk}')
    s.events.clear()
    a.creative(36, 'potion', 1, [potion('invisibility')]); a.pump(0.2)
    use(0); a.pump(2.0); s.pump(0.2)
    lk = [e for e in s.events if e[0] == 'look' and e[1] == a.id]
    expect(lk and lk[-1][2] & 0x20 and len(lk[-1][3]) == 4, f'invisibility: the invisible flag and a fourth colour: {lk}')

    # ---- armor and tools ----
    a.events.clear()
    a.creative(6, 'diamond_chestplate', 1); a.pump(0.3)
    ar, tg = attr(ARMOR), attr(TOUGHNESS)
    expect(ar and ar[3] == [('minecraft:armor.chestplate', 8.0, 0)], f'a diamond chestplate gives 8 armor: {ar}')
    expect(tg and tg[3] == [('minecraft:armor.chestplate', 2.0, 0)], f'and 2 toughness: {tg}')
    a.creative(37, 'diamond_pickaxe', 1, [(C_ENCH, vi(1) + vi(EFFICIENCY) + vi(5))]); a.pump(0.2)
    a.events.clear()
    a.send(54, struct.pack('>h', 1)); a.pump(0.3)
    me, asp = attr(MINING_EFF), attr(ATTACK_SPEED)
    expect(me and me[3] == [('minecraft:enchantment.efficiency/mainhand', 26.0, 0)], f'Efficiency V in hand: +26 mining efficiency: {me}')
    expect(asp and ('minecraft:base_attack_speed', -2.8, 0) in asp[3], f'and the pickaxe attack speed: {asp}')
    a.events.clear()
    a.send(54, struct.pack('>h', 0)); a.pump(0.3)
    me = attr(MINING_EFF)
    expect(me and me[3] == [], f'switching away drops the modifier: {me}')

    # ---- milk ----
    a.creative(36, 'milk_bucket', 1); a.pump(0.2)
    a.events.clear()
    use(0); a.pump(2.0)
    gone = sorted(e[1] for e in ev('effect_gone'))
    expect(SPEED in gone and ABSORPTION in gone, f'milk clears the effects: removed {gone}')
    sp = attr(MOVE_SPEED)
    expect(sp and not any(m[0] == 'minecraft:effect.speed' for m in sp[3]), f'and the speed modifier: {sp}')
    ab = ev('absorption')
    expect(ab and ab[-1][1] == 0.0, f'and the absorption hearts: {ab}')
    s.pump(0.3)
    lk = [e for e in s.events if e[0] == 'look' and e[1] == a.id]
    expect(lk and lk[-1][2] == 0 and lk[-1][3] == [], f'the other player sees it visible, no particles: {lk[-1:]}')

    # ---- ominous bottle (bad omen III, saved for phase 2) ----
    a.creative(36, 'ominous_bottle', 1, [(C_OMINOUS, vi(2))]); a.pump(0.2)
    a.events.clear()
    use(0); a.pump(2.0)
    eff = [e for e in ev('effect') if e[1] == BAD_OMEN]
    expect(eff and eff[-1][2:4] == (2, 120000) and eff[-1][4] & 7 == 4, f'an ominous bottle gives Bad Omen III for 100 minutes, icon only: {eff}')

    # ---- gear for the survival phase ----
    a.creative(45, 'totem_of_undying', 1)
    a.creative(36, 'potion', 1, [potion('poison')])
    a.creative(37, 'potion', 1, [potion('strong_harming')])
    a.creative(38, 'potion', 1, [potion('strong_harming')])
    a.creative(6, 'stone', 1)   # no armor in phase 2
    a.pump(0.5)
    print('done')

else:
    effs = {e[1]: e[2:4] for e in ev('effect')}
    expect(BAD_OMEN in effs and effs[BAD_OMEN][0] == 2, f'the saved Bad Omen comes back on join: {effs}')
    a.pump(3.0)   # spawn protection
    a.events.clear()
    use(0); a.pump(1.8)
    eff = [e for e in ev('effect') if e[1] == POISON]
    expect(eff and eff[-1][2:4] == (0, 900), f'drinking poison: Poison I for 0:45: {eff}')
    a.pump(2.6)
    hp = a.health
    expect(hp is not None and 16 <= hp < 20, f'poison hurts a point every 1.25 s: health {hp}')
    expect(ev('damage'), f'as magic damage events: {ev("damage")[:3]}')
    a.events.clear()
    use(1); a.pump(1.8)
    expect(a.health is not None and a.health <= 8, f'Harming II takes 12: health {a.health}')
    a.events.clear()
    use(2); a.pump(1.8)
    totem = [e for e in ev('entity_event') if e[1] == a.id and e[2] == 35]
    expect(totem, f'the second one kills, but the totem saves the player (entity event 35): {ev("entity_event")}')
    hs = [e[1] for e in ev('health')]
    expect(1.0 in hs and min(hs) == 1.0, f'with health set to half a heart (then healing): {hs[:6]}')
    effs = {e[1]: e[2:4] for e in ev('effect')}
    gone = sorted(e[1] for e in ev('effect_gone'))
    expect(effs.get(REGENERATION) == (1, 900) and effs.get(ABSORPTION) == (1, 100) and effs.get(FIRE_RES) == (0, 800),
           f'and the totem effects: {effs}')
    expect(POISON in gone and BAD_OMEN in gone, f'after clearing the others: {gone}')
    ab = ev('absorption')
    expect(ab and ab[-1][1] == 8.0, f'four absorption hearts: {ab}')
    expect(a.slot(45, 0) == (0, 0), f'the totem is used up: {a.slot(45, 0)}')
    print('done')
