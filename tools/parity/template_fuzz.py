#!/usr/bin/env python3
"""Structure templates laid into finished land, on a vanilla server and on Flint: random templates full of
things that hear of their neighbours (redstone, water, doors, rails, sand...) among random blocks of the
same kinds. The blocks, block entities, scheduled ticks and dropped things of both have to be the same right
after the command, while time stands still, and again some ticks later. KIND=commands: a few of /setblock,
/fill, /clone, /item, /data and /fillbiome at random in place of a template.

  python3 tools/parity/template_fuzz.py VANILLA:RCON FLINT:RCON PASSWORD VANILLA_DIR FLINT_DIR [cases] [seed]

Both worlds are flat with the same seed. The templates and the blocks around come in a data pack that this
writes into both worlds. ONLY=3,17 plays only these cases, STEPS=0 leaves out the second look, WIDE=300 shows
more of each difference, FURTHER=8 lays them that many chunks further (nothing is cleared away),
ALL=reports/blocks.json takes the blocks from all states there are (vanilla's `--reports` writes that file; nothing is
dropped then, too much of it goes by chance).
"""
import collections
import gzip
import io
import json
import os
import random
import re
import struct
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
import world_packs as W
from vanilla_run import Rcon

BLOCKS = '''redstone_lamp redstone_block redstone_wire campfire[lit=true] candle[lit=true] stone oak_fence cobblestone_wall iron_bars
glass_pane oak_stairs[facing=east] oak_stairs[facing=north] repeater[facing=north] repeater[facing=east] comparator[facing=south]
observer[facing=up] observer[facing=west] piston[facing=up] sticky_piston[facing=east] rail powered_rail detector_rail[powered=true]
activator_rail lever[face=floor,powered=true] stone_button[face=floor] redstone_torch redstone_wall_torch[facing=west] torch
wall_torch[facing=north] oak_door[half=lower] oak_door[half=upper] iron_trapdoor oak_trapdoor[open=true] oak_fence_gate[powered=true]
note_block tnt hopper dispenser[facing=up] chest[facing=north] chest[facing=north,type=left] chest[facing=north,type=right] sand gravel
water lava oak_leaves oak_slab oak_sign ladder[facing=north] vine[north=true] snow snow_block grass_block dirt_path farmland short_grass
poppy cactus sugar_cane bamboo kelp seagrass tripwire tripwire_hook[facing=south] target sculk_sensor
bell[attachment=floor] lantern[hanging=true] lantern scaffolding big_dripleaf pointed_dripstone copper_bulb crafter
jukebox[has_record=true] lectern cake sea_pickle turtle_egg lightning_rod command_block repeating_command_block redstone_ore melon_stem
attached_melon_stem[facing=north] carved_pumpkin white_concrete_powder air structure_void barrier oak_pressure_plate[powered=true]
stone_pressure_plate mangrove_roots sculk_vein[down=true] glow_lichen[up=true]'''.split()
# (With ALL: what goes by chance, what brings mobs, and what vanilla saves in many words when it is new.)
ODD = re.compile('fire|coral|spawner|portal|gateway|moving_piston|daylight|frosted|turtle_egg|sniffer_egg|frogspawn|dried_ghast|infested|sculk_shrieker|sculk_catalyst|creaking|anvil|weeping|twisting|cave_vines|jigsaw|test_|structure_block')
if os.environ.get('ALL'):
    BLOCKS = [name.removeprefix('minecraft:') + ('[' + ','.join(f'{k}={v}' for k, v in s['properties'].items()) + ']' if 'properties' in s else '')
              for name, b in json.load(open(os.environ['ALL'])).items() if not ODD.search(name)
              for s in random.Random(name).sample(b['states'], min(4, len(b['states'])))]
DROPS = 'gamerule block_drops ' + ('false' if os.environ.get('ALL') else 'true')
# Contents that a comparator beside the block reads.
FILLED = {b: {'Items': [{'Slot': b'\0', 'id': 'minecraft:stone', 'count': 64}]} for b in ('chest', 'hopper', 'dispenser')}
# What vanilla saves of a new block entity although it says nothing.
PLAIN = {'TransferCooldown': -1, 'TrackOutput': 1, 'UpdateLastExecution': 1, 'Command': '', 'crafting_ticks_remaining': 0, 'last_interacted_slot': -1, 'countdown': -1,
         'config': {'key_item': {'id': 'minecraft:trial_key', 'count': 1}}, 'speed_multiplier': 1.0}
# (No daylight detectors: vanilla works out light beside its ticks, so what they see in the tick of a change is chance.)
# How many of these a block leaves is up to chance.
CHANCE = [f'minecraft:{n}' for n in ('melon_seeds', 'wheat_seeds', 'oak_sapling', 'stick', 'apple', 'snowball', 'redstone', 'flint', 'gravel', 'pumpkin_seeds', 'brown_mushroom', 'red_mushroom')]
Y, SPACE, LOW = -58, 2, ('components', 'keepPacked')


def text(s):
    return struct.pack('>H', len(s.encode())) + s.encode()


def tag(v):
    """(kind, payload) of a value as saved NBT."""
    if isinstance(v, bytes): return 1, v
    if isinstance(v, int): return 3, struct.pack('>i', v)
    if isinstance(v, str): return 8, text(v)
    if isinstance(v, dict): return 10, b''.join(bytes([tag(x)[0]]) + text(k) + tag(x)[1] for k, x in v.items()) + b'\0'
    of = [tag(x) for x in v]
    return 9, bytes([of[0][0] if of else 0]) + struct.pack('>i', len(v)) + b''.join(x for _, x in of)


def state(b):
    name, _, props = b.partition('[')
    out = {'Name': 'minecraft:' + name}
    if props:
        out['Properties'] = dict(p.split('=') for p in props[:-1].split(','))
    return out


def template(rng, version):
    size = rng.randint(2, 6), rng.randint(1, 4), rng.randint(2, 6)
    some, full = rng.sample(BLOCKS, rng.randint(4, 14)), rng.random() < .5
    palette, blocks = sorted(some), []
    for x in range(size[0]):
        for y in range(size[1]):
            for z in range(size[2]):
                if rng.random() < .85:
                    b = rng.choice(some)
                    blocks.append({'pos': [x, y, z], 'state': palette.index(b)})
                    if full and b.partition('[')[0] in FILLED:
                        blocks[-1]['nbt'] = dict(FILLED[b.partition('[')[0]], id='minecraft:' + b.partition('[')[0])
    return {'DataVersion': version, 'size': list(size), 'entities': [], 'palette': [state(b) for b in palette], 'blocks': blocks}


BIOMES = 'plains desert nether_wastes deep_dark ocean cherry_grove'.split()
FILTERS = '#minecraft:rails #minecraft:walls #minecraft:doors #minecraft:leaves #minecraft:replaceable #minecraft:signs *'.split()
FULL = ['chest[facing=north]{Items:[{Slot:0b,id:"stone",count:64}]}', 'hopper{Items:[{Slot:0b,id:"stone",count:9}]}', 'oak_sign{front_text:{messages:["a","","",""]}}',
        'lectern[has_book=true]{Book:{id:"writable_book",count:1}}', 'oak_shelf{Items:[{Slot:1b,id:"stick",count:1}]}', 'command_block{Command:"say hi",auto:1b}',
        'jukebox[has_record=true]{RecordItem:{id:"music_disc_cat",count:1}}', 'campfire{Items:[{Slot:1b,id:"beef",count:1}],CookingTotalTimes:[I;600,600,600,600]}', 'crafter{Items:[{Slot:4b,id:"stick",count:1}]}']


def commands(rng, x, z, some):
    """Some commands that change blocks between (x, Y - 1, z) and 8 blocks further."""
    def at(n=8, h=5):
        return [x + rng.randrange(n), Y - 1 + rng.randrange(h), z + rng.randrange(n)]

    def box(n=5, h=3):
        lo = at(8 - n, 6 - h)
        return lo, [v + rng.randrange(m) for v, m in zip(lo, (n, h, n))]

    def words(*lists):
        return ' '.join(str(v) for l in lists for v in l)

    def what():
        return rng.choice(some + [rng.choice(FULL)])

    def sort():
        return rng.choice(FILTERS + [b.partition('[')[0] for b in some])
    out = []
    for _ in range(rng.randint(1, 5)):
        k = rng.choice(['setblock', 'setblock', 'fill', 'fill', 'fill', 'clone', 'clone', 'item', 'data', 'fillbiome'])
        if k == 'setblock':
            out.append(f'setblock {words(at())} {what()} {rng.choice(["", "destroy", "keep", "replace", "strict"])}')
        elif k == 'fill':
            how = rng.choice(['', 'destroy', 'hollow', 'keep', 'outline', 'strict', f'replace {sort()}', f'replace {sort()} {rng.choice(["destroy", "hollow", "outline", "strict"])}'])
            out.append(f'fill {words(*box())} {what()} {how}')
        elif k == 'clone':
            how = rng.choice(['', 'strict ']) + rng.choice(['', 'replace', 'masked', f'filtered {sort()}'])
            if how.strip() not in ('', 'strict'):
                how += rng.choice(['', ' force', ' force', ' move', ' normal'])
            out.append(f'clone {words(*box(4))} {words(at(5, 3))} {how}')
        elif k == 'fillbiome':
            only = rng.choice(['', '', f'replace {rng.choice(BIOMES[:2] + ["#minecraft:is_overworld", "#minecraft:is_nether"])}'])
            out.append(f'fillbiome {words(*box(7, 5))} {rng.choice(BIOMES)} {only}')
        elif k == 'item':
            out.append(f'item replace block {words(at())} container.0 with {rng.choice(["stone 64", "air", "diamond_sword"])}')
        else:
            out.append(f'data {rng.choice(["merge", "modify"])} block {words(at())} ')
            out[-1] += rng.choice(['{Items:[{Slot:0b,id:"stone",count:32}]}', '{CustomName:"x"}']) if 'merge' in out[-1] else 'Items set value []'
    return [c.strip() for c in out]


def case(seed, i):
    """The chunk of a case, the blocks that are there before, the template and the commands that lay it."""
    rng = random.Random(seed * 1000 + i)
    cx, cz = i % 8 * SPACE, (seed * 64 + i // 8) * SPACE + int(os.environ.get('FURTHER', 0))
    some = rng.sample(BLOCKS, rng.randint(3, 10))
    before = [f'setblock {cx * 16 + x} {y} {cz * 16 + z} {rng.choice(some)} strict'
              for x in range(3, 12) for z in range(3, 12) for y in range(Y - 1, Y + 5) if rng.random() < .35]
    if os.environ.get('KIND') == 'commands':
        return (cx, cz), before, None, commands(rng, cx * 16 + 3, cz * 16 + 3, some + rng.sample(BLOCKS, 3))
    turned = rng.choice(['none', '180', 'clockwise_90', 'counterclockwise_90']), rng.choice(['none', 'front_back', 'left_right'])
    line = f'place template fuzz:s{seed}_{i} {cx * 16 + rng.randint(5, 8)} {Y} {cz * 16 + rng.randint(5, 8)} {" ".join(turned)} {rng.choice([1, 1, 0.6])} {rng.randint(1, 99)}'
    return (cx, cz), before, template(rng, 4189), [line + rng.choice(['', '', ' strict'])]


def pack(cases, seed):
    out = io.BytesIO()
    with zipfile.ZipFile(out, 'w') as z:
        z.writestr('pack.mcmeta', json.dumps({'pack': {'description': 'template_fuzz.py', 'min_format': 48, 'max_format': 1000, 'pack_format': 1000, 'supported_formats': [48, 1000]}}))
        for i, (_, before, t, _) in cases.items():
            z.writestr(f'data/fuzz/function/s{seed}_{i}.mcfunction', '\n'.join(before))
            if t:
                z.writestr(f'data/fuzz/structure/s{seed}_{i}.nbt', gzip.compress(b'\x0a\0\0' + tag(t)[1]))
    return out.getvalue()


def said(b):
    """What a block entity says beyond what every new one does."""
    def plain(k, v):
        return k in LOW or k in ('LastExecution', 'server_data') or PLAIN.get(k) == v or v in (0, [], {}, [0, 0, 0, 0]) or k in ('front_text', 'back_text')
    out = {k: v for k, v in b.items() if not plain(k, v)}
    if 'listener' in out:
        # (The time of a vibration is that of the server.)
        event = out.pop('listener').get('selector', {}).get('event')
        if event:
            out['hears'] = {k: v for k, v in event.items() if k != 'source'}
    return json.dumps(out, sort_keys=True, default=str)


def look(d, at, cache, things_too):
    """Everything of a chunk that is compared: {(what, where): value}. (What lies about flies at random and may land in fire.)"""
    region = W.region_dir(d, 'minecraft:overworld')
    out, c = {}, W.chunk(region, *at, cache)
    if c is None:
        return None
    for s in c['sections']:
        if 'block_states' in s:
            ids = W.paletted(s['block_states'], 4096, 4)
            for j in (ids != W.gid('air')).nonzero()[0].tolist():
                out['block', at[0] * 16 + j % 16, s['Y'] * 16 + j // 256, at[1] * 16 + j // 16 % 16] = W.LIST[ids[j]]
        if 'biomes' in s:
            ids = W.paletted(s['biomes'], 64, 1)
            for j in (ids != ids[0]).nonzero()[0].tolist():
                out['biome', at[0] * 16 + j % 4 * 4, s['Y'] * 16 + j // 16 * 4, at[1] * 16 + j // 4 % 4 * 4] = W.LIST[ids[j]]
            out['biome', at[0] * 16, s['Y'] * 16, at[1] * 16] = W.LIST[ids[0]]
    for k in ('block_ticks', 'fluid_ticks'):
        for t in c.get(k, []):
            out[k, t['x'], t['y'], t['z'], t['i']] = t['t'], t['p']
    for b in c.get('block_entities', []):
        if 'triggered=true' in out.get(('block', b['x'], b['y'], b['z']), ''):
            b.pop('triggered', None)  # (A new crafter goes by its block.)
        out['data', b['x'], b['y'], b['z']] = said(b)
    things = collections.Counter()
    for e in (things_too and W.chunk(region[:-len('region')] + 'entities', *at, cache) or {}).get('Entities', []):
        item = e.get('Item', {})
        if item.get('id') not in CHANCE:
            things[e['id'], item.get('id')] += item.get('count', 1)
    # (How much experience an ore holds is chance, and so into how many orbs it goes.)
    out.update({('thing', *k): 'some' if 'orb' in k[0] else n for k, n in things.items()})
    return out


def wait_for(con, chunks):
    """Until all of these chunks can be written to."""
    for k in con:
        for x, z in chunks:
            end = time.time() + 60
            while 'passed' not in k.cmd(f'execute if loaded {x * 16} 0 {z * 16}') and time.time() < end:
                time.sleep(.1)


def main():
    ports, password, dirs = sys.argv[1:3], sys.argv[3], sys.argv[4:6]
    n, seed = (int(v) for v in (sys.argv[6:] + ['40', '1'][len(sys.argv) - 6:]))
    only, steps, wide = os.environ.get('ONLY'), int(os.environ.get('STEPS', 40)), int(os.environ.get('WIDE', 170))
    con = [Rcon(int(p.rpartition(':')[2]), password) for p in ports]

    def both(c, quiet=False):
        a, b = (k.cmd(c) for k in con)
        if a != b and not quiet:
            print(f'ANSWER to {c[:100]}: {a[:wide]} | {b[:wide]}')

    cases = {i: case(seed, i) for i in range(n) if not only or str(i) in only.split(',')}
    made = pack(cases, seed)
    for d in dirs:
        open(f'{d}/world/datapacks/template_fuzz.zip', 'wb').write(made)
    for c in ('tick freeze', 'gamerule random_tick_speed 0', 'gamerule spawn_mobs false', DROPS, DROPS.replace('block', 'entity'), 'reload', 'datapack enable "file/template_fuzz.zip"', 'forceload remove all'):
        both(c, True)
    # (What happens each second, such as the wait of a sulfur spring, goes by the age of the world.)
    ages = [int(re.search(r'\d+', k.cmd('time query gametime'))[0]) for k in con]
    if late := (ages[1] - ages[0]) % 40:
        con[0].cmd(f'tick step {late}')
        time.sleep(late / 20 + .5)
    for z in sorted({at[1] for at, _, _, _ in cases.values()}):
        both(f'forceload add 0 {z * 16} {8 * SPACE * 16 - 1} {z * 16 + SPACE * 16 - 1}')
    wait_for(con, [at for at, _, _, _ in cases.values()])
    for i, (_, _, _, lines) in cases.items():
        both(f'function fuzz:s{seed}_{i}', True)
        for line in lines:
            both(line)
    bad, seen = set(), 0
    for what in ['at once'] + [f'{steps} ticks later'] * (steps > 0):
        if what != 'at once':
            for c in ('execute as @e[type=item] at @s run tp ~ ~500 ~', 'kill @e[type=experience_orb]', 'gamerule block_drops false', 'gamerule entity_drops false'):  # (Things fly at random onto wires and leaves.)
                both(c, True)
            both(f'tick step {steps}', True)
            time.sleep(steps / 20 + 1.5)
            for (cx, cz), _, _, _ in cases.values():  # (Vanilla does not save a chunk only because a tick is over.)
                both(f'setblock {cx * 16} 40 {cz * 16} barrier', True)
        both('save-all flush', True)
        time.sleep(1.5)
        caches = {}, {}
        for i, (at, _, _, lines) in cases.items():
            a, b = (look(d, at, c, what == 'at once') for d, c in zip(dirs, caches))
            if a is None or b is None:
                print(f'case {i}: chunk {at} is not there')
                bad.add(i)
                continue
            seen += len(a)
            wrong = sorted((k for k in set(a) | set(b) if a.get(k) != b.get(k)), key=str)
            if wrong and i not in bad:
                bad.add(i)
                print(f'## {i} {what}:', *lines, sep='\n   ')
                print(f'   {len(wrong)} differ')
                for k in wrong[:8]:
                    print('  ', *k, ':', str(a.get(k))[:wide], '|', str(b.get(k))[:wide])
    print(f'seed {seed}: {len(cases)} cases, {len(bad)} differ ({", ".join(map(str, sorted(bad)))}); {seen} things looked at')


if __name__ == '__main__':
    main()
