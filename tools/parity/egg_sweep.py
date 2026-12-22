#!/usr/bin/env python3
"""Spawn eggs with components, from a dispenser, on a vanilla 26.4.1 server and on Flint.

What an egg carries (a name, a variant or colour, custom data, entity data of its own or of
another type) must be on the entity that comes out. Both servers: a flat world, RCON on, the
same password, nobody near 0 0.

    egg_sweep.py VANILLA_RCON FLINT_RCON PASSWORD

Prints every difference, and fails if there is one. (A helmet may wear in the sun.)
"""

import re
import sys
import time

from mob_sweep import Rcon

# The egg, its components, the paths of the entity's data to compare.
EGGS = [
    ('cow', 'custom_name="Bess",cow/variant="warm",cow/sound_variant="moody",custom_data={a:1}', ['CustomName', 'variant', 'sound_variant', 'data']),
    ('cow', 'cow/sound_variant="classic"', ['sound_variant']),
    ('pig', 'pig/variant="cold",pig/sound_variant="big"', ['variant', 'sound_variant']),
    ('chicken', 'chicken/variant="cold"', ['variant']),
    ('sheep', 'sheep/color="lime"', ['Color']),
    ('wolf', 'wolf/collar="blue",wolf/variant="ashen",wolf/sound_variant="angry"', ['CollarColor', 'variant', 'sound_variant']),
    ('cat', 'cat/collar="blue",cat/variant="siamese"', ['CollarColor', 'variant']),
    ('parrot', 'parrot/variant="gray"', ['Variant']),
    ('llama', 'llama/variant="brown"', ['Variant']),
    ('trader_llama', 'llama/variant="brown"', ['Variant']),
    ('shulker', 'shulker/color="black"', ['Color']),
    ('axolotl', 'axolotl/variant="blue"', ['Variant']),
    ('rabbit', 'rabbit/variant="evil"', ['RabbitType', 'CustomName']),
    ('fox', 'fox/variant="snow"', ['Type']),
    ('mooshroom', 'mooshroom/variant="brown"', ['Type']),
    ('salmon', 'salmon/size="large"', ['type']),
    ('frog', 'frog/variant="cold"', ['variant']),
    ('tropical_fish', 'tropical_fish/pattern="glitter",tropical_fish/base_color="red",tropical_fish/pattern_color="blue"', ['Variant']),
    ('villager', 'villager/variant="snow"', ['VillagerData', 'VillagerDataFinalized']),
    ('zombie_villager', 'villager/variant="snow"', ['VillagerData.type', 'VillagerDataFinalized']),
    ('zombie_nautilus', 'zombie_nautilus/variant="warm"', ['variant']),
    ('sulfur_cube', 'sulfur_cube_content="stone"', ['equipment']),
    ('zombie', 'entity_data={id:"minecraft:zombie",NoAI:1b,Tags:["x"],Health:7f,equipment:{head:{id:"minecraft:iron_helmet",count:1}}}', ['NoAI', 'Tags', 'Health', 'equipment.head', 'Pos']),
    ('zombie', 'entity_data={id:"minecraft:pig",Age:-100,NoAI:1b}', ['Pos']),
    ('zombie', 'entity_data={id:"minecraft:command_block_minecart",Command:"say x"}', ['Command']),
    ('zombie', 'entity_data={id:"minecraft:tnt",fuse:200s}', ['fuse']),
    ('zombie', 'entity_data={id:"minecraft:armor_stand",Small:1b}', ['Small']),
    ('creeper', 'entity_data={id:"minecraft:creeper",Pos:[3.5d,-58d,3.5d],NoAI:1b}', ['Pos', 'NoAI']),
    ('horse', 'horse/variant="black"', ['Variant']),
    ('piglin', 'entity_data={id:"minecraft:piglin",IsBaby:1b,NoAI:1b}', ['IsBaby', 'NoAI']),
]


def hatch(r, egg, components, paths):
    """The answers for one egg shot out of a dispenser, and whether it was used up."""
    kind = re.search(r'id:"minecraft:(\w+)"', components)
    kind = kind.group(1) if kind else egg
    for c in ['kill @e[type=!player]', 'setblock 4 -60 3 air', 'setblock 4 -60 4 air', 'setblock 4 -60 4 dispenser[facing=east]']:
        r.cmd(c)
    said = r.cmd(f'item replace block 4 -60 4 container.0 with {egg}_spawn_egg[{components}]')
    r.cmd('setblock 4 -60 3 redstone_block')
    time.sleep(0.45)
    out = [] if 'eplaced' in said else [said]
    for path in paths:
        got = r.cmd(f'data get entity @e[type={kind},limit=1] {path}').split('entity data: ')[-1]
        if (egg, path) == ('horse', 'Variant'):  # the markings are random
            got = str(int(re.sub(r'\D', '', got) or 0) & 255)
        if path == 'fuse':  # it burns down while we ask
            got = 'about 190' if 180 < int(re.sub(r'\D', '', got) or 0) <= 200 else got
        out.append(f'{path} = {got}')
    out.append('the egg is left' if 'egg' in r.cmd('data get block 4 -60 4 Items') else 'the egg is used')
    return out


def main():
    servers = [Rcon(int(port), sys.argv[3]) for port in sys.argv[1:3]]
    bad = 0

    def both(*egg):
        nonlocal bad
        a, b = (hatch(r, *egg) for r in servers)
        for x, y in zip(a, b):
            if x != y:
                bad += 1
                print(f'{egg[0]} [{egg[1]}]\n  vanilla: {x}\n  flint:   {y}')

    for r in servers:
        for c in ['gamerule spawn_mobs false', 'difficulty easy', 'forceload add 0 0', 'fill 0 -60 0 12 -50 12 air']:
            r.cmd(c)
    for egg in EGGS:
        both(*egg)
    # No monsters from eggs in a peaceful world.
    for r in servers:
        r.cmd('difficulty peaceful')
    both('zombie', 'custom_name="Z"', ['CustomName'])
    both('cow', 'custom_name="C"', ['CustomName'])
    print(f'{len(EGGS) + 2} eggs, {bad} differences')
    sys.exit(bad != 0)


if __name__ == '__main__':
    main()
