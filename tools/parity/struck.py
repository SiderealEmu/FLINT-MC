#!/usr/bin/env python3
"""Every block, in every state, hit by everything that flies or falls, and every other kind of block put beside it: vanilla and
Flint side by side over RCON.

  struck.py VANILLA_RCON FLINT_RCON PASSWORD REPORTS VANILLA_DIR FLINT_DIR [shot,shot.. | shots | beside | ticked]

  A world that is played in twice wants AREA=200 the second time. STATES=48 (of a block with more states only so many, drawn by SEED)  ONLY=tnt,.. (blocks)  STEPS=30 (ticks)  COPIES=12  SHOW=1 (all of it)  LIGHT=1 (waits for vanilla's light)  WATCH=1 (an observer that switches a lamp stands beside each)  DICE=1 (what differs at first)  EACH=1 (plays all again)

Each state stands on a stone in a barrier box of its own, put there without any updates, and is hit from above and from the side,
or gets a neighbour, or random ticks, in a frozen game. Compared are the blocks, their data, waiting ticks and everything that lies about. What differs is played again
many times over on both servers: told is only what comes out clearly more often on one of them (the rest was dice).
Both servers: a superflat world that does not pause when empty; nobody needs to be online. A shot takes some 20 seconds.
"""
import collections
import json
import math
import os
import random
import re
import sys
import threading
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
import template_fuzz as T
import world_packs as W
from vanilla_run import Rcon

ENV = lambda k, d: int(os.environ.get(k, d))
STATES, STEPS, COPIES = ENV('STATES', 48), ENV('STEPS', 30), ENV('COPIES', 12)
WIDE, HIGH, LOW, LAYERS, ROWS = 8, 8, -56, 46, 8
A_CHUNK = LAYERS * 4
DOWN, SIDE = (0, 2.6, 0), (0, .5, -2.6)
SPLASH = 'Item:{id:"%s",count:1,components:{potion_contents:{potion:"%s"}}}'
# What comes flying: its kind, its data, whence it comes, which way it goes.
SHOTS = {
    'arrow': ('arrow', ''), 'burning arrow': ('arrow', 'Fire:200s'), 'spectral arrow': ('spectral_arrow', ''), 'trident': ('trident', ''), 'snowball': ('snowball', ''),
    'pearl': ('ender_pearl', ''), 'water': ('splash_potion', SPLASH % ('splash_potion', 'water')), 'harming': ('splash_potion', SPLASH % ('splash_potion', 'harming')),
    'lingering': ('lingering_potion', SPLASH % ('lingering_potion', 'water')), 'bottle': ('experience_bottle', ''), 'wind': ('wind_charge', ''), 'breeze wind': ('breeze_wind_charge', ''),
    'small fireball': ('small_fireball', ''), 'fireball': ('fireball', 'ExplosionPower:1b'), 'skull': ('wither_skull', ''), 'dragon fireball': ('dragon_fireball', ''), 'spit': ('llama_spit', ''),
    'rocket': ('firework_rocket', 'LifeTime:20'), 'item': ('item', 'Item:{id:"stick",count:1}'), 'orb': ('experience_orb', 'Value:3s'), 'burning item': ('item', 'Item:{id:"blaze_rod",count:1},Fire:200s'),
    'anvil': ('falling_block', 'BlockState:{id:"anvil"},Time:1'), 'sand': ('falling_block', 'BlockState:{id:"sand"},Time:1'), 'tnt': ('tnt', 'fuse:12s,explosion_power:1.0f'),
    'pig': ('pig', ''), 'zombie': ('zombie', 'IsBaby:0b,CanPickUpLoot:0b'), 'burning pig': ('pig', 'Fire:200s'), 'rabbit': ('rabbit', 'RabbitType:1'), 'blaze': ('blaze', ''), 'golem': ('iron_golem', ''),
    'stand': ('armor_stand', ''), 'cart': ('minecart', ''), 'boat': ('oak_boat', ''), 'lightning': ('lightning_bolt', ''), 'cloud': ('area_effect_cloud', 'Radius:2f,Duration:20'), 'crystal': ('end_crystal', ''),
}
# What is put beside it, one after another: where, and which block (`=`: the same again; the last word may be how).
BELOW, ABOVE, EAST, SOUTH = (0, -1, 0), (0, 1, 0), (1, 0, 0), (0, 0, 1)
BESIDE = {
    'nothing below': [(BELOW, 'air')], 'stone beside': [(EAST, 'stone')], 'stone above': [(ABOVE, 'stone')], 'stone beside and gone': [(EAST, 'stone'), (EAST, 'air')], 'stone above and gone': [(ABOVE, 'stone'), (ABOVE, 'air')],
    'dirt below': [(BELOW, 'dirt')], 'farmland below': [(BELOW, 'farmland')], 'sand below': [(BELOW, 'sand')], 'soul sand below': [(BELOW, 'soul_sand')], 'magma below': [(BELOW, 'magma_block')], 'ice below': [(BELOW, 'ice')],
    'water below': [(BELOW, 'water')], 'water beside': [(EAST, 'water')], 'water above': [(ABOVE, 'water')], 'lava beside': [(EAST, 'lava')], 'lava above': [(ABOVE, 'lava')], 'lava below': [(BELOW, 'lava')],
    'power beside': [(EAST, 'redstone_block')], 'power above': [(ABOVE, 'redstone_block')], 'power below': [(BELOW, 'redstone_block')], 'power beside and gone': [(EAST, 'redstone_block'), (EAST, 'air')],
    'fire above': [(ABOVE, 'fire')], 'fire beside': [(EAST, 'fire')], 'sand above': [(ABOVE, 'sand')], 'sponge beside': [(EAST, 'sponge')], 'ice beside': [(EAST, 'blue_ice')], 'snow above': [(ABOVE, 'snow')],
    'pushed': [((2, 0, 0), 'piston[facing=west]'), ((3, 0, 0), 'redstone_block')], 'pushed up': [(BELOW, 'piston[facing=up]'), ((1, -1, 0), 'redstone_block')],
    'pulled': [((2, 0, 0), 'sticky_piston[facing=west,extended=true] strict'), (EAST, 'piston_head[facing=west,type=sticky] strict'), ((3, 0, 0), 'stone')],
    'comparator beside': [((1, -1, 0), 'stone'), (EAST, 'comparator[facing=west]')], 'observer beside': [(EAST, 'observer[facing=west]'), (ABOVE, 'stone')], 'wire beside': [((1, -1, 0), 'stone'), (EAST, 'redstone_wire')],
    'hopper below': [(BELOW, 'hopper')], 'the same beside': [(EAST, '=')], 'the same behind': [(SOUTH, '=')], 'the same above': [(ABOVE, '=')], 'the same below': [(BELOW, '=')], 'the same again': [((0, 0, 0), 'air strict'), ((0, 0, 0), '=')],
    'fence beside': [(EAST, 'oak_fence')], 'wall beside': [(EAST, 'cobblestone_wall')], 'pane behind': [(SOUTH, 'glass_pane')], 'chain above': [(ABOVE, 'iron_chain')], 'broken': [((0, 0, 0), 'air destroy')],
}
# The same, and then random ticks, about one in every tick (much of it is dice: COPIES=40). Not 4096 for a section: vanilla would
# then draw the same columns in every section of the world, and all copies have the same luck.
TICKED = {f'ticked{where}': puts for where, puts in {
    '': [], ' on dirt': [(BELOW, 'dirt')], ' on grass': [(BELOW, 'grass_block')], ' on farmland': [(BELOW, 'farmland[moisture=7]')], ' on sand': [(BELOW, 'sand')], ' on soul sand': [(BELOW, 'soul_sand')],
    ' on nylium': [(BELOW, 'crimson_nylium')], ' on ice': [(BELOW, 'ice')], ' on clay': [(BELOW, 'clay')], ' beside water': [(BELOW, 'dirt'), (EAST, 'water')], ' beside lava': [(EAST, 'lava')],
    ' below stone': [(BELOW, 'dirt'), (ABOVE, 'stone')], ' below water': [(ABOVE, 'water')], ' beside the same': [(EAST, '=')], ' below lava': [(ABOVE, 'lava')], ' beside a lamp': [(EAST, 'glowstone')]}.items()}
BESIDE |= TICKED
# (These only fall.)
FALL = {'item', 'orb', 'burning item', 'anvil', 'sand', 'tnt', 'pig', 'zombie', 'burning pig', 'rabbit', 'blaze', 'golem', 'stand', 'cart', 'boat', 'lightning', 'cloud', 'crystal'}


def states_of(reports):
    rng, only, out = random.Random(ENV('SEED', 1)), os.environ.get('ONLY'), []
    for name, b in json.load(open(f'{reports}/blocks.json')).items():
        if name.endswith((':air', '_air')) or only and name.removeprefix('minecraft:') not in only.split(','):
            continue
        all_ = [','.join(f'{k}={v}' for k, v in s.get('properties', {}).items()) for s in b['states']]
        out += [f'{name}[{s}]' if s else name for s in (all_ if len(all_) <= STATES else sorted(rng.sample(all_, STATES)))]
    return out


def corner(i, area):
    """The corner of the i-th box: its floor and two walls."""
    chunk, i = divmod(i, A_CHUNK)
    layer, i = divmod(i, 4)
    return chunk // ROWS * 16 + i % 2 * WIDE, LOW + layer * HIGH, (area * (ROWS + 1) + chunk % ROWS) * 16 + i // 2 * WIDE


class Play:
    def __init__(self, ports, password, dirs):
        self.con, self.dirs, self.area = [Rcon(int(p), password) for p in ports], dirs, ENV('AREA', 1)

    def both(self, *commands, wait=None):
        def run(con):
            for c in commands:
                answer = con.cmd(c)
                if answer.startswith(('Unknown', 'Incorrect', 'Expected', 'Too many')): print('!!', c[:120], answer[:200])
            end = time.time() + 120
            while wait and not wait(con):
                if time.time() > end: raise SystemExit(f'waited in vain after {commands[-1][:80]}')
                time.sleep(.1)
        threads = [threading.Thread(target=run, args=(c,)) for c in self.con]
        for t in threads: t.start()
        for t in threads: t.join()

    def age(self, con):
        return int(re.search(r'\d+', con.cmd('time query gametime'))[0])

    def step(self, n):
        ends = {c: self.age(c) + n for c in self.con}
        self.both(f'tick step {n}', wait=lambda c: self.age(c) >= ends[c])

    def bring(self, files):
        """New functions for both."""
        for d in self.dirs:
            with zipfile.ZipFile(f'{d}/world/datapacks/struck.zip', 'w', zipfile.ZIP_DEFLATED) as z:
                z.writestr('pack.mcmeta', json.dumps({'pack': {'description': 'struck', 'min_format': [100, 0], 'max_format': [200, 0]}}))
                for k, v in files.items(): z.writestr(f'data/struck/function/{k}.mcfunction', '\n'.join(v))
        self.both('reload', 'datapack enable "file/struck.zip"')

    def files_for(self, states):
        """How a row of states is put up and shot at, from the corner of its area."""
        at = [corner(i, 0) for i in range(len(states))]
        return {'set': [l for (x, y, z), s in zip(at, states) for l in (f'setblock ~{x + 4} ~{y + 1} ~{z + 4} stone strict', f'setblock ~{x + 4} ~{y + 2} ~{z + 4} {s} strict')],
                'shoot': [f'$summon $(kind) ~{x + 4.5} ~{y + 2} ~{z + 4.5} {{$(data)}}' for x, y, z in at],
                'beside': [f'$setblock ~{x + 4} ~{y + 2} ~{z + 4} $(block)' for x, y, z in at], 'same': [f'setblock ~{x + 4} ~{y + 2} ~{z + 4} {s}' for (x, y, z), s in zip(at, states)]}

    def shoot(self, name, states, shot, way):
        """What becomes of all of them: for each what is there and what lies there."""
        area, self.area = self.area, self.area + 1
        chunks = [(c // ROWS, area * (ROWS + 1) + c % ROWS) for c in range(math.ceil(len(states) / A_CHUNK))]
        x1, z0 = chunks[-1][0] * 16 + 15, area * (ROWS + 1) * 16
        z1 = z0 + ROWS * 16 - 1
        columns = [(x, min(x + 255, x1)) for x in range(0, x1, 256)]
        self.both(*(f'forceload add {a} {z0} {b} {z1}' for a, b in columns), wait=lambda c: all('passed' in c.cmd(f'execute if loaded {x * 16} 0 {z * 16}') for x, z in chunks))
        top = LOW + LAYERS * HIGH
        self.both(*(f'fill 0 {y} {z0} {x1} {y} {z1} barrier strict' for y in range(LOW, top + 1, HIGH)), *(f'fill {x} {LOW} {z0} {x} {top} {z1} barrier strict' for x in range(0, x1 + 1, WIDE)),
                  *(f'fill 0 {LOW} {z} {x1} {top} {z} barrier strict' for z in range(z0, z1 + 1, WIDE)))
        self.both(f'execute positioned 0.0 0.0 {z0}.0 run function struck:{name}_set')
        # (Who watches: an observer that switches a lamp.)
        for dx, block in ((-1, 'observer[facing=east]'), (-2, 'waxed_copper_bulb')) if os.environ.get('WATCH') else ():
            self.both(f'execute positioned {dx}.0 0.0 {z0}.0 run function struck:{name}_beside ' + json.dumps({'block': block + ' strict'}))
        for (dx, dy, dz), block in BESIDE.get(shot, []):
            self.both(f'execute positioned {dx}.0 {dy}.0 {z0 + dz}.0 run function struck:{name}_' + ('same' if block == '=' else 'beside ' + json.dumps({'block': block})))
        kind, data = SHOTS.get(shot, ('', ''))
        dx, dy, dz = way
        motion = '' if shot in FALL else f'Motion:[0.0,{-1.0 if way is DOWN else 0.1},{0.0 if way is DOWN else 1.0}]'
        about = ','.join(v for v in (data, motion) if v)
        if kind: self.both(f'execute positioned {dx:.1f} {dy:.1f} {z0 + dz:.1f} run function struck:{name}_shoot {json.dumps({"kind": kind, "data": about})}')
        # (Vanilla works out light beside the ticks, which are fast here.)
        if shot in TICKED or os.environ.get('LIGHT'): time.sleep(2 + len(states) / 2000)
        if shot in TICKED: self.both('gamerule random_tick_speed 4099')
        self.step(STEPS)
        self.both('gamerule random_tick_speed 0', *(f'setblock {x * 16} {top} {z * 16} stone strict' for x, z in chunks), 'save-all flush')
        time.sleep(1)
        out = []
        for d in self.dirs:
            boxes, cache, things = [{} for _ in states], {}, {}
            place = {}
            for i in range(len(states)):
                place[corner(i, area)] = i
            def box(x, y, z):
                x, y, z = math.floor(x), math.floor(y), math.floor(z)
                at = x // WIDE * WIDE, (y - LOW) // HIGH * HIGH + LOW, z // WIDE * WIDE
                return place.get(at), (x - at[0], y - at[1], z - at[2])
            region = W.region_dir(d, 'minecraft:overworld')
            for at in chunks:
                for (what, x, y, z, *more), v in ((k, v) for k, v in T.look(d, at, cache, False).items() if k[0] != 'biome' and v != 'barrier'):
                    i, rel = box(x, y, z)
                    # (What a new one of these says goes to the disk in vanilla only.)
                    new = what == 'data' and json.loads(v).get('id', '').removeprefix('minecraft:') in ('jigsaw', 'structure_block', 'test_block', 'test_instance_block', 'mob_spawner')
                    if what == 'block_ticks' and more == ['minecraft:fire']: v = 'some time'  # (A fire's next turn and age are drawn.)
                    if what == 'block' and v.startswith('fire['): v = re.sub(r'age=\d+', 'age=any', v)
                    if i is not None and not new: boxes[i][(what, *rel, *more)] = v
                for e in (W.chunk(region[:-len('region')] + 'entities', *at, cache) or {}).get('Entities', []):
                    i, _ = box(*e['Pos'])
                    if i is None: continue
                    item = e.get('Item', {})
                    says = {k: e[k] for k in ('inGround', 'Health', 'fuse', 'inBlockState', 'BlockState', 'DeathTime') if k in e} | {'burns': e.get('Fire', 0) > 0}
                    n = things.setdefault(i, collections.Counter())
                    n['orb' if 'orb' in e['id'] else f'{e["id"]} {item.get("id", "")} {json.dumps(says, sort_keys=True, default=str)}'] += item.get('count', 1)
            for i, n in things.items():
                boxes[i][('things',)] = ', '.join(f'{k} x{c}' if k != 'orb' else k for k, c in sorted(n.items()))
            out.append(boxes)
        # (Who is killed goes on dying for a second, and while they are there vanilla asks each of them about every block that changes.)
        self.both('gamerule mob_drops false', 'kill @e[type=!player]')
        self.step(40)
        self.both('kill @e[type=!player]', 'gamerule mob_drops true', *(f'forceload remove {a} {z0} {b} {z1}' for a, b in columns))
        return out


def told(a, b):
    """What two boxes do not have in common."""
    return '; '.join(f'{" ".join(map(str, k))}: {str(a.get(k))[:150]} | {str(b.get(k))[:150]}' for k in sorted(set(a) | set(b), key=str) if a.get(k) != b.get(k))


def main():
    ports, password, reports, dirs = sys.argv[1:3], sys.argv[3], sys.argv[4], sys.argv[5:7]
    states, p = states_of(reports), Play(ports, password, dirs)
    name = lambda s: s.split('[')[0].removeprefix('minecraft:')
    p.both('tick freeze', 'tick rate 100', 'gamerule advance_time false', 'gamerule advance_weather false', 'time set midnight', *(f'gamerule {r}' for r in ('random_tick_speed 0', 'spawn_mobs false', 'mob_griefing true', 'max_block_modifications 10000000', 'max_command_sequence_length 1000000')))
    # (Some things happen once a second or so by the age of the world.)
    ages = [p.age(c) for c in p.con]
    if late := (ages[1] - ages[0]) % 120: p.con[0].cmd(f'tick step {late}')
    while p.age(p.con[0]) < ages[0] + late: time.sleep(.1)
    one = p.files_for(states)
    p.bring({f'all_{k}': v for k, v in one.items()})
    bad = {}
    asked = sys.argv[7] if len(sys.argv) > 7 else 'shots'
    for shot in {'shots': SHOTS, 'beside': [k for k in BESIDE if k not in TICKED], 'ticked': TICKED}.get(asked) or asked.split(','):
        for way in (DOWN,) if shot in FALL or shot in BESIDE else (DOWN, SIDE):
            start, (v, f) = time.time(), p.shoot('all', states, shot, way)
            again = [i for i in range(len(states)) if v[i] != f[i] or os.environ.get('EACH')]
            kinds = collections.Counter(name(states[i]) for i in again)
            put = [W.LIST[W.gid({'Name': s.split('[')[0], 'Properties': dict(e.split('=') for e in s[:-1].split('[')[1].split(',')) if '[' in s else {}})] for s in states]
            did = sum(b.get(('block', 4, 2, 4)) != s for b, s in zip(v, put))
            if os.environ.get('SHOW'): print(*(f'   {s}: {b}'[:400] for s, b in zip(put, v)), sep='\n')
            print(f'{shot}{" from the side" if way is SIDE else ""}: {len(states)} states, {did} changed, {len(again)} differ at first, {time.time() - start:.0f} s:', ', '.join(f'{k} {n}' for k, n in kinds.most_common(12)), flush=True)
            if os.environ.get('DICE'): print(*(f'   {states[i]}: {told(v[i], f[i])}'[:600] for i in again[::max(1, len(again) // 12)]), sep='\n')
            # (A few of a block say enough.)
            some = collections.defaultdict(list)
            for i in again: some[name(states[i])].append(i)
            if again: bad[shot, way] = [i for l in some.values() for i in l[:4 if len(some) < 99 else 1]]
    files, rows = {}, []
    # (Not too many at a time: vanilla puts what goes beyond 65,536 scheduled ticks off, and its light comes later.)
    for k, l in bad.items():
        for part in range(0, len(l), 4000 // COPIES):
            rows.append((k, [states[i] for i in l[part:part + 4000 // COPIES] for _ in range(COPIES)]))
            files.update({f'again{len(rows) - 1}_{what}': v for what, v in p.files_for(rows[-1][1]).items()})
    if files: p.bring(files)
    wrong = 0
    for n, ((shot, way), row) in enumerate(rows):
        v, f = p.shoot(f'again{n}', row, shot, way)
        for i in range(0, len(row), COPIES):
            key = lambda b: json.dumps(sorted((str(k), x) for k, x in b.items()))
            counts = [collections.Counter(map(key, s[i:i + COPIES])) for s in (v, f)]
            # Told what is there at every place, each by itself: how often on either side.
            places = {k for s in (v, f) for b in s[i:i + COPIES] for k in b}
            tells = []
            for k in sorted(places, key=str):
                a, b = (collections.Counter(str(x.get(k)) for x in s[i:i + COPIES]) for s in (v, f))
                if any(abs(a[x] - b[x]) > min(COPIES * .55, 3.6 * (COPIES / 2) ** .5) for x in set(a) | set(b)):
                    tells.append(f'     {" ".join(map(str, k))}: ' + ' | '.join(', '.join(f'{n}x {x[:160]}' for x, n in c.most_common(2)) for c in (a, b)))
            if tells:
                wrong += 1
                print(f'## {shot}{" from the side" if way is SIDE else ""} at {row[i]}', *tells[:6], sep='\n', flush=True)
    print(f'{len(states)} states, {wrong} differ')


if __name__ == '__main__':
    main()
