#!/usr/bin/env python3
# Scripted Java 26.4.1 test of mobs against a creative-mode Flint on a flat world: a pig
# spawn egg used on the ground spawns a pig (ADD_ENTITY, its data and attributes), the pig
# wanders and looks around (move, rotate and head packets), makes sounds, takes damage from
# a sword (DAMAGE_EVENT, hurt sound), panics, dies (entity event 3), drops porkchops and
# disappears (entity event 60, REMOVE_ENTITIES).
# Phase "save" spawns three pigs and leaves them; stop the server with SIGINT, start it again
# on the same world and run phase "load": the pigs come back where they were (entity region
# files).
#
#   python3 tools/mob_bot.py <host> <port> <out-dir> [kill|save|load]
import re
import os, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PHASE = sys.argv[4] if len(sys.argv) > 4 else 'kill'
ITEM = {'pig_spawn_egg': 1306, 'diamond_sword': 1073, 'porkchop': 1120}
PIG, ITEM_ENTITY = 103, 74
javabot.setup(HOST, PORT, OUT, ITEM)

seen = []  # (time, packet id, entity id, payload)
where = {}  # entity id -> position, from spawn, move and sync packets
orig = javabot.Client.on_packet

def on_packet(self, pid, data):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(data, 0); j += 16; _, j = javabot.rvi(data, j)
            where[eid] = list(struct.unpack('>ddd', data[j:j+24]))
        elif pid in (55, 56):
            eid, j = javabot.rvi(data, 0)
            if eid in where:
                for k, d in enumerate(javabot.read_delta(data, j)[0]):
                    where[eid][k] += d
        elif pid == 36:
            eid, j = javabot.rvi(data, 0)
            where[eid] = javabot.read_path(data, j)[0]
        if pid in (55, 56, 58, 86, 104, 102, 135, 26, 36):
            eid, _ = javabot.rvi(data, 0)
            seen.append((time.time(), pid, eid, data))
        elif pid == 35:
            seen.append((time.time(), pid, struct.unpack('>i', data[:4])[0], data))
    orig(self, pid, data)

javabot.Client.on_packet = on_packet

a = join('Herder')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def my_pigs():
    # Pigs near the bot: natural spawning adds others 24+ blocks away.
    return [e for e in a.events if e[0] == 'add_entity' and e[2] == PIG
            and (e[1] not in where or (where[e[1]][0] - x) ** 2 + (where[e[1]][2] - z) ** 2 < 16 * 16)]
if PHASE == 'save':
    for k in range(3):
        a.creative(36, 'pig_spawn_egg', 1); a.pump(0.2)
        a.use_on(x + 2 + k, y - 1, z + 2, 1); a.pump(0.5)
    a.pump(3)
    pigs = my_pigs()
    ok = expect(len(pigs) == 3, f'three pigs spawned: {[(e[1], [round(v, 2) for v in where.get(e[1], [])]) for e in pigs]}')
    open(os.path.join(OUT, 'pigs.txt'), 'w').write(repr([where[e[1]] for e in pigs if e[1] in where]))
    print('ALL PASS' if ok else 'SOME FAILED')
    sys.exit(0 if ok else 1)
if PHASE == 'load':
    a.pump(3)
    pigs = my_pigs()
    before = eval(open(os.path.join(OUT, 'pigs.txt')).read())
    ok = expect(len(pigs) == 3, f'three pigs back after a restart: {[(e[1], [round(v, 2) for v in where.get(e[1], [])]) for e in pigs]}')
    near = all(any(abs(p[0] - b[0]) < 3 and abs(p[2] - b[2]) < 3 for b in before) for p in [where[e[1]] for e in pigs if e[1] in where])
    ok &= expect(near and len(pigs) > 0, f'where they were left: before {[[round(v, 2) for v in b] for b in before]}')
    a.pump(4)
    moves = [s for s in seen if s[1] in (55, 56) and any(s[2] == e[1] for e in pigs)]
    ok &= expect(len(moves) >= 1, f'loaded pigs still wander: {len(moves)} moves')
    print('ALL PASS' if ok else 'SOME FAILED')
    sys.exit(0 if ok else 1)
a.creative(36, 'pig_spawn_egg', 1); a.pump(0.2)
a.use_on(x + 3, y - 1, z, 1); a.pump(1.0)

ok = True
pigs = my_pigs()
ok &= expect(len(pigs) == 1, f'spawn egg spawns one pig: {pigs}')
pig = pigs[-1][1] if pigs else -1
ok &= expect(any(p == 102 and e == pig for _, p, e, _ in seen), 'pig data sent (SET_ENTITY_DATA)')

a.pump(12)
moves = [s for s in seen if s[2] == pig and s[1] in (55, 56)]
turns = [s for s in seen if s[2] == pig and s[1] in (58, 86)]
ok &= expect(len(moves) >= 3, f'pig walks around: {len(moves)} move packets')
ok &= expect(len(turns) >= 3, f'pig turns and looks around: {len(turns)} rotation packets')
sounds = [e for e in a.events if e[0] == 'sound' and 'pig' in e[1]]
ok &= expect(True, f'pig sounds so far: {[s[1] for s in sounds]}')
# Pigs play their sound variant's step sound at 0.15 volume, in the neutral sound source (6).
steps = [x for x in a.sounds if re.fullmatch(r'minecraft:entity\.pig[a-z_]*\.step', x[0])]
ok &= expect(len(steps) >= 2 and all(x[1] == 6 and x[3] == 0.15 and x[4] == 1.0 for x in steps), f'walking pig steps: {steps[:3]} ({len(steps)})')

# Hit it with a sword until it dies (pigs have 10 health, a diamond sword deals 7).
a.creative(36, 'diamond_sword', 1); a.pump(1.0)
hits = 0
for _ in range(6):
    if pig in where:
        px, py, pz = where[pig]
        a.move(px - 1.5, py, pz); a.pump(0.1)
    a.send(1, vi(pig)); hits += 1; a.pump(1.0)
    if any(p == 35 and e == pig and d[4] == 3 for _, p, e, d in seen):
        break
dmg = [s for s in seen if s[2] == pig and s[1] == 26]
ok &= expect(len(dmg) >= 1, f'pig takes damage (DAMAGE_EVENT): {len(dmg)} after {hits} hits')
# Pigs pick a random sound variant (classic, big or mini), so any pig sound counts.
pig_sound = lambda e, what: e[0] == 'sound' and re.fullmatch(r'minecraft:entity\.pig[a-z_]*\.' + what, e[1])
hurt = [e for e in a.events if pig_sound(e, 'hurt')]
death = [e for e in a.events if pig_sound(e, 'death')]
ok &= expect(len(death) == 1, f'death sound (hurt sounds only for hits that do not kill): {len(hurt)} hurt, {len(death)} death')
ok &= expect(any(p == 35 and e == pig and d[4] == 3 for _, p, e, d in seen), 'pig dies (entity event 3)')
a.pump(2.0)
ok &= expect(any(p == 35 and e == pig and d[4] == 60 for _, p, e, d in seen), 'death poof (entity event 60)')
ok &= expect(any(e[0] == 'remove' and pig in e[1] for e in a.events), 'pig removed (REMOVE_ENTITIES)')
items = [e for e in a.events if e[0] == 'add_entity' and e[2] == ITEM_ENTITY]
ok &= expect(len(items) >= 1, f'pig drops loot: {len(items)} item entities')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
