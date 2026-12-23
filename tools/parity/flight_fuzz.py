#!/usr/bin/env python3
"""Things that fly at random, on a vanilla server and on Flint: arrows, tridents, potions, pearls, wind
charges, fireballs, fireworks, items and orbs sent into any blocks in any state, and at frames, stands, boats,
animals and the player who watches; what is stuck in a block is freed when the block goes.

  flight_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

Works like power_fuzz.py (servers, CASES=seed/k, SHOW=1); ONLY=trident sends one kind. Everything is
summoned with its speed, so that no dice are thrown. Compared after every step: all that flies, lies or lives
there with its data, and all the player is told.
"""
import json
import os
import random
import re
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import power_fuzz as base
import work_fuzz
from hashlib import md5
from power_fuzz import TOP
from spawner_fuzz import fields

base.STEPS = [1, 1, 1, 1, 2, 1, 3, 1, 5, 2, 10, 1, 20, 40, 3, 60]
base_same = base.same
WAYS = ['north', 'south', 'east', 'west']


def potion(kind, r):
    p = r.choice(['water', 'harming', 'healing', 'poison', 'long_swiftness', 'slowness', 'turtle_master', 'weakness', 'awkward', 'infested', 'oozing', 'wind_charged', 'weaving'])
    return f'Item:{{id:"minecraft:{kind}",count:1,components:{{potion_contents:{{potion:"minecraft:{p}"}}}}}}'


def weapon(kind, r, may):
    some = {e: n for e, n in may.items() if r.random() < .35}
    return f'{{id:"minecraft:{kind}",count:1,components:{{enchantments:{{{",".join(f"{e}:{n}" for e, n in some.items())}}}}}}}'


def arrow(r):
    out = [f'pickup:{r.choice([0, 1, 1, 2])}b', f'crit:{r.randrange(2)}b', 'damage:2d']
    if r.random() < .3: out.append('Fire:100s')
    if r.random() < .2: out.append(f'PierceLevel:{r.randint(1, 3)}b')
    if r.random() < .3: out.append('weapon:' + weapon('bow', r, {'power': 3, 'punch': 2, 'flame': 1}))
    if r.random() < .3: out.append('item:{id:"minecraft:tipped_arrow",count:1,components:{potion_contents:{potion:"minecraft:%s"}}}' % r.choice(['poison', 'harming', 'healing', 'slowness']))
    return ','.join(out)


FLY = {
    'arrow': arrow,
    'spectral_arrow': lambda r: 'pickup:1b,damage:2d',
    'trident': lambda r: 'pickup:1b,item:' + weapon('trident', r, {'loyalty': 3, 'impaling': 5, 'channeling': 1}),
    'snowball': lambda r: '',
    'ender_pearl': lambda r: '',
    'splash_potion': lambda r: potion('splash_potion', r),
    'lingering_potion': lambda r: potion('lingering_potion', r),
    'wind_charge': lambda r: '',
    'breeze_wind_charge': lambda r: '',
    'small_fireball': lambda r: '',
    'dragon_fireball': lambda r: '',
    'wither_skull': lambda r: f'dangerous:{r.randrange(2)}b',
    'llama_spit': lambda r: '',
    'firework_rocket': lambda r: f'LifeTime:{r.choice([2, 10, 30])},ShotAtAngle:{r.randrange(2)}b,FireworksItem:{{id:"minecraft:firework_rocket",count:1,components:{{fireworks:{{flight_duration:1b{r.choice(["", ",explosions:[{shape:star,colors:[I;255]}]"])}}}}}}}',
    'item': lambda r: f'Item:{{id:"minecraft:{r.choice(["stick", "netherite_ingot", "stone", "tnt"])}",count:{r.choice([1, 5])}}},PickupDelay:{r.choice([0, 10, 32767])}s',
    'experience_orb': lambda r: f'Value:{r.choice([1, 7])}s',
    'tnt': lambda r: f'fuse:{r.choice([3, 20])}s,explosion_power:0f',
    'falling_block': lambda r: f'BlockState:{{Name:"minecraft:{r.choice(["sand", "anvil", "white_concrete_powder", "dragon_egg", "stone"])}"}},Time:1',
}
# (No such block stands in a flat world's way for good, or it leads elsewhere.)
NOT = {'end_portal', 'end_gateway', 'nether_portal', 'moving_piston', 'command_block', 'chain_command_block', 'repeating_command_block', 'spawner', 'trial_spawner', 'vault', 'conduit', 'beacon', 'fire', 'soul_fire'}
LIKED = ['target', 'oak_button[face=wall,facing=east]', 'stone_button[face=floor]', 'oak_pressure_plate', 'stone_pressure_plate', 'light_weighted_pressure_plate', 'tripwire[attached=true]', 'bell[attachment=floor]', 'chorus_flower', 'decorated_pot', 'pointed_dripstone',
         'campfire[lit=false]', 'tnt', 'candle[lit=false]', 'powder_snow', 'honey_block', 'cobweb', 'bubble_column', 'water', 'lava', 'slime_block', 'scaffolding', 'amethyst_block', 'big_dripleaf', 'sculk_sensor', 'cactus', 'sweet_berry_bush[age=3]', 'white_bed', 'end_rod', 'lightning_rod',
         'sulfur_spike', 'oak_leaves[persistent=true]', 'hopper', 'composter[level=3]', 'cauldron', 'water_cauldron[level=2]', 'iron_bars', 'glass_pane', 'oak_fence', 'cobblestone_wall', 'note_block', 'magma_block', 'moss_carpet', 'snow[layers=4]', 'ladder', 'vine[east=true]', 'oak_door', 'oak_trapdoor[open=true]', 'lever[face=floor]', 'crafter']
BEINGS = ['cow', 'zombie', 'enderman', 'armor_stand', 'oak_boat', 'minecart', 'item_frame', 'painting', 'end_crystal', 'interaction', 'chest_minecart', 'slime', 'blaze', 'turtle', 'snow_golem', 'creeper', 'skeleton', 'horse', 'villager', 'shulker', 'warden', 'wither_skeleton', 'iron_golem', 'leash_knot']
BLOCKS = []


def any_block(r):
    if r.random() < .5: return r.choice(LIKED)
    if not BLOCKS:
        for name, b in json.load(open(f'{sys.argv[4]}/blocks.json')).items():
            if name.split(':')[1] not in NOT: BLOCKS.append((name.split(':')[1], b.get('properties', {})))
    name, props = r.choice(BLOCKS)
    return name + ('[' + ','.join(f'{p}={r.choice(v)}' for p, v in props.items()) + ']' if props else '')


def owner(k):
    h = bytearray(md5(f'OfflinePlayer:P{k}'.encode()).digest())
    h[6], h[8] = h[6] & 15 | 48, h[8] & 63 | 128
    n = [int.from_bytes(h[i:i + 4], 'big', signed=True) for i in range(0, 16, 4)]
    return 'Owner:[I;' + ','.join(map(str, n)) + ']'


def case(seed, k):
    r = random.Random(f'flight{seed}/{k}')
    x = 400 * k
    kind = os.environ.get('ONLY') or r.choice(list(FLY))
    build = [f'fill {x - 5} {TOP - 2} -5 {x + 5} {TOP - 2} 5 stone', f'fill {x - 5} {TOP - 1} -5 {x + 5} {TOP - 1} 5 {r.choice(["stone", "stone", "slime_block", "sand", "glass"])}']
    spots = [(x, TOP, 0)] + r.sample([(x - 1, TOP, 0), (x + 1, TOP, 0), (x, TOP, 1), (x, TOP, -1), (x, TOP + 1, 0)], r.choice([0, 1, 2]))
    for at in spots: build.append(f'setblock {at[0]} {at[1]} {at[2]} {any_block(r)} strict')
    if r.random() < .5:
        being, a = r.choice(BEINGS), r.choice([-1, 1]) * 2
        data = 'NoAI:1b,Silent:1b,PersistenceRequired:1b,Rotation:[0f,0f]'
        if being in ('item_frame', 'painting'):
            build.append(f'setblock {x + a} {TOP + 1} 2 stone')
            data = f'Facing:{3 if being == "item_frame" else 0}b,facing:0b,block_pos:[I;{x + a},{TOP + 1},3]' + (',Item:{id:"minecraft:stick",count:1}' if being == 'item_frame' and r.random() < .5 else '')
        elif being == 'leash_knot':
            build.append(f'setblock {x + a} {TOP} 3 oak_fence')
            data = f'block_pos:[I;{x + a},{TOP},3]'
        build.append(f'summon {being} {x + a + .5} {TOP + (1 if being in ("item_frame", "painting") else 0)} 3.5 {{{data}}}')
        aim = (x + a + .5, TOP + (1.5 if being in ('item_frame', 'painting') else .6), 3.5)
    else:
        aim = None

    def shot():
        to = r.choice([aim, (x + .5, TOP + .5, .5), (x + .5, TOP + .5, .5)]) or (x + .5, TOP + .5, .5)
        to = tuple(c + r.choice([0, 0, .3, -.3, .45, -.45]) for c in to)
        way = r.choice([(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0), (0, 1, 0), (.7, .7, 0), (.5, .5, -.7), (-.6, .2, .6)])
        far, fast = r.choice([1.5, 2, 3, 4]), r.choice([.3, .8, 1.5, 3])
        at = [t + w * far for t, w in zip(to, way)]
        kind_ = kind if r.random() < .7 else r.choice(list(FLY))
        data = ['Motion:[' + ','.join(f'{-w * fast:.3f}d' for w in way) + ']', FLY[kind_](r)]
        if kind_ in ('wind_charge', 'breeze_wind_charge', 'small_fireball', 'dragon_fireball', 'wither_skull'): data.append(f'acceleration_power:{r.choice(["0d", "0.1d"])}')
        if r.random() < .4 and kind_ not in ('item', 'experience_orb', 'tnt', 'falling_block'): data.append(owner(k))
        return f'summon {kind_} {at[0]:.3f} {at[1]:.3f} {at[2]:.3f} {{{",".join(d for d in data if d)}}}'

    def change():
        at = r.choice(spots)
        here = f'{at[0]} {at[1]} {at[2]}'
        return r.choice([f'setblock {here} air', f'setblock {here} air destroy', f'setblock {here} {any_block(r)}', f'fill {x - 5} {TOP - 1} -5 {x + 5} {TOP - 1} 5 {r.choice(["air", "water", "slime_block", "stone"])}',
                         f'tp P{k} {x + .5} {TOP + 2} 0.5', f'tp P{k} {x + 2.5} {TOP} 2.5', f'gamemode {r.choice(["survival", "creative", "adventure"])} P{k}'])
    events = {}
    for i in range(1, len(base.STEPS)):
        if r.random() < .55: events[i] = [shot() if r.random() < .75 else change() for _ in range(r.choice([1, 1, 2]))]
    return {'kind': kind, 'x': x, 'build': build, 'at': r.choice([(x + 2.5, TOP, 2.5), (x + .5, TOP, 3.5), (x - 2.5, TOP, -.5)]), 'events': events, 'mode': r.choice(['survival'] * 3 + ['creative'])}


def rounded(text):
    # (Enchantments come in the order of a hash map.)
    text = re.sub(r'("minecraft.enchantments": \{)([^{}]*)', lambda m: m[1] + ', '.join(sorted(m[2].split(', '))), text)
    return re.sub(r'-?\d+\.\d+(E-?\d+)?', lambda m: f'{round(float(m[0]), 3) + 0.0:g}', text)


class Side(work_fuzz.Side):
    def guests(self, cases):
        super().guests(cases)
        # (What an earlier round set on fire or left lying further away.)
        for c in cases.values(): self.cmd(f'fill {c["x"] - 16} -60 -16 {c["x"] + 16} -44 16 air strict')
        # (By day the dead burn, which rolls dice.)
        self.cmd('time set 18000')

    def look(self, k, c):
        out = [f'has {rounded(re.sub(r".*entity data: ", "", self.cmd(f"data get entity P{k} {w}")))}' for w in ('Inventory', 'Health', 'Pos')] + [self.effects(f'P{k}')]
        said = self.cmd(f'execute as @e[type=!player,x={c["x"]},y={TOP},z=0,distance=..40] run data get entity @s')
        # (Some answer in one line, some with a line each.)
        for one in re.split(r'(?=\b[A-Z][^{}\n]{0,60} has the following entity data: )', said):
            if 'entity data: ' not in one: continue
            name, data = one.split(' has the following entity data: ', 1)
            # (Effects come in the order of a hash map, and items on the ground fall every fourth tick by their number.)
            data = re.sub(r'(active_effects: )\[(.*?)\](?=[,}])', lambda m: m[1] + '[' + ', '.join(sorted(re.findall(r'\{[^{}]*\}', m[2]))) + ']', data)
            if 'PickupDelay' in data: data = re.sub(r'Motion: \[[^]]*\]', 'Motion: []', data)
            out += [f'{name}{rounded(f)}' for f in fields(data) if not re.match(r'\.(UUID|Owner|LeftHanded|Brain|attributes|DataVersion|variant|LootTableSeed|seed|leash)\b', f)]
        # (Flowing water gives a cloud a speed and a way to look that it never uses.)
        out = [x for x in out if not re.match(r'(Area Effect )?Cloud\.(Motion|Rotation)', x)]
        return out


# (What hits in the very tick it appears was never shown by Flint: only its name is missing.)
base.case, base.SIDE, base.same = case, Side, lambda line: re.sub(r'( damage_event .* kind \d+) .*', r'\1', base_same(line))

if __name__ == '__main__':
    base.main()
