#!/usr/bin/env python3
"""Things that cross the edge of what ticks, or stand on both sides of it, on vanilla and on Flint.

  tick_edge.py WORK_DIR VANILLA_DIR FLINT_BINARY

With a simulation distance of 5 entities tick up to x = 96, blocks up to x = 112. Each lane builds something across
those, and what became of it is asked for after some ticks, then once more when somebody has come near. FORCED=1: the
same edges are made by `forceload` instead, with the player far away. ONLY=name,name: only these lanes. SHOW=1: tell
everything, not only what differs.
"""
import json
import os
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter

FORCED, SHOW = os.environ.get('FORCED'), os.environ.get('SHOW')
ws.PORTS.update({'vanilla': (29546, 29547), 'flint': (29548, 29549)})
COW = 'NoAI:1b,Silent:1b,PersistenceRequired:1b'

# What is built (z = 0 is the middle of a lane, eleven blocks wide), then what is done after a tick.
LANES = {
    'arrows': [f'summon arrow {x} -58 {z} {{Motion:[{v}d,0.3d,0d]}}' for x, z, v in ((85, -2, 1.5), (90, 0, 3), (95.5, 2, 0.4), (96.5, 3, 1))],
    'items': [f'summon item {x} -59 {z} {{Item:{{id:stone}},Motion:[{v}d,0.2d,0d]}}' for x, z, v in ((93, -2, 0.4), (95.9, 0, 0.1), (97, 2, 0.4))],
    'stream': ['fill 90 -60 -1 116 -60 1 glass', 'fill 90 -60 0 116 -60 0 air', 'setblock 90 -60 0 water', 'fill 89 -59 0 89 -60 0 glass',
               *(f'summon item {x}.5 -60 0.5 {{Item:{{id:{i}}}}}' for x, i in ((91, 'stone'), (95, 'dirt'), (96, 'sand')))],
    'water': [f'setblock {x} -60 {z} water' for x, z in ((110, -3), (111, 3))],
    'pistons': [*(f'setblock {x} -60 {z} piston[facing=east]' for x, z in ((94, -4), (95, -1), (97, 2), (110, 4))),
                *(f'summon cow {x} -60 {z} {{{COW}}}' for x, z in ((95.5, -3.5), (96.6, -0.5), (98.5, 2.5), (111.5, 4.5))),
                '~', *(f'setblock {x} -60 {z} redstone_block' for x, z in ((93, -4), (94, -1), (96, 2), (109, 4)))],
    'pistons far': [*(f'setblock {x} -60 {z} piston[facing=east]' for x, z in ((111, -3), (112, 0), (113, 3))), *(f'setblock {x} -60 {z} stone' for x, z in ((112, -3), (113, 0), (114, 3))),
                    '~', *(f'setblock {x} -60 {z} redstone_block' for x, z in ((110, -3), (111, 0), (112, 3)))],
    'tnt': ['summon tnt 94.5 -60 0.5 {fuse:15,Motion:[0d,0d,0d]}', *(f'summon {what} {x} -60 0.5 {{{COW}}}' for what, x in (('cow', 97.5), ('pig', 99.5), ('sheep', 92.5))),
            'summon armor_stand 96.5 -60 3.5', 'summon item 98.5 -60 2.5 {Item:{id:stone}}', 'summon tnt 98.5 -60 -2.5 {fuse:5,Motion:[0d,0d,0d]}'],
    'tnt lit': ['setblock 97 -60 0 tnt', 'setblock 95 -60 3 tnt', 'setblock 113 -60 0 tnt', '~', *(f'setblock {x} -60 {z} redstone_block' for x, z in ((97, 1), (95, 4), (113, 1)))],
    'rails': ['fill 80 -60 0 118 -60 0 rail[shape=east_west]', 'fill 80 -60 3 118 -60 3 powered_rail[shape=east_west,powered=true]', 'fill 80 -61 3 118 -61 3 redstone_block',
              'summon minecart 90.5 -59.9 0.5 {Motion:[0.4d,0d,0d]}', f'summon minecart 90.5 -59.9 3.5 {{Motion:[0.1d,0d,0d],Passengers:[{{id:pig,{COW}}}]}}',
              'summon minecart 98.5 -59.9 0.5'],
    'boat': ['fill 80 -61 -1 118 -61 1 blue_ice', 'summon oak_boat 90.5 -60 0.5 {Motion:[0.5d,0d,0d]}', f'summon cow 97.5 -60 0.5 {{{COW}}}'],
    'hoppers': [*(f'setblock {x} -60 {z} hopper[facing=east]' for x, z in ((95, 0), (96, 0), (97, 0), (110, 3), (111, 3), (112, 3), (113, 3))),
                'item replace block 95 -60 0 container.0 with stone 9', 'item replace block 110 -60 3 container.0 with stone 9', 'item replace block 112 -60 3 container.1 with dirt 9',
                'setblock 97 -60 -3 hopper', 'summon item 97.5 -59 -2.5 {Item:{id:sand}}', 'setblock 99 -60 -3 hopper', 'summon chest_minecart 99.5 -58.9 -2.5 {Items:[{Slot:0b,id:clay,count:5}]}'],
    'droppers': [*(f'setblock {x} -60 {z} dispenser[facing=east]{{Items:[{{Slot:0b,id:{i}}}]}}' for x, z, i in ((97, -4, 'iron_helmet'), (99, -2, 'tnt'), (97, 0, 'shears'), (110, 2, 'water_bucket'), (112, 4, 'water_bucket'))),
                 'summon armor_stand 98.5 -60 -3.5', f'summon sheep 98.5 -60 0.5 {{{COW}}}',
                 '~', *(f'setblock {x} -60 {z} redstone_block' for x, z in ((96, -4), (98, -2), (96, 0), (109, 2), (111, 4)))],
    'plates': [*(f'setblock {x} -60 {z} stone_pressure_plate' for x, z in ((95, 0), (96, 0), (98, 0))), *(f'summon cow {x} -60 0.5 {{{COW}}}' for x in (95.7, 98.5)),
               'setblock 95 -60 3 tripwire_hook[facing=east]', 'setblock 100 -60 3 tripwire_hook[facing=west]', 'fill 96 -60 3 99 -60 3 tripwire', 'summon item 97.5 -60 3.5 {Item:{id:stone}}'],
    'signal': ['fill 100 -60 0 125 -60 0 redstone_wire', *(f'setblock {x} -60 0 repeater[facing=west]' for x in range(104, 125, 2)), 'fill 104 -60 3 124 -60 3 observer[facing=west]',
               '~', 'setblock 99 -60 0 redstone_block', 'setblock 103 -60 3 stone'],
    'sand': [*(f'setblock {x} -56 0 sand' for x in (94, 95, 96, 97, 111, 112, 113)), 'summon falling_block 94.5 -57 2.5 {BlockState:{Name:sand},Motion:[0.3d,0.3d,0d]}',
             *(f'setblock {x} -57 -3 pointed_dripstone[vertical_direction=down]' for x in (95, 96, 112)), '~', 'fill 94 -56 1 113 -56 1 stone', 'fill 94 -56 1 113 -56 1 air'],
    'lightning': ['summon lightning_bolt 94.5 -60 0.5', *(f'summon pig {x} -60 0.5 {{{COW}}}' for x in (92.5, 96.5)), 'summon lightning_bolt 104.5 -60 0.5', f'summon cow 104.5 -60 1.5 {{{COW}}}'],
    'clouds': ['summon area_effect_cloud 95 -60 0.5 {Radius:3f,Duration:60,potion_contents:{potion:long_poison}}', *(f'summon cow {x} -60 0.5 {{{COW}}}' for x in (94.5, 97))],
    'potions': ['summon splash_potion 95.5 -57 0.5 {Item:{id:splash_potion,components:{potion_contents:{potion:strong_slowness}}}}', *(f'summon cow {x} -60 0.5 {{{COW}}}' for x in (94.5, 97))],
    'orbs': [f'summon experience_orb {x} -59 0.5 {{Value:{v},Motion:[{m}d,0.1d,0d]}}' for x, v, m in ((94, 3, 0.4), (97, 5, 0.3), (95.2, 7, 0))],
    'work': [*(f'setblock {x} -60 0 furnace{{Items:[{{Slot:0b,id:beef,count:4}},{{Slot:1b,id:coal,count:4}}]}}' for x in (95, 97, 111, 112, 114)),
             *(f'setblock {x} -60 2 campfire{{Items:[{{Slot:0b,id:beef}}],CookingTotalTimes:[I;30,30,30,30]}}' for x in (95, 97, 111, 112)),
             *(f'setblock {x} -60 4 brewing_stand{{Items:[{{Slot:0b,id:potion}},{{Slot:3b,id:nether_wart}},{{Slot:4b,id:blaze_powder}}]}}' for x in (97, 112))],
    'shoves': ['fill 93 -60 -2 98 -59 2 glass outline', 'fill 94 -60 -1 97 -59 1 air', *(f'summon {what} {x} -60 0.5 {{{COW}}}' for what, x in (('cow', 95.3), ('cow', 95.8), ('pig', 96.2), ('horse', 96.4), ('parrot', 96.1), ('villager', 95.9)))],
    'fire': ['fill 94 -61 -1 98 -61 1 netherrack', 'fill 94 -60 0 98 -60 0 fire', *(f'summon cow {x} -60 0.5 {{{COW}}}' for x in (95.5, 97.5)), 'setblock 97 -60 3 lava', 'setblock 111 -60 3 lava', 'setblock 113 -60 3 lava'],
}
STEPS = (2, 8, 30, 40)
FIELDS = ('Pos', 'Motion', 'Health', 'HurtTime', 'OnGround', 'Fire', 'fuse', 'Item.id', 'Item.count', 'Value', 'active_effects[0].id', 'equipment.head.id', 'Sheared', 'Items[0].count', 'inGround')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world/datapacks/e/data/e/function')
    pack = f'{folder}/world/datapacks/e'
    json.dump({'pack': {'description': '', 'min_format': 1, 'max_format': 999}}, open(f'{pack}/pack.mcmeta', 'w'))
    only = os.environ.get('ONLY')
    lanes = [n for n in LANES if not only or n in only.split(',')]
    # (From -80 on, in the chunks that tick; the more lanes there are, the closer they lie.)
    at = {n: -78 + i * 172 // max(len(lanes) - 1, 14) for i, n in enumerate(lanes)}
    parts = [[], []]
    for n in lanes:
        k = 0
        for c in LANES[n]:
            if c == '~': k = 1
            else: parts[k].append(f'execute positioned 0 0 {at[n]} run {moved(c, at[n])}')
    for name, lines in zip(('build', 'go'), parts): open(f'{pack}/data/e/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=10, ticks=5)
    for c in ('respawn_radius 0', 'spawn_mobs false', 'advance_time false', 'advance_weather false', 'random_tick_speed 0'): s.cmd(f'gamerule {c}')
    s.cmd('tick unfreeze')
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/edge', {})
        w = Sitter('P0', {})
        while not (w.pos and w.id): time.sleep(0.02)
    s.cmd('gamemode creative P0')
    s.cmd(f'tp P0 {-90.5 if FORCED else 0.5} -60 0.5')
    if FORCED:
        for x in (0, 48): s.cmd(f'forceload add {x} -80 {x + 47} 95')
    time.sleep(4)
    s.cmd('tick freeze')
    time.sleep(0.5)
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])

    def step(n):
        end = now() + n
        s.cmd(f'tick step {n}')
        while now() < end: time.sleep(0.05)
        time.sleep(0.2)

    def look(title):
        for n in lanes:
            found = []
            sel = f'type=!player,x=70,dx=80,y=-64,dy=30,z={at[n] - 5},dz=9.99'
            uuids = re.findall(r'\[I; ?[-\d, ]+\]', s.cmd(f'execute as @e[{sel}] run data get entity @s UUID'))
            for u in uuids:
                a, b, c, d = (int(v) & 0xffffffff for v in u[3:-1].split(','))
                who = f'{a:08x}-{b >> 16:04x}-{b & 0xffff:04x}-{c >> 16:04x}-{c & 0xffff:04x}{d:08x}'
                said = s.cmd(f'data get entity {who}')
                if ' data: ' not in said: continue
                f = dict(ws.flat(ws.snbt(ws.data(said))))
                # What broke or was lit flies about by chance: only what there is, and on which side.
                if 'here' not in f.get('.Tags', ''):
                    x = float(f['.Pos'].strip('[]').split(',')[0].strip(" 'd"))
                    found.append(f'{said.split(" has the")[0]:14} chunk {int(x // 16)} fuse {f.get(".fuse", "")}')
                    continue
                tell = [f'{said.split(" has the")[0]:14}'] + [f'{k}={short(v)}' for k in sorted(f) for v in [f[k]] if any(k.strip('.') == q or re.sub(r'\[\d\]$', '', k.strip('.')) == q for q in FIELDS)]
                found.append(' '.join(tell))
            out[f'{title}: {n}'] = sorted(set(found) if n == 'tnt' else found)
    s.cmd('function e:build')
    step(1)
    s.cmd('function e:go')
    done = 0
    for n in STEPS:
        step(n)
        done += n
        look(f'after {done}')
    s.cmd('save-all flush')
    time.sleep(1)
    out['blocks'] = blocks(folder, at)
    if FORCED: s.cmd('forceload add 96 -80 143 95')
    s.cmd('tp P0 60.5 -60 0.5')
    time.sleep(2)
    step(1)
    look('near, after 1')
    step(40)
    look('near, after 41')
    s.cmd('save-all flush')
    time.sleep(1)
    out['blocks near'] = blocks(folder, at)
    w.open = False
    s.stop()


def moved(c, z):
    """The command, its lane being around z."""
    w = c.split(' ')
    if w[0] == 'summon':
        w[5:] = [' '.join(w[5:])] if len(w) > 5 else ['{}']
        w[5] = '{Tags:[here]' + (',' if w[5] != '{}' else '') + w[5][1:]
    spots = {'fill': (3, 6), 'setblock': (3,), 'summon': (4,)}.get(w[0]) or ((5,) if w[0] == 'item' else ())
    for i in spots: w[i] = f'{float(w[i]) + z:g}'
    return ' '.join(w)


def short(v):
    v = re.sub(r'^(-?[\d.]+(?:E-?\d+)?)[dfbsL]$', r'\1', str(v))
    try: return f'{float(v) + 0:.4f}'.rstrip('0').rstrip('.')
    except ValueError: return v


def blocks(folder, at):
    """{lane: the blocks that are there and the work of the block entities}"""
    lanes = {n: [] for n in at}
    whose = {z + d: n for n, z in at.items() for d in range(-5, 6)}
    for key, read in ws.saved(folder).items():
        if not key.startswith('region '): continue
        c = read()
        num = lambda v: int(re.match(r'-?\d+', str(v))[0])
        cx, cz = num(c['xPos']), num(c['zPos'])
        if not 4 <= cx <= 9: continue
        for sec in c['sections']:
            if num(sec['Y']) != -4 or 'block_states' not in sec: continue
            for i, b in enumerate(sec['block_states'][1]):
                x, y, z = cx * 16 + i % 16, -64 + i // 256, cz * 16 + i // 16 % 16
                if y > -61 and not b.startswith('minecraft:air') and z in whose: lanes[whose[z]].append(f'{x} {y} {z - at[whose[z]]} {b.removeprefix("minecraft:")}')
        for e in c.get('block_entities') or ():
            n = whose.get(num(e['z']))
            if n: lanes[n].append(f'{e["x"]} {e["y"]} {num(e["z"]) - at[n]} ' + ' '.join(f'{k}={v}' for k, v in sorted(ws.leaves(e)) if v not in ('{}', []) and not k.endswith(('.x', '.y', '.z', '.keepPacked'))))
    return {n: sorted(v) for n, v in lanes.items()}


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    for when in ('blocks', 'blocks near'):
        for n in a[when]: a[f'{when}: {n}'], b[f'{when}: {n}'] = a[when][n], b[when][n]
        del a[when], b[when]
    odd = 0
    for k in a:
        va, vb = a[k], b.get(k, [])
        if SHOW: print(f'{k}: {len(va)}', *(f'    {l[:200]}' for l in va), sep='\n')
        if va == vb: continue
        odd += 1
        print(f'== {k}')
        for l in [l for l in va if l not in vb][:12]: print('  vanilla', l[:230])
        for l in [l for l in vb if l not in va][:12]: print('  flint  ', l[:230])
    print(f'{odd} of {len(a)} differ')


if __name__ == '__main__':
    main()
