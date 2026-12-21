#!/usr/bin/env python3
# Scripted Java 26.4.1 test of piglins against a creative-mode Flint on a flat Overworld:
# summoned piglins come grown with a crossbow or a golden sword (or spear), or small and
# empty-handed; a piglin goes for a gold ingot lying near it, holds it in its off hand while
# it admires it (with its sound), then throws something from the bartering table and lets
# go of the ingot; it takes an ingot from the player's hand as well; it leaves a survival
# player in a golden helmet alone and attacks one without gold (aggressive flag, arm
# swings, its angry sound); opening a chest in front of it angers it even when the player
# wears gold; a piglin with a crossbow pulls the string (charging flag), loads it and
# shoots arrows; a baby piglin carries the baby flag; outside the Nether a piglin turns
# into a zombified piglin after fifteen seconds and keeps its sword.
#
#   python3 tools/piglin_bot.py ops > <server folder>/ops.json
#   python3 tools/piglin_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st, vi

NAME = 'Emberly'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {'air': 0, 'gold_ingot': 1045})
PIGLIN, ZOMBIFIED_PIGLIN, ITEM, ARROW = 104, 160, 74, 6
GOLD_INGOT, GOLDEN_SWORD, CROSSBOW, GOLDEN_SPEAR = 1045, 1063, 1517, 1476
MOB_FLAGS, AGGRESSIVE, PIGLIN_BABY, PIGLIN_CHARGING = 15, 4, 17, 18
DAMAGE_EVENT, SET_ENTITY_DATA, SET_EQUIPMENT, SWING_ANIMATION, TAKE_ITEM = 26, 102, 105, 124, 128
INTERACT = 26
IMMUNE = 'IsImmuneToZombification:1b,PersistenceRequired:1b'
SWORD = 'equipment:{mainhand:{id:"minecraft:golden_sword",count:1}}'

history = {}     # entity id -> [(index, value)] in arrival order
where = {}       # entity id -> position
held = {}        # (entity id, slot) -> item (0 for nothing)
swings = []      # entity ids, one per main arm swing
damage = []      # (entity hurt, entity that caused it)
taken = []       # (item entity, collector)
orig = javabot.Client.on_packet

def parse_data(d):
    eid, j = javabot.rvi(d, 0)
    while j < len(d):
        idx = d[j]; j += 1
        if idx == 0xff:
            break
        ty, j = javabot.rvi(d, j)
        if ty in (0, 8):
            v = d[j]; j += 1
        elif ty == 3:
            v = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ty in (1, 14, 15) or ty >= 20:
            v, j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read (items, text...): stop here
        history.setdefault(eid, []).append((idx, v))

def parse_equipment(d):
    eid, j = javabot.rvi(d, 0)
    while j < len(d):
        slot = d[j]; j += 1
        cnt, j = javabot.rvi(d, j)
        item = 0
        if cnt:
            item, j = javabot.rvi(d, j)
            add, j = javabot.rvi(d, j)
            rem, j = javabot.rvi(d, j)
        held[(eid, slot & 0x7f)] = item
        if not slot & 0x80 or (cnt and (add or rem)):
            break  # the last entry, or components this test does not read

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0)
            if eid in where:
                for k, v in enumerate(javabot.read_delta(d, j)[0]):
                    where[eid][k] += v
        elif pid == 36:
            eid, j = javabot.rvi(d, 0)
            where[eid] = javabot.read_path(d, j)[0]
        elif pid == SET_ENTITY_DATA:
            parse_data(d)
        elif pid == SWING_ANIMATION:
            eid, j = javabot.rvi(d, 0)
            if d[j] == 0:
                swings.append(eid)
        elif pid == DAMAGE_EVENT:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))
        elif pid == SET_EQUIPMENT:
            parse_equipment(d)
        elif pid == TAKE_ITEM:
            item, j = javabot.rvi(d, 0); collector, j = javabot.rvi(d, j)
            taken.append((item, collector))
    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join(NAME)
a.health = 20.0
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def run(cmd):
    a.send(7, st(cmd)); a.pump(0.5)

def added(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]

def removed(eid, since=0):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events[since:])

def summon(name, ty, px, py, pz, nbt=''):
    n = len(a.events)
    run(f'summon minecraft:{name} {px} {py} {pz} {nbt}'.strip())
    new = added(ty, n)
    return new[0] if new else -1

def piglin(px, pz, nbt=SWORD):
    return summon('piglin', PIGLIN, px, y, pz, '{' + IMMUNE + (',' + nbt if nbt else '') + '}')

def data(eid, idx):
    return [v for i, v in history.get(eid, []) if i == idx]

def flags(eid):
    return [v & AGGRESSIVE for v in data(eid, MOB_FLAGS)]

def wait(cond, secs):
    for _ in range(int(secs / 0.25)):
        if cond():
            return True
        a.pump(0.25)
    return cond()

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

def names(since):
    return sorted(set(s[0].replace('minecraft:entity.', '') for s in a.sounds[since:]))[:10]

def hurt(since):
    # Health that went down since event `since` (it also creeps back up between blows).
    before = [e[1] for e in a.events[:since] if e[0] == 'health']
    hp = [before[-1] if before else 20.0] + [e[1] for e in a.events[since:] if e[0] == 'health']
    return any(b < a_ for a_, b in zip(hp, hp[1:]))

def clear():
    run('gamemode creative')
    run('item replace entity @s armor.head with minecraft:air')
    run('kill @e[type=!player]')
    a.pump(1.0)
    a.move(x + 0.5, y, z + 0.5); a.pump(0.3)

ok = True
run('gamerule spawn_mobs false')
run('difficulty normal')
run('time set noon')
run('gamemode creative')
# Blows that land but do little harm: the player has to last the whole test.
run('effect give @s minecraft:resistance 100000 3 true')
for _ in range(3):
    run('kill @e[type=!player]')
    a.pump(1.0)
a.move(x + 0.5, y, z + 0.5); a.pump(0.5)

# Summoned piglins come armed, or small and empty-handed.
n0 = len(a.events)
for i in range(8):
    run(f'summon minecraft:piglin {x + 6.5} {y} {z - 3.5 + i}')
a.pump(1.5)
spawned = added(PIGLIN, n0)
babies = [p for p in spawned if data(p, PIGLIN_BABY)[-1:] == [1]]
grown = [p for p in spawned if p not in babies]
weapons = sorted(set(held.get((p, 0), 0) for p in grown))
ok &= expect(len(spawned) == 8 and grown and all(held.get((p, 0)) in (CROSSBOW, GOLDEN_SWORD, GOLDEN_SPEAR) for p in grown),
             f'summoned piglins (type {PIGLIN}) come grown with a crossbow, golden sword or spear: {len(grown)} grown holding {weapons}')
ok &= expect(all(held.get((p, 0), 0) == 0 for p in babies), f'small ones empty-handed: {len(babies)} babies holding {[held.get((p, 0), 0) for p in babies]}')
clear()

# Gold lying near a piglin: it fetches it, admires it in its off hand, then barters.
s0, n0 = len(a.sounds), len(a.events)
p1 = piglin(x + 3.5, z + 0.5)
a.pump(1.0)
ingot = summon('item', ITEM, x + 6.5, y, z + 0.5, '{Item:{id:"minecraft:gold_ingot",count:1},PickupDelay:0}')
wait(lambda: (ingot, p1) in taken and held.get((p1, 1)) == GOLD_INGOT, 10)
ok &= expect(p1 != -1 and (ingot, p1) in taken, f'a piglin picks up a gold ingot lying near it: {[t for t in taken if t[1] == p1]}')
ok &= expect(held.get((p1, 1)) == GOLD_INGOT, f'and holds it in its off hand: {held.get((p1, 1))}')
ok &= expect(heard(s0, 'entity.piglin.admiring_item'), f'with its admiring sound: {names(s0)}')
n1 = len(a.events)
wait(lambda: held.get((p1, 1)) == 0 and added(ITEM, n1), 10)
ok &= expect(held.get((p1, 1)) == 0 and len(added(ITEM, n1)) >= 1, f'about six seconds later it throws what it bartered and lets go of the ingot: items {added(ITEM, n1)}, off hand {held.get((p1, 1))}')

# It takes an ingot from the player's hand too.
a.creative(36, 'gold_ingot', 1); a.pump(0.3)
wait(lambda: False, 1.5)
if p1 in where:
    px, py, pz = where[p1]
    a.move(px - 1.5, y, pz); a.pump(0.2)
    a.look_at(px, py + 1.2, pz); a.pump(0.1)
n2 = len(a.events)
a.send(INTERACT, vi(p1) + vi(0) + vi(0) + b'\x00'); a.pump(0.5)
ok &= expect(held.get((p1, 1)) == GOLD_INGOT, f'it takes an ingot from the player\'s hand: off hand {held.get((p1, 1))}')
wait(lambda: held.get((p1, 1)) == 0 and added(ITEM, n2), 10)
ok &= expect(len(added(ITEM, n2)) >= 1, f'and barters that one as well: items {added(ITEM, n2)}')
a.creative(36, 'air', 0); a.pump(0.2)
clear()

# A golden helmet keeps a survival player safe; without it the piglin attacks.
p2 = piglin(x + 4.5, z + 0.5)
run('item replace entity @s armor.head with minecraft:golden_helmet')
n0, w0 = len(a.events), len(swings)
run('gamemode survival')
a.pump(4.0)
ok &= expect(p2 != -1 and AGGRESSIVE not in flags(p2) and p2 not in swings[w0:] and not hurt(n0), f'it leaves a survival player in a golden helmet alone: flags {flags(p2)}')
s0, n0, w0 = len(a.sounds), len(a.events), len(swings)
run('item replace entity @s armor.head with minecraft:air')
wait(lambda: hurt(n0) and p2 in swings[w0:], 15)
ok &= expect(hurt(n0) and p2 in swings[w0:], f'and attacks one without gold (arm swings): health went down {hurt(n0)}, swings {swings[w0:].count(p2)}')
ok &= expect(AGGRESSIVE in flags(p2), f'aggressive (mob flag {AGGRESSIVE}) while it fights: {flags(p2)}')
ok &= expect(heard(s0, 'entity.piglin.angry'), f'with its angry sound: {names(s0)}')
run('gamemode creative')
wait(lambda: flags(p2)[-1:] == [0], 6)
ok &= expect(flags(p2)[-1:] == [0], f'it calms down when the player is creative again: {flags(p2)[-4:]}')
clear()

# Opening a chest in front of a piglin angers it, gold or not.
run(f'setblock {x + 1} {y} {z} minecraft:chest[facing=west]')
p3 = piglin(x + 5.5, z + 0.5)
run('item replace entity @s armor.head with minecraft:golden_helmet')
run('gamemode survival')
a.pump(3.0)
quiet = AGGRESSIVE not in flags(p3)
n0, w0 = len(a.events), len(swings)
a.use_on(x + 1, y, z, 4); a.pump(0.5)
opened = any(e[0] == 'open_screen' for e in a.events[n0:])
wait(lambda: AGGRESSIVE in flags(p3), 4)
ok &= expect(p3 != -1 and quiet and opened and AGGRESSIVE in flags(p3), f'opening a chest in front of a piglin angers it though the player wears gold: calm before {quiet}, chest opened {opened}, flags {flags(p3)}')
a.close(); a.pump(0.3)
wait(lambda: p3 in swings[w0:], 8)
ok &= expect(p3 in swings[w0:], f'and it attacks: swings {swings[w0:].count(p3)}')
clear()
run(f'setblock {x + 1} {y} {z} minecraft:air')

# A piglin with a crossbow loads it and shoots.
s0, n0 = len(a.sounds), len(a.events)
p4 = piglin(x + 9.5, z + 0.5, 'equipment:{mainhand:{id:"minecraft:crossbow",count:1}}')
baby = summon('piglin', PIGLIN, x + 3.5, y, z + 3.5, '{IsBaby:1b,' + IMMUNE + '}')
run('gamemode survival')
wait(lambda: added(ARROW, n0), 20)
ok &= expect(p4 != -1 and held.get((p4, 0)) == CROSSBOW and 1 in data(p4, PIGLIN_CHARGING), f'a piglin with a crossbow pulls the string (data {PIGLIN_CHARGING}): {data(p4, PIGLIN_CHARGING)[:6]}')
ok &= expect(len(added(ARROW, n0)) >= 1, f'and shoots arrows (type {ARROW}): {len(added(ARROW, n0))}')
ok &= expect(heard(s0, 'item.crossbow.loading_start') and heard(s0, 'item.crossbow.shoot'), f'with the crossbow\'s sounds: {sorted(set(s[0] for s in a.sounds[s0:] if "crossbow" in s[0]))}')
ok &= expect(baby != -1 and data(baby, PIGLIN_BABY)[-1:] == [1] and AGGRESSIVE not in flags(baby), f'a baby piglin carries the baby flag (data {PIGLIN_BABY}) and does not fight: {data(baby, PIGLIN_BABY)}, flags {flags(baby)}')
clear()

# Outside the Nether a piglin turns into a zombified piglin after fifteen seconds.
s0, n0 = len(a.sounds), len(a.events)
p5 = summon('piglin', PIGLIN, x + 5.5, y, z + 0.5, '{PersistenceRequired:1b,' + SWORD + '}')
a.pump(10.0)
ok &= expect(p5 != -1 and not removed(p5, n0) and not added(ZOMBIFIED_PIGLIN, n0), 'a piglin in the Overworld is still a piglin after ten seconds')
wait(lambda: removed(p5, n0) and added(ZOMBIFIED_PIGLIN, n0), 10)
new = added(ZOMBIFIED_PIGLIN, n0)
a.pump(0.5)
ok &= expect(removed(p5, n0) and len(new) == 1, f'after fifteen it is a zombified piglin: piglin gone {removed(p5, n0)}, zombified piglins {new}')
ok &= expect(len(new) == 1 and held.get((new[0], 0)) == GOLDEN_SWORD, f'that keeps the golden sword: {[held.get((e, 0)) for e in new]}')
ok &= expect(heard(s0, 'entity.piglin.converted_to_zombified'), f'with the sound of it: {names(s0)}')
clear()

# The end of the test, for the Bedrock watcher.
run('kill @e[type=!player]')
run(f'summon minecraft:armor_stand {x + 2.5} {y} {z + 2.5}')
a.pump(1.0)

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
