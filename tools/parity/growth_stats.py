#!/usr/bin/env python3
"""What rolls dice, by numbers: plants that grow, copper that weathers, ice that melts, grass that
spreads, trees out of saplings. Each scene stands many times over on a vanilla server and on Flint,
gets its random ticks, and how often each block comes to be where is compared.

  growth_stats.py VANILLA_RCON FLINT_RCON PASSWORD VANILLA_WORLD FLINT_WORLD [scene,scene=..] [passes]

Both servers: a superflat world that does not pause when empty. No player is needed. What looks
different is played again; only what is different both times is told, with how often it was there
on vanilla and on Flint (as a part of all copies, or on average in one copy).
"""
import math
import os
import random
import re
import struct
import sys
import time
import zlib
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from block_fuzz import Side
from vanilla_run import Chunk, nbt

# (ACROSS: chunks each way.)
FLOOR, ACROSS, PARTS, LEAST = 100, 9, 20, float(os.environ.get('LEAST', 4))
# name: (size, high, random ticks for each block, game ticks, setting, [(what, cells)])
SCENES = {}


def scene(name, text, size=8, high=12, picks=6, ticks=60, setting=''):
    """`text`: a line for each fill, "x y z [x y z] block"."""
    fills = []
    for line in text.strip().split('\n'):
        w = line.split()
        n = 6 if len(w) > 6 else 3
        at = [int(v) for v in w[:n]]
        fills.append((at + at if n == 3 else at, w[n]))
    SCENES[name] = (size, high, picks, ticks, setting, fills)


# (Put down as by hand: they set a time for themselves then.)
ALIVE = 'tube_coral fire_coral_block horn_coral_fan frosted_ice sniffer_egg frogspawn dried_ghast'.split()


# (Every scene takes a multiple of PARTS ticks.)
def crop(name, block, below='farmland[moisture=7]', **more):
    scene(name, f'1 0 1 6 0 6 {below}\n2 1 2 5 1 5 {block}', **more)


for c in ('wheat', 'carrots', 'potatoes', 'beetroots', 'torchflower_crop'):
    crop(c, c, picks=12)
crop('wheat_dry', 'wheat', 'farmland', picks=4)
crop('wheat_dark', 'wheat', picks=4)
SCENES['wheat_dark'][5].insert(0, ([1, 3, 1, 6, 3, 6], 'stone'))
scene('wheat_mixed', '1 0 1 6 0 6 farmland[moisture=7]\n1 1 1 6 1 6 carrots\n1 1 3 6 1 3 wheat', picks=8)
scene('pitcher', '1 0 1 6 0 6 farmland[moisture=7]\n2 1 2 pitcher_crop[age=2]\n4 1 4 pitcher_crop\n6 1 1 pitcher_crop[age=1]', picks=20)
scene('farmland_dries', '1 0 1 6 0 6 farmland[moisture=7]\n2 1 2 wheat', picks=6)
scene('farmland_wet', '0 0 0 7 0 7 dirt\n0 0 0 0 0 7 stone\n1 0 1 6 0 6 farmland\n3 0 3 water', picks=3)
scene('pumpkin_stem', '0 0 0 6 0 6 dirt\n3 0 3 farmland[moisture=7]\n3 1 3 pumpkin_stem[age=6]\n1 0 1 stone', picks=30)
scene('melon_stem', '3 0 3 farmland[moisture=7]\n2 0 3 grass_block\n4 0 3 farmland\n3 0 2 stone\n3 0 4 podzol\n3 1 3 melon_stem', picks=60)
scene('nether_wart', '1 0 1 6 0 6 soul_sand\n1 1 1 6 1 6 nether_wart', picks=12)
scene('cocoa', '3 1 3 jungle_log\n2 1 3 cocoa[facing=east]\n4 1 3 cocoa[facing=west,age=1]', picks=8)
scene('berries', '1 0 1 6 0 6 grass_block\n2 1 2 5 1 5 sweet_berry_bush', picks=12)
scene('sugar_cane', '1 0 1 6 0 6 sand\n3 0 3 water\n2 1 3 sugar_cane\n4 1 3 sugar_cane[age=12]\n3 1 2 sugar_cane[age=15]', picks=30)
scene('cactus', '1 0 1 6 0 6 sand\n2 1 2 cactus\n5 1 5 cactus[age=14]\n5 1 2 cactus[age=7]', picks=30)
scene('cactus_beside', '1 0 1 6 0 6 sand\n2 1 2 cactus[age=7]\n3 2 2 stone', picks=30)
scene('bamboo', '1 0 1 6 0 6 grass_block\n2 1 2 bamboo_sapling\n5 1 5 bamboo\n5 2 5 bamboo[leaves=small]', picks=10, high=20)
scene('kelp', '2 0 2 4 0 4 stone\n1 0 1 5 10 5 glass\n2 1 2 4 10 4 water\n3 1 3 kelp\n2 1 2 kelp[age=20]', picks=30)
scene('twisting_vines', '1 0 1 6 0 6 netherrack\n2 1 2 twisting_vines\n5 1 5 twisting_vines[age=22]', picks=30)
scene('weeping_vines', '1 11 1 6 11 6 netherrack\n2 10 2 weeping_vines\n5 10 5 weeping_vines[age=22]', picks=30)
scene('cave_vines', '1 11 1 6 11 6 stone\n2 10 2 cave_vines\n5 10 5 cave_vines[age=22]', picks=30)
scene('vine', '3 1 3 3 6 5 stone\n2 4 4 vine[east=true]\n2 7 1 5 7 6 glass', picks=20)
scene('vine_free', '3 1 3 4 6 4 stone\n2 4 3 vine[east=true]', picks=20)
scene('grass', '1 0 1 6 0 6 dirt\n3 0 3 grass_block\n5 1 5 stone\n1 1 1 water\n3 1 6 snow', picks=8)
scene('grass_steps', '1 0 1 2 0 6 dirt\n3 1 1 4 1 6 dirt\n5 2 1 6 2 6 dirt\n1 0 3 grass_block', picks=12)
scene('grass_dies', '1 0 1 6 0 6 grass_block\n1 1 1 2 1 6 stone\n3 1 1 3 1 6 oak_leaves[persistent=true]\n4 1 1 4 1 6 oak_slab\n5 1 1 5 1 6 water', picks=2)
scene('mycelium', '1 0 1 6 0 6 dirt\n3 0 3 mycelium\n1 1 1 stone\n6 0 6 grass_block', picks=8)
scene('nylium', '1 0 1 6 0 6 crimson_nylium\n1 1 1 3 1 6 stone\n4 0 1 6 0 6 warped_nylium\n4 1 4 6 1 6 glass', picks=2)
scene('leaves', '2 2 2 5 5 5 oak_leaves[distance=7]\n1 1 1 birch_leaves[distance=7,persistent=true]\n6 1 6 azalea_leaves[distance=6]', picks=3)
scene('mushrooms', '0 0 0 7 0 7 mycelium\n0 4 0 7 4 7 stone\n4 1 4 brown_mushroom\n1 1 1 red_mushroom', picks=80)
scene('mushrooms_dark', '0 0 0 7 0 7 stone\n0 4 0 7 4 7 stone\n0 1 0 0 3 7 stone\n7 1 0 7 3 7 stone\n0 1 0 7 3 0 stone\n0 1 7 7 3 7 stone\n4 1 4 brown_mushroom', picks=80)
scene('ice', '1 0 1 6 0 6 stone\n1 1 1 6 1 6 ice\n3 2 3 torch\n0 1 0 7 1 0 stone', picks=2)
scene('snow', '1 0 1 6 0 6 stone\n1 1 1 6 1 6 snow\n2 1 2 snow[layers=5]\n3 1 3 glowstone\n6 1 6 torch', picks=2, ticks=1000)
scene('eyeblossom', '1 0 1 6 0 6 pale_moss_block\n1 1 1 6 1 6 open_eyeblossom\n3 1 3 closed_eyeblossom', picks=1, ticks=20)
scene('eyeblossom_pot', '1 0 1 6 0 6 stone\n1 1 1 6 1 6 potted_open_eyeblossom\n3 1 3 potted_closed_eyeblossom', picks=1, ticks=20)
scene('turtle_egg', '1 0 1 6 0 6 sand\n1 1 1 6 1 6 turtle_egg[eggs=2]\n3 1 1 3 1 6 turtle_egg[hatch=1]', picks=300, ticks=60)
scene('dried_ghast', '1 0 1 6 0 6 stone\n2 1 2 dried_ghast[waterlogged=true]\n5 1 5 dried_ghast[hydration=2]', picks=40, ticks=120)
scene('amethyst', '2 2 2 budding_amethyst\n5 2 5 budding_amethyst\n5 3 5 small_amethyst_bud[facing=up]\n4 2 5 stone\n5 2 4 water', picks=15)
scene('chorus', '3 0 3 end_stone\n3 1 3 chorus_flower', picks=30, high=24, size=16)
scene('dripstone', '1 6 1 6 6 6 dripstone_block\n2 7 2 water\n2 5 2 pointed_dripstone[vertical_direction=down]\n1 0 1 6 0 6 stone\n5 7 5 water\n5 5 5 pointed_dripstone[vertical_direction=down]\n5 1 5 cauldron\n0 7 0 7 7 1 glass', picks=60)
scene('dripstone_lava', '1 6 1 6 6 6 dripstone_block\n1 7 1 lava\n1 5 1 pointed_dripstone[vertical_direction=down]\n1 1 1 cauldron\n4 7 4 water\n4 5 4 pointed_dripstone[vertical_direction=down]\n4 1 4 cauldron\n6 6 6 mud\n6 5 6 dripstone_block\n6 4 6 pointed_dripstone[vertical_direction=down]', picks=20, high=9)
scene('icicle', '1 6 1 6 6 6 ice\n2 7 2 water\n2 5 2 icicle[vertical_direction=down]\n1 0 1 6 0 6 stone\n5 5 5 icicle[vertical_direction=down]\n5 1 5 cauldron', picks=30)
scene('sulfur_spike', '1 6 1 6 6 6 sulfur\n2 7 2 water\n2 5 2 sulfur_spike[vertical_direction=down]\n1 0 1 6 0 6 sulfur\n5 1 5 sulfur_spike[vertical_direction=up]', picks=60)
scene('redstone_ore', '1 0 1 6 0 6 redstone_ore[lit=true]\n1 1 1 6 1 6 deepslate_redstone_ore[lit=true]', picks=1)
for k in ('copper_block', 'exposed_copper', 'weathered_copper'):
    scene(k, f'1 0 1 1 0 1 {k}\n4 0 4 5 0 5 {k}\n6 3 0 oxidized_copper\n7 3 0 {k}\n0 3 7 copper_block\n1 3 7 {k}\n0 6 0 waxed_copper_block\n1 6 0 {k}', picks=60)
scene('copper_shapes', '1 1 1 copper_bulb[lit=true]\n6 1 1 copper_grate[waterlogged=true]\n1 1 6 copper_chain\n6 1 6 copper_bars\n1 6 1 copper_lantern\n6 6 1 lightning_rod\n1 6 6 cut_copper_slab\n6 6 6 cut_copper_stairs\n3 10 3 copper_trapdoor', picks=60)
scene('copper_door', '1 0 1 stone\n1 1 1 copper_door\n1 2 1 copper_door[half=upper]\n6 1 6 copper_golem_statue\n1 6 6 copper_chest\n6 5 1 stone\n6 6 1 exposed_copper_door[open=true]\n6 7 1 exposed_copper_door[open=true,half=upper]', picks=60)
scene('coral', '1 0 1 6 0 6 stone\n1 1 1 6 1 1 tube_coral\n1 1 3 6 1 3 fire_coral_block\n1 1 5 6 1 5 horn_coral_fan', picks=0, ticks=70)
scene('frosted_ice', '1 0 1 6 0 6 stone\n1 1 1 6 1 6 frosted_ice', picks=0, ticks=100)
scene('sniffer_egg', '1 0 1 6 0 6 moss_block\n3 1 3 sniffer_egg\n1 0 1 stone\n1 1 1 sniffer_egg', picks=0, ticks=12500)
scene('frogspawn', '1 0 1 6 0 6 water\n1 0 1 6 0 1 stone\n3 1 3 frogspawn', picks=0, ticks=6000)
scene('propagule', '3 5 3 mangrove_leaves[persistent=true]\n3 4 3 mangrove_propagule[hanging=true]\n5 5 5 mangrove_leaves[persistent=true]', picks=12)
for t in ('oak', 'spruce', 'birch', 'jungle', 'acacia', 'cherry', 'poplar'):
    scene(f'{t}_sapling', f'5 0 5 10 0 10 grass_block\n8 1 8 {t}_sapling[stage=1]', size=16, high=28, picks=60)
for t in ('spruce', 'jungle', 'dark_oak', 'pale_oak'):
    scene(f'{t}_four', f'5 0 5 10 0 10 grass_block\n8 1 8 9 1 9 {t}_sapling[stage=1]', size=16, high=38, picks=60)
scene('mangrove_tree', '5 0 5 10 0 10 mud\n8 1 8 mangrove_propagule[stage=1]', size=16, high=28, picks=60)
scene('oak_flowers', '5 0 5 10 0 10 grass_block\n8 1 8 oak_sapling[stage=1]\n6 1 8 dandelion', size=16, high=20, picks=60)
# No room for a tree: who stands beside the sapling notices that it was tried (a lamp that an observer switches).
SEEN = '\n4 1 3 observer[facing=west]\n5 1 3 waxed_copper_bulb'
for t in ('oak_sapling', 'mangrove_propagule', 'mangrove_propagule[waterlogged=true]'):
    scene(f'stuck_{t.split("[")[0]}' + ('_wet' if '[' in t else ''), f'1 0 1 6 0 6 dirt\n3 1 3 {t}\n0 3 0 7 3 7 glass' + SEEN, picks=8)
scene('stuck_four', '1 0 1 6 0 6 dirt\n2 1 2 3 1 3 dark_oak_sapling[stage=1]\n0 3 0 7 3 7 glass' + SEEN, picks=8)
# Under rain and snow. (Scenes that begin with `rain` have it; a biome goes where "biome:" is said.)
SNOWY = '0 -4 0 7 11 7 biome:snowy_plains\n'
scene('rain_snow', SNOWY + '1 0 1 6 0 6 stone\n1 1 1 snow[layers=3]\n2 1 2 oak_slab\n3 1 3 torch\n4 1 4 short_grass\n5 1 5 oak_leaves\n6 1 6 glass\n6 2 6 glass\n2 0 5 ice\n5 0 2 packed_ice', picks=20, ticks=200)
scene('rain_ice', SNOWY + '0 0 0 7 0 7 stone\n1 0 1 6 0 6 water\n3 0 3 stone\n4 1 4 lily_pad\n1 1 1 torch', picks=20, ticks=200)
scene('rain_cauldron', SNOWY + '1 0 1 cauldron\n1 0 6 powder_snow_cauldron[level=2]\n6 0 1 water_cauldron\n6 0 6 lava_cauldron', picks=100, ticks=400)
scene('rain_plains', '1 0 1 cauldron\n1 0 6 powder_snow_cauldron[level=2]\n6 0 1 water_cauldron\n6 0 6 lava_cauldron\n3 0 3 5 0 5 farmland\n3 1 6 stone', picks=100, ticks=400)
scene('rain_farmland', '1 0 1 6 0 6 farmland\n1 1 1 3 1 1 stone\n1 2 4 6 2 4 glass', picks=2)
scene('rain_desert', '0 -4 0 7 11 7 biome:desert\n1 0 1 cauldron\n3 0 3 5 0 5 farmland[moisture=3]', picks=5, ticks=100)
# Bone meal out of a dispenser, once.
for name, what in {
    'grass': '1 0 1 6 0 6 grass_block', 'moss': '1 0 1 6 0 6 stone\n3 0 3 moss_block', 'pale_moss': '1 0 1 6 0 6 stone\n3 0 3 pale_moss_block', 'rooted_dirt': '3 0 3 rooted_dirt',
    'nylium': '1 0 1 6 0 6 crimson_nylium', 'warped': '1 0 1 6 0 6 warped_nylium', 'netherrack': '1 0 1 6 0 6 netherrack\n2 0 3 warped_nylium\n3 0 4 crimson_nylium',
}.items():
    scene(f'bone_{name}', what + '\n3 1 3 air\n2 0 3 dispenser[facing=east]{Items:[{Slot:0b,id:bone_meal,count:1}]}', picks=0, ticks=6, setting='1 0 3 redstone_block', high=8)
    SCENES[f'bone_{name}'][5].insert(0, ([0, 0, 0, 0, 0, 0], 'stone'))
for name, what in {
    'wheat': '3 0 3 farmland\n3 1 3 wheat', 'beetroots': '3 0 3 farmland\n3 1 3 beetroots', 'stem': '3 0 3 farmland\n3 1 3 melon_stem', 'pitcher': '3 0 3 farmland\n3 1 3 pitcher_crop', 'torchflower': '3 0 3 farmland\n3 1 3 torchflower_crop',
    'cane': '3 0 3 sand\n3 0 4 water\n3 1 3 sugar_cane', 'bamboo': '3 0 3 dirt\n3 1 3 bamboo_sapling', 'short_grass': '3 0 3 dirt\n3 1 3 short_grass', 'fern': '3 0 3 dirt\n3 1 3 fern', 'berry': '3 0 3 dirt\n3 1 3 sweet_berry_bush[age=1]',
    'dripleaf': '3 0 3 clay\n3 1 3 small_dripleaf[half=lower]', 'big_dripleaf': '3 0 3 clay\n3 1 3 big_dripleaf', 'petals': '3 0 3 dirt\n3 1 3 pink_petals', 'wildflowers': '3 0 3 dirt\n3 1 3 wildflowers[flower_amount=4]', 'fungus': '3 0 3 crimson_nylium\n3 1 3 crimson_fungus',
    'sapling': '3 0 3 dirt\n3 1 3 oak_sapling', 'azalea': '3 0 3 dirt\n3 1 3 azalea', 'mushroom': '1 0 1 6 0 6 mycelium\n3 1 3 red_mushroom', 'twisting': '3 0 3 netherrack\n3 1 3 twisting_vines', 'sea_pickle': '1 0 1 6 0 6 brain_coral_block\n0 1 0 7 1 7 glass\n1 1 1 6 1 6 water\n3 1 3 sea_pickle',
    'seagrass': '1 0 1 6 0 6 sand\n0 1 0 7 2 7 glass\n1 1 1 6 2 6 water\n3 1 3 seagrass', 'water': '1 0 1 6 0 6 sand\n0 1 0 7 2 7 glass\n1 1 1 6 2 6 water', 'firefly': '1 0 1 6 0 6 grass_block\n3 1 3 firefly_bush', 'bush': '1 0 1 6 0 6 grass_block\n3 1 3 bush', 'dry': '1 0 1 6 0 6 sand\n3 1 3 short_dry_grass',
    'hanging_moss': '3 3 3 stone\n3 2 3 pale_hanging_moss[tip=true]', 'cave_vines': '3 3 3 stone\n3 2 3 cave_vines', 'sunflower': '3 0 3 dirt\n3 1 3 sunflower\n3 2 3 sunflower[half=upper]', 'glow_lichen': '1 1 1 6 1 6 stone\n3 1 3 glow_lichen[down=true]\n1 0 1 6 0 6 stone', 'cocoa': '4 1 3 jungle_log\n3 1 3 cocoa[facing=east]',
    'dandelion': '1 0 1 6 0 6 grass_block\n3 1 3 golden_dandelion', 'cactus_flower': '3 0 3 sand\n3 1 3 cactus', 'mangrove': '3 3 3 stone\n3 2 3 mangrove_leaves', 'propagule': '3 2 3 mangrove_leaves\n3 1 3 mangrove_propagule[hanging=true]', 'kelp': '3 0 3 sand\n0 1 0 7 6 7 glass\n1 1 1 6 6 6 water\n3 1 3 kelp',
}.items():
    scene(f'bone_{name}', what + '\n2 1 3 dispenser[facing=east]{Items:[{Slot:0b,id:bone_meal,count:1}]}', picks=0, ticks=6, setting='1 1 3 redstone_block', high=12)
scene('bone_stuck_azalea', '1 0 1 6 0 6 dirt\n3 1 3 azalea\n0 3 0 7 3 7 glass' + SEEN + '\n2 1 3 dispenser[facing=east]{Items:[{Slot:0b,id:bone_meal,count:1}]}', picks=0, ticks=20, setting='1 1 3 redstone_block')
for name, roof in {'red': '', 'brown': '', 'red_low': '\n5 4 5 11 4 11 glass', 'brown_low': '\n5 4 5 11 4 11 glass'}.items():
    scene(f'bone_{name}_mushroom', f'2 0 2 13 0 13 mycelium\n8 1 8 {name.removesuffix("_low")}_mushroom\n9 1 8 observer[facing=west]\n10 1 8 waxed_copper_bulb{roof}'
          '\n7 1 8 dispenser[facing=east]{Items:[{Slot:0b,id:bone_meal,count:1}]}', picks=0, ticks=20, setting='6 1 8 redstone_block', size=16, high=16)
SCENES['bone_hanging_moss'][5][-1][0][1::3] = [2, 2]
SCENES['bone_cave_vines'][5][-1][0][1::3] = [2, 2]
SCENES['bone_mangrove'][5][-1][0][1::3] = [2, 2]
for name in ('bone_hanging_moss', 'bone_cave_vines', 'bone_mangrove'):
    s = SCENES[name]
    SCENES[name] = s[:4] + ('1 2 3 redstone_block',) + s[5:]


def play(side, name, row):
    """One Counter of blocks by cell, and for each copy how many of each block there are."""
    size, high, picks, ticks, last, fills = SCENES[name]
    n = 16 // size
    copies = [(cx * 16 + a * size, cz * 16 + b * size) for cz in range(ACROSS) for cx in range(ACROSS) for a in range(n) for b in range(n)]
    first, then, biomes = [], [], []
    x0, z0 = 0, row * 160
    for x, z in copies:
        for (a, b, c, d, e, f), what in fills:
            if what.startswith('biome:'):
                biomes.append(f'fillbiome {x + a} {FLOOR + b} {z0 + z + c} {x + d} {FLOOR + e} {z0 + z + f} {what[6:]}')
                continue
            first.append(f'fill {x + a} {FLOOR + b} {z0 + z + c} {x + d} {FLOOR + e} {z0 + z + f} {what}' + ('' if what.split('[')[0] in ALIVE else ' strict'))
        if last:
            a, b, c, what = last.split()
            then.append(f'setblock {x + int(a)} {FLOOR + int(b)} {z0 + z + int(c)} {what}')
    for f, lines in (('g0', first), ('g1', then)):
        with open(os.path.join(side.pack, f'{f}.mcfunction'), 'w') as out: out.write('\n'.join(lines) + '\n')
    r = side.rcon.cmd
    r('gamerule random_tick_speed 0')
    r('time set 6000')
    r('reload')
    area = f'{x0} {z0} {x0 + ACROSS * 16 - 1} {z0 + ACROSS * 16 - 1}'
    r(f'forceload add {area}')
    for cz in range(ACROSS):
        for cx in range(ACROSS):
            for _ in range(2000):
                if 'passed' in r(f'execute if loaded {cx * 16} 100 {z0 + cz * 16}'): break
    for y in range(FLOOR, FLOOR + 40, 8):
        for cz in range(0, ACROSS * 16, 16): r(f'fill 0 {y} {z0 + cz} {ACROSS * 16 - 1} {y + 7} {z0 + cz + 15} air strict')
    r(f'fill 0 {FLOOR - 1} {z0} {ACROSS * 16 - 1} {FLOOR - 1} {z0 + ACROSS * 16 - 1} stone')
    if biomes:
        for line in biomes: r(line)
    r('weather ' + ('rain' if name.startswith('rain') else 'clear'))
    side.step(60)
    r('function b:g0')
    side.step(3)
    time.sleep(2)  # (Vanilla works its light out on the side.)
    side.step(3)
    r('function b:g1')
    # (The game's numbers for random ticks go round in a pattern: with as many of them every tick,
    # the same few places of a chunk would get them over and over.)
    for part in range(PARTS if picks else 1):
        speed = picks * 4096 / ticks * (0.4 + 1.2 * (part + random.random()) / PARTS)
        r(f'gamerule random_tick_speed {round(speed)}')
        side.step(ticks // PARTS if picks else ticks)
    r('gamerule random_tick_speed 0')
    r('kill @e[type=!player]')
    for line in biomes: r(line.rsplit(' ', 1)[0] + ' plains')
    r('save-all flush')
    cells, kinds, files = {}, [], {}
    for x, z in copies:
        cx, cz = x >> 4, (z0 + z) >> 4
        reg = f'r.{cx >> 5}.{cz >> 5}.mca'
        if reg not in files:
            with open(os.path.join(side.region, reg), 'rb') as f: files[reg] = f.read()
        if (cx, cz) not in files:
            data = files[reg]
            off = struct.unpack_from('>I', data, ((cx & 31) + (cz & 31) * 32) * 4)[0]
            size_, how = struct.unpack_from('>IB', data, (off >> 8) * 4096)
            raw = data[(off >> 8) * 4096 + 5:(off >> 8) * 4096 + 4 + size_]
            files[cx, cz] = Chunk(nbt(zlib.decompress(raw) if how == 2 else raw, 3, 10)[0])
        c, some = files[cx, cz], Counter()
        for y in range(high):
            for dz in range(size):
                for dx in range(size):
                    b = c.get(x + dx, FLOOR + y, z0 + z + dz)
                    if b == 'minecraft:air': continue
                    b = b[10:]
                    cells.setdefault((dx, y, dz), Counter())[b] += 1
                    some[b.split('[')[0]] += 1
        kinds.append(some)
    r(f'forceload remove {area}')
    return cells, kinds


def odd(a, b):
    """What is not alike: {(cell, block) or block: (z, vanilla, flint)}."""
    out = {}
    n = len(a[1])
    for cell in set(a[0]) | set(b[0]):
        va, fl = a[0].get(cell, {}), b[0].get(cell, {})
        for block in set(va) | set(fl):
            p, q = va.get(block, 0) / n, fl.get(block, 0) / n
            m = (p + q) / 2
            z = (q - p) / math.sqrt(max(m * (1 - m), 1e-9) * 2 / n)
            if abs(z) > LEAST: out[cell, block] = (z, p, q)
    for block in {k for c in a[1] + b[1] for k in c}:
        some = [[c[block] for c in side[1]] for side in (a, b)]
        mean = [sum(s) / n for s in some]
        var = [sum((x - m) ** 2 for x in s) / n for s, m in zip(some, mean)]
        z = (mean[1] - mean[0]) / math.sqrt(max((var[0] + var[1]) / n, 1e-9))
        if abs(z) > LEAST: out[block] = (z, *mean)
    return out


def main():
    ports, password, worlds = sys.argv[1:3], sys.argv[3], sys.argv[4:6]
    names = sys.argv[6].split(',') if len(sys.argv) > 6 and sys.argv[6] != 'all' else list(SCENES)
    sides = [Side(p, password, w) for p, w in zip(ports, worlds)]
    for s in sides:
        for x in ('weather clear', 'gamerule block_drops false'): s.rcon.cmd(x)
    bad = 0
    for k, name in enumerate(names):
        a, b = (play(s, name, k % 4) for s in sides)
        found = odd(a, b)
        if found:
            again = odd(*(play(s, name, (k + 1) % 4) for s in sides))
            found = {w: v for w, v in found.items() if w in again and again[w][0] * v[0] > 0}
        changes = sum(c.most_common(1)[0][1] < len(a[1]) for c in a[0].values())
        bad += bool(found)
        print(f'{name}: {"DIFFERS" if found else "same"} ({changes} cells roll)')
        for w, (z, p, q) in sorted(found.items(), key=lambda i: -abs(i[1][0]))[:8]:
            print(f'    {w if isinstance(w, str) else " ".join(map(str, w[0])) + " " + w[1]}: vanilla {p:.3f}, flint {q:.3f}')
        if 'SHOW' in os.environ:
            print('   ', a[1][0], b[1][0])
            for c, some in sorted(a[0].items(), key=lambda i: (i[0][1], i[0])): print('   ', *c, dict(some.most_common(4)))
        sys.stdout.flush()
    print(f'{len(names)} scenes, {bad} differ')


if __name__ == '__main__':
    main()
