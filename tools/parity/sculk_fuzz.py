#!/usr/bin/env python3
"""Sculk sensors, calibrated sensors, shriekers and catalysts at random, on a vanilla server and on
Flint: noises of many kinds near them and at the edge of their hearing, several at once, wool in the
way, amethyst that hums along, comparators and lamps beside them, blocks that come and go meanwhile.

  sculk_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

Works like power_fuzz.py (servers, CASES=seed/k, SHOW=1). Compared after every step: what every block
that listens says of itself (what it heard, what is on its way), and all the player beside them is told.
"""
import os
import random
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import power_fuzz as base
import spawner_fuzz
from javabot import pos_long, vi
from power_fuzz import LANES, TOP

base.PLAYERS = LANES
base.STEPS = [1, 1, 2, 3, 5, 1, 8, 10, 4, 20, 12, 30, 1, 2, 40, 25]
base.HEARD = {'block', 'sound', 'sound_entity', 'level_event', 'block_event', 'block_update', 'section_blocks_update', 'level_particles', 'block_entity_data', 'update_mob_effect', 'entity_event'}
MOBS = ['pig', 'cow', 'zombie', 'spider', 'armor_stand', 'iron_golem', 'bat', 'warden']
# What makes a noise when power comes to it.
MOVED = ['piston[facing=up]', 'sticky_piston[facing=up]', 'dispenser', 'dropper{Items:[{Slot:0b,id:"minecraft:stick"}]}', 'note_block', 'bell', 'iron_trapdoor', 'oak_fence_gate', 'oak_trapdoor[waterlogged=true]', 'copper_bulb', 'crafter', 'redstone_lamp', 'iron_door']
# What a hand can work.
CLICKED = ['lever[face=floor]', 'stone_button[face=floor]', 'oak_door', 'oak_trapdoor', 'note_block', 'barrel', 'chest', 'cake', 'repeater', 'daylight_detector', 'campfire', 'flower_pot', 'composter', 'jukebox', 'oak_fence_gate', 'candle[lit=true]', 'bell', 'comparator', 'respawn_anchor', 'white_bed']
HELD = ['air', 'stone', 'flint_and_steel', 'bone_meal', 'water_bucket', 'shears', 'apple', 'poppy', 'stick', 'snowball', 'shield', 'iron_chestplate', 'goat_horn', 'music_disc_cat', 'oak_boat', 'armor_stand', 'honeycomb', 'iron_axe', 'iron_shovel', 'white_wool', 'oak_sign']


class Does:
    def __init__(self, name, go): self.name, self.go = name, go

    def __call__(self, side): self.go(side)

    def __repr__(self): return f'<{self.name}>'


def hand(k, at, face, sneak=False):
    """A click on a block, sneaking or not."""
    def go(side):
        b = side.bots[k]
        if sneak: b.sneak(True)
        side.pump(0.1)
        b.dig_seq += 1
        b.send(66, vi(0) + pos_long(*at) + vi(face) + struct.pack('>fff', .5, .5, .5) + b'\0\0' + vi(b.dig_seq))
        b.send(13)
        # (No screen stays open.)
        b.send(19, vi(b.window))
        if sneak: b.sneak(False)
        side.pump(0.1)
    return Does(f'click {at} {face}{" sneaking" if sneak else ""}', go)


def air(k):
    def go(side):
        side.pump(0.1)
        side.bots[k].use_item(0.0, 60.0)
        side.pump(0.1)
    return Does('use', go)


def walk(k, way, sneak=False):
    def go(side):
        b = side.bots[k]
        side.pump(0.1)
        if sneak: b.sneak(True)
        x, y, z = b.pos
        for dx, dy, dz in way:
            x, y, z = x + dx, y + dy, z + dz
            b.move(x, y, z, y <= TOP)
        side.pump(0.1)
        if sneak: b.sneak(False)
    return Does(f'walk {way}{" sneaking" if sneak else ""}', go)


def case(seed, k):
    r = random.Random(f'sculk{seed}/{k}')
    x = 400 * k
    ears, taken = [], {(0, 6), (0, 7), (0, 8)}
    build = [f'fill {x - 9} {TOP - 1} -9 {x + 9} {TOP - 1} 9 {r.choice(["glass", "stone", "oak_planks", "white_wool"])}']

    def free(far=6):
        while True:
            at = r.randint(-far, far), r.randint(-far, far)
            if at not in taken: break
        taken.add(at)
        return x + at[0], at[1]
    for _ in range(r.choice([1, 1, 2, 3, 4])):
        kind = r.choice(['sculk_sensor', 'sculk_sensor', 'calibrated_sculk_sensor', 'sculk_shrieker', 'sculk_catalyst'])
        a, b = free(4)
        ears.append((a, TOP, b))
        state = {'sculk_sensor': r.choice(['', '', '[waterlogged=true]']), 'calibrated_sculk_sensor': f'[facing={r.choice(["north", "south", "east", "west"])}]', 'sculk_shrieker': r.choice(['', '', '[can_summon=true]', '[waterlogged=true]'])}.get(kind, '')
        build.append(f'setblock {a} {TOP} {b} {kind}{state}')
        if kind == 'calibrated_sculk_sensor':
            for n in r.sample([(1, 0), (-1, 0), (0, 1), (0, -1)], r.choice([0, 1, 4])):
                taken.add((a - x + n[0], b + n[1]))
                build.append(f'setblock {a + n[0]} {TOP} {b + n[1]} {r.choice(["redstone_block", f"redstone_wire[power={r.randrange(16)}]", f"target[power={r.randrange(16)}]", "redstone_torch"])} strict')
        for n in r.sample([(1, 0), (-1, 0), (0, 1), (0, -1)], r.choice([0, 1, 2])):
            if (a - x + n[0], b + n[1]) in taken: continue
            taken.add((a - x + n[0], b + n[1]))
            build.append(f'setblock {a + n[0]} {TOP} {b + n[1]} ' + r.choice(['amethyst_block', 'amethyst_block', 'redstone_lamp', 'white_wool', f'comparator[facing={r.choice(["north", "south", "east", "west"])}]', 'stone', 'redstone_wire', 'sculk_shrieker', 'sculk_sensor']))
    for _ in range(r.choice([0, 0, 2, 6])):
        a, b = free()
        build.append(f'setblock {a} {TOP} {b} {r.choice(["white_wool", "red_wool", "stone", "white_carpet"])}')
    moved, clicked = [], []
    for _ in range(3):
        a, b = free()
        moved.append((a, b))
        build.append(f'setblock {a} {TOP} {b} {r.choice(MOVED)}')
        a, b = free()
        clicked.append((a, TOP, b))
        build.append(f'setblock {a} {TOP} {b} {r.choice(CLICKED)}')

    def noise():
        # Somewhere within reach or just out of it.
        far = r.choice([3, 6, 7, 8, 9, 15, 16, 17])
        a, b = r.choice([(1, 0), (-1, 0), (0, 1), (.7, .7), (-.7, .7)])
        at = f'{x + round(a * far, 1) + .5} {TOP + r.choice([0, 0, 1, 4])} {round(b * far, 1) + .5}'
        near = f'x={x},y={TOP},z=0,distance=..40'
        tame = 'NoAI:1b,Silent:1b,PersistenceRequired:1b'
        p = r.choice(moved)
        step = lambda: tuple(round(r.uniform(-1, 1), 2) if i != 1 else 0 for i in range(3))
        return r.choice([
            lambda: [f'summon {r.choice(MOBS)} {at} {{{tame}}}'],
            lambda: [f'summon pig {at} {{{tame}}}', f'damage @e[type=pig,{near},limit=1,sort=nearest] {r.choice([1, 100])} {r.choice(["generic", "fall", "cactus", "player_attack"])}'],
            lambda: [f'summon cow {at} {{{tame},NoGravity:1b}}', f'kill @e[type=cow,{near},limit=1,sort=nearest]'],
            lambda: [f'summon arrow {at} {{Motion:[0d,-1d,0d]}}'],
            lambda: [f'summon snowball {at} {{Motion:[0d,-1d,0d]}}'],
            lambda: [f'summon tnt {at} {{fuse:{r.choice([1, 3])},explosion_power:0f}}'],
            lambda: [f'summon firework_rocket {at} {{LifeTime:{r.choice([1, 5])}}}'],
            lambda: [f'summon falling_block {at} {{BlockState:"minecraft:{r.choice(["sand", "anvil", "white_wool"])}",Time:1}}'],
            lambda: [f'summon item {at} {{Item:{{id:"minecraft:{r.choice(["stone", "white_wool"])}",count:1}},Motion:[0.1d,0.2d,0d]}}'],
            lambda: [f'summon experience_orb {at}'],
            lambda: [f'summon oak_boat {at}', f'ride P{k} mount @e[type=oak_boat,{near},limit=1,sort=nearest]'],
            lambda: [f'ride P{k} dismount'],
            lambda: [f'setblock {p[0]} {TOP + r.choice([-1, 1])} {p[1]} redstone_block'],
            lambda: [f'setblock {p[0]} {TOP + r.choice([-1, 1])} {p[1]} glass'],
            lambda: ['setblock {} {} {} {} destroy'.format(*r.choice(clicked + ears + [(p[0], TOP, p[1])]), r.choice(['air', 'stone', 'sculk_sensor']))],
            lambda: ['setblock {} {} {} {}'.format(*r.choice(ears), r.choice(['air', 'sculk_sensor', 'sculk_shrieker', 'sculk_catalyst', 'sculk_sensor[sculk_sensor_phase=active,power=5]', 'sculk_shrieker[shrieking=true]']))],
            lambda: [f'item replace entity P{k} armor.{r.choice(["head", "chest", "feet"])} with {r.choice(["iron_helmet", "elytra", "air", "carved_pumpkin"])}'],
            lambda: [f'damage P{k} 1 {r.choice(["generic", "magic"])}'],
            lambda: [f'gamemode {r.choice(["survival", "creative", "spectator"])} P{k}'],
            lambda: [walk(k, [step() for _ in range(r.choice([1, 2, 4]))], r.random() < .3)] * 2,
            lambda: [walk(k, [(0, .6, 0), (0, .4, 0), (.3, -.4, 0), (0, -.6, 0)])],
            lambda: [f'item replace entity P{k} weapon.mainhand with {r.choice(HELD)}', hand(k, r.choice(clicked), r.randrange(6), r.random() < .2)],
            lambda: [f'item replace entity P{k} weapon.mainhand with {r.choice(HELD)}', hand(k, (x + r.randint(-6, 6), TOP - 1, r.randint(-6, 6)), 1, r.random() < .2)],
            lambda: [f'item replace entity P{k} weapon.mainhand with {r.choice(HELD)}', air(k)],
        ])()
    events = {}
    for i in range(1, len(base.STEPS)):
        if r.random() < .7: events[i] = [e for _ in range(r.choice([1, 1, 1, 2, 3])) for e in noise()]
        # (A block set twice in a tick is told twice by Flint, which answers every command at once.)
        put = {' '.join(str(e).split(' ')[1:4]): e for e in events.get(i, []) if str(e).startswith('setblock')}
        events[i] = [e for e in events.get(i, []) if not str(e).startswith('setblock') or put[' '.join(e.split(' ')[1:4])] is e]
    return {'kind': 'sculk', 'x': x, 'build': build, 'at': (x + .5, TOP, 6.5), 'events': events, 'mode': r.choice(['survival'] * 3 + ['creative']), 'ears': ears}


class Side(spawner_fuzz.Side):
    def guests(self, cases):
        for k, c in cases.items():
            self.cmd(f'fill {c["x"] - 18} -60 -18 {c["x"] + 18} {TOP + 9} 18 air strict')
            for s in (f'attribute P{k} block_interaction_range base reset', f'item replace entity P{k} weapon.mainhand with air', *(f'item replace entity P{k} armor.{a} with air' for a in ('head', 'chest', 'feet'))): self.cmd(s)

    def __init__(self, *a):
        super().__init__(*a)
        for s in ('gamerule mob_drops false', 'gamerule block_drops false', 'gamerule spawn_wardens false', 'time set 18000'): self.cmd(s)

    def look(self, k, c):
        out = []
        for i, (x, y, z) in enumerate(c['ears']):
            said = self.cmd(f'data get block {x} {y} {z}').split('data: ', 1)[-1]
            out.append(f'ear {i} ' + re.sub(r'\[I; [-\d, ]+\]', 'someone', said))
        at = re.findall(r'(-?[\d.]+)d', self.cmd(f'data get entity P{k} Pos'))
        return out + [f'stands at {[round(float(v), 1) for v in at]}', 'rides ' + ' '.join(re.findall(r'id: "(\S+)"', self.cmd(f'data get entity P{k} RootVehicle.Entity')))]


base.case, base.SIDE = case, Side

if __name__ == '__main__':
    base.main()
