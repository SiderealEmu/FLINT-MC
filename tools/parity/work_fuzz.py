#!/usr/bin/env python3
"""Blocks that people work with at random, on a vanilla server and on Flint: campfires, bells, hives,
lecterns, jukeboxes, bookshelves, shelves, pots, brushable sand, composters, cauldrons, cakes, candles,
chests and shulker boxes. Each is clicked with things that do something to it and things that do not, on
any face and spot, sneaking or not; hoppers and comparators stand beside it, arrows and blasts hit it,
water is poured over it, its ground is taken away.

  work_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

Works like power_fuzz.py (servers, CASES=seed/k, SHOW=1); ONLY=campfire plays one kind. Compared
after every step: what the block and the hopper under it say of themselves, what the player holds,
has eaten and wears, what lies around, and all the player beside them is told.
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
from sculk_fuzz import Does
from spawner_fuzz import fields

base.PLAYERS = LANES
base.STEPS = [1, 1, 2, 5, 1, 10, 20, 3, 40, 1, 7, 100, 30, 8, 60, 21]
base.HEARD = {'block', 'sound', 'sound_entity', 'level_event', 'block_event', 'block_update', 'section_blocks_update', 'level_particles', 'block_entity_data', 'update_mob_effect', 'entity_event', 'damage_event', 'set_health', 'open_screen', 'system_chat'}
WAYS = ['north', 'south', 'east', 'west']
BOOK = 'written_book[written_book_content={title:"a",author:"b",pages:["1","2","3"]}]'
FOOD = ['beef', 'potato', 'kelp', 'chicken', 'cooked_beef']
ANY = ['air', 'stone', 'stick', 'apple', 'water_bucket', 'bucket', 'glass_bottle', 'bone_meal', 'flint_and_steel', 'shears', 'iron_axe', 'iron_shovel', 'honeycomb', 'name_tag', 'white_dye', 'shield']
# What each kind is, and what one works it with.
KINDS = {
    'campfire': (lambda r: f'{r.choice(["campfire", "soul_campfire"])}[lit={r.choice(["true", "true", "false"])},waterlogged={r.choice(["false"] * 4 + ["true"])},facing={r.choice(WAYS)}]', FOOD * 2 + ['flint_and_steel', 'fire_charge', 'iron_shovel', 'water_bucket', 'splash_potion[potion_contents="water"]']),
    'bell': (lambda r: f'bell[attachment={r.choice(["floor", "single_wall", "double_wall", "ceiling"])},facing={r.choice(WAYS)}]', ['air', 'stick', 'bell']),
    'hive': (lambda r: f'{r.choice(["beehive", "bee_nest"])}[honey_level={r.choice([0, 4, 5, 5, 5])},facing={r.choice(WAYS)}]', ['shears', 'glass_bottle', 'glass_bottle', 'honeycomb']),
    'lectern': (lambda r: f'lectern[facing={r.choice(WAYS)}]', [BOOK, BOOK, 'writable_book', 'book', 'air', 'air']),
    'jukebox': (lambda r: 'jukebox', ['music_disc_cat', 'music_disc_13', 'music_disc_pigstep', 'air', 'air']),
    'bookshelf': (lambda r: f'chiseled_bookshelf[facing={r.choice(WAYS)}]', ['book', 'enchanted_book', BOOK, 'writable_book', 'air', 'air', 'air']),
    'shelf': (lambda r: f'{r.choice(["oak", "warped"])}_shelf[facing={r.choice(WAYS)},powered={r.choice(["false", "true"])}]', ['stick 5', 'iron_sword', 'air', 'air', 'stone 64', 'potion']),
    'pot': (lambda r: 'decorated_pot' + r.choice(['', '[facing=east]', '[cracked=true]', '[waterlogged=true]']), ['stick 3', 'stick 3', 'stone 64', 'iron_pickaxe', 'air']),
    'brushable': (lambda r: f'suspicious_{r.choice(["sand", "gravel"])}{{item:{{id:"minecraft:diamond",count:1}}}}', ['brush', 'brush', 'brush', 'air']),
    'composter': (lambda r: f'composter[level={r.choice([0, 6, 7, 7, 8, 8])}]', ['cake', 'pumpkin_pie', 'cake', 'air', 'bone_meal', 'stick']),
    'cauldron': (lambda r: r.choice(['cauldron', 'water_cauldron[level=1]', 'water_cauldron[level=2]', 'water_cauldron[level=3]', 'lava_cauldron', 'powder_snow_cauldron[level=3]', 'powder_snow_cauldron[level=1]']),
                 ['water_bucket', 'lava_bucket', 'powder_snow_bucket', 'bucket', 'glass_bottle', 'potion[potion_contents="water"]', 'potion[potion_contents="swiftness"]', 'leather_boots[dyed_color=255]', 'white_banner[banner_patterns=[{pattern:"minecraft:cross",color:"red"}]]', 'red_shulker_box', 'wolf_armor[dyed_color=255]']),
    'cake': (lambda r: r.choice([f'cake[bites={r.choice([0, 0, 3, 6])}]', f'candle_cake[lit={r.choice(["true", "false"])}]', 'red_candle_cake']), ['air', 'candle', 'red_candle', 'flint_and_steel', 'fire_charge', 'apple']),
    'candle': (lambda r: f'{r.choice(["candle", "red_candle"])}[candles={r.randint(1, 4)},lit={r.choice(["true", "false"])}]', ['air', 'candle', 'red_candle', 'flint_and_steel', 'fire_charge', 'water_bucket']),
    'chest': (lambda r: r.choice(['chest', 'trapped_chest', 'barrel', 'ender_chest', 'shulker_box[facing=up]', 'red_shulker_box[facing=north]', 'copper_chest', 'waxed_copper_chest', 'chest[waterlogged=true]']), ['air', 'stone', 'honeycomb', 'iron_axe']),
    'pot plant': (lambda r: r.choice(['flower_pot', 'potted_poppy', 'potted_cactus', 'potted_open_eyeblossom']), ['poppy', 'cactus', 'air', 'azalea', 'stick', 'open_eyeblossom']),
    'copper': (lambda r: r.choice(['copper_bulb', 'waxed_copper_bulb[lit=true]', 'exposed_copper_door', 'oxidized_copper_trapdoor', 'copper_golem_statue', 'waxed_weathered_copper_golem_statue[copper_golem_pose=sitting]', 'lightning_rod', 'exposed_copper_bars', 'weathered_copper_lantern']), ['honeycomb', 'iron_axe', 'iron_axe', 'air', 'comparator']),
    'lit': (lambda r: r.choice(['tnt', 'redstone_ore', 'deepslate_redstone_ore', 'fire', 'sweet_berry_bush[age=3]', 'cave_vines[berries=true]', 'pumpkin', 'vault', 'dragon_egg', 'note_block', 'daylight_detector', 'end_portal_frame']), ['flint_and_steel', 'fire_charge', 'shears', 'air', 'stick', 'ender_eye']),
}


def click(k, at, face, spot, sneak):
    def go(side):
        b = side.bots[k]
        if sneak: b.sneak(True)
        side.pump(0.1)
        b.dig_seq += 1
        b.send(66, vi(0) + pos_long(*at) + vi(face) + struct.pack('>fff', *spot) + b'\0\0' + vi(b.dig_seq))
        # (No screen stays open.)
        b.send(19, vi(b.window))
        if sneak: b.sneak(False)
        side.pump(0.1)
    return Does(f'click {face} {spot}{" sneaking" if sneak else ""}', go)


def case(seed, k):
    r = random.Random(f'work{seed}/{k}')
    x = 400 * k
    kind = os.environ.get('ONLY') or r.choice(list(KINDS))
    make, tools = KINDS[kind]
    at = (x, TOP, 0)
    here = f'{x} {TOP} 0'
    build = [f'fill {x - 5} {TOP - 2} -5 {x + 5} {TOP - 2} 5 stone', f'fill {x - 5} {TOP - 1} -5 {x + 5} {TOP - 1} 5 {r.choice(["stone", "stone", "hay_block", "oak_planks"])}']
    under = f'{x} {TOP - 1} 0'
    if r.random() < .4: build.append(f'setblock {under} {r.choice(["hopper", "hopper", "hay_block", "soul_sand", "glass", "note_block"])}')
    if r.random() < .15: build.append(f'setblock {x} {TOP + 1} 0 {r.choice(["stone", "glass", "iron_chain", "hopper", "water"])}')
    build.append(f'setblock {here} {make(r)}')
    sides = [(1, 0), (-1, 0), (0, 1), (0, -1)]
    r.shuffle(sides)
    if r.random() < .6:
        a, b = sides.pop()
        way = {(1, 0): 'west', (-1, 0): 'east', (0, 1): 'north', (0, -1): 'south'}[a, b]
        build.append(f'setblock {x + a} {TOP} {b} comparator[facing={way}]')
        build.append(f'setblock {x + 2 * a} {TOP} {2 * b} redstone_wire')
    if r.random() < .3:
        a, b = sides.pop()
        way = {(1, 0): 'west', (-1, 0): 'east', (0, 1): 'north', (0, -1): 'south'}[a, b]
        held = r.choice(['stick', 'bone_meal', 'cake', 'book', 'music_disc_cat', 'beef', 'glass_bottle'])
        build.append(f'setblock {x + a} {TOP} {b} hopper[facing={way}]{{Items:[{{Slot:0b,id:"minecraft:{held}",count:3}}]}}')
    where = r.choice([(x + 2.5, TOP, 2.5), (x - 1.5, TOP, 1.5), (x + .5, TOP, 3.5), (x + .5, TOP, -2.5)])

    def act():
        spot = tuple(r.choice([.02, .2, .4, .5, .6, .8, .98]) for _ in range(3))
        face = r.randrange(6)
        spot = tuple((face % 2) * 1.0 if i == {0: 1, 1: 0, 2: 2}.get({0: 0, 1: 0, 2: 2, 3: 2, 4: 1, 5: 1}[face]) else v for i, v in enumerate(spot))
        near = f'x={x},y={TOP},z=0,distance=..40'
        what = r.choice(tools if r.random() < .8 else ANY)
        item, n = (what.rsplit(' ', 1) + ['1'])[:2] if re.search(r' \d+$', what) else (what, r.choice(['1', '1', '3']))
        if '[' in item or item in ('air', 'cake', 'shears', 'brush', 'flint_and_steel', 'shield') or 'bucket' in item or 'iron_' in item or 'disc' in item or 'potion' in item or 'shulker' in item: n = '1'
        give = [f'item replace entity P{k} weapon.mainhand with {item} {n}'] if item != 'air' else [f'item replace entity P{k} weapon.mainhand with air']
        a, b = r.choice([(1, 0), (-1, 0), (0, 1), (0, -1)])
        return r.choice([lambda: give + [click(k, at, face, spot, r.random() < .15) for _ in range(r.choice([1, 1, 1, 2, 3]))]] * 14 + [
            lambda: [f'setblock {here} {make(r)}{r.choice(["", " destroy", " replace"])}'],
            lambda: [f'setblock {here} air destroy'],
            lambda: [f'setblock {under} {r.choice(["air", "hopper", "hay_block", "stone", "redstone_block"])}'],
            lambda: [f'setblock {x} {TOP + 1} 0 {r.choice(["air", "stone", "water", "redstone_block", "fire"])}'],
            lambda: [f'summon arrow {x + a * 2 + .5} {TOP + .5} {b * 2 + .5} {{Motion:[{-a}d,0d,{-b}d]{r.choice(["", ",Fire:100s"])}}}'],
            lambda: [f'summon arrow {x + .5} {TOP + 3} 0.5 {{Motion:[0d,-1d,0d]{r.choice(["", ",Fire:100s"])}}}'],
            lambda: [f'summon wind_charge {x + a * 2 + .5} {TOP + .5} {b * 2 + .5} {{Motion:[{-a}d,0d,{-b}d]}}'],
            lambda: [f'summon tnt {x + a * 3 + .5} {TOP} {b * 3 + .5} {{fuse:1,explosion_power:{r.choice([0, 1])}f}}'],
            lambda: [f'summon item {x + .5} {TOP + 1.2} 0.5 {{Item:{{id:"minecraft:{r.choice(["stick", "cake", "leather_boots"])}",count:1}},Motion:[0d,0d,0d],PickupDelay:32767}}'],
            lambda: [f'tp P{k} {x + .5} {TOP + 1} 0.5'],
            lambda: [f'tp P{k} {where[0]} {where[1]} {where[2]}'],
            lambda: [f'setblock {x + a} {TOP} {b} {r.choice(["piston", "sticky_piston"])}[facing={ {(1, 0): "west", (-1, 0): "east", (0, 1): "north", (0, -1): "south"}[a, b]}]', f'setblock {x + a} {TOP + 1} {b} redstone_block'],
            lambda: [f'gamemode {r.choice(["survival", "creative", "adventure"])} P{k}'],
        ])()
    events = {}
    for i in range(1, len(base.STEPS)):
        if r.random() < .75: events[i] = [e for _ in range(r.choice([1, 1, 2])) for e in act()]
    return {'kind': kind, 'x': x, 'build': build, 'at': where, 'events': events, 'mode': r.choice(['survival'] * 3 + ['creative'])}


class Side(spawner_fuzz.Side):
    def guests(self, cases):
        for k in cases:
            for s in (f'clear P{k}', f'attribute P{k} block_interaction_range base reset', f'attribute P{k} gravity base reset', f'effect give P{k} saturation 1 9'): self.cmd(s)
        # (What an earlier round left there may have come back with its place.)
        self.pump(0.3)
        self.cmd('kill @e[type=!player]')

    def unchanged(self, bot):
        super().unchanged(bot)
        # (How loud a splash is hangs on dice.)
        bot.log[:] = [e for e in bot.log if 'generic.splash' not in str(e[2])]
        # (What a block does twice in a tick is told once by vanilla.)
        once = set()
        bot.log[:] = [e for e in bot.log if e[1] != 'block_event' or e[2] not in once and not once.add(e[2])]

    def look(self, k, c):
        x = c['x']
        out = []
        for name, y in (('block', TOP), ('under', TOP - 1)):
            said = self.cmd(f'data get block {x} {y} 0')
            out += [f'{name} {f}' for f in fields(said.split('data: ', 1)[-1])] if 'data: ' in said else [f'{name} is plain']
        out += ['has ' + re.sub(r'.*entity data: ', '', self.cmd(f'data get entity P{k} {w}')) for w in ('Inventory', 'foodLevel', 'Health')]
        lying = {}
        for item in self.cmd(f'execute as @e[type=item,x={x},y={TOP},z=0,distance=..40] run data get entity @s Item').split('entity data: ')[1:]:
            n, kind = re.search(r'count: (\d+)', item), re.search(r'id: "([^"]+)"', item)
            lying[kind[1]] = lying.get(kind[1], 0) + int(n[1])
        return out + [f'lies {n} {i}' for i, n in sorted(lying.items())]


base.case, base.SIDE = case, Side

if __name__ == '__main__':
    base.main()
