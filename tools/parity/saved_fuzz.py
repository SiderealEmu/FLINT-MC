#!/usr/bin/env python3
"""What structure blocks save and place again, on a vanilla server and on Flint: random blocks with data
and entities among and beside each other are put down by commands, saved by a structure block that gets power,
and placed once more, turned and mirrored. Blocks, their data, scheduled ticks and entities of both places
have to be the same.

  python3 tools/parity/saved_fuzz.py VANILLA:RCON FLINT:RCON PASSWORD VANILLA_DIR FLINT_DIR [cases] [seed]

Both worlds are flat with the same seed; time stands still in them. ONLY=3,17 plays only these cases, WIDE=300
shows more of each difference, FURTHER=8 goes that many chunks further (nothing is cleared away), ALL as in
template_fuzz.py.
"""
import collections
import json
import os
import random
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
import template_fuzz as T
import world_packs as W
from vanilla_run import Rcon

DATA = '''chest{Items:[{Slot:3b,id:"diamond",count:2}],CustomName:"x"}
barrel{LootTable:"minecraft:chests/igloo_chest",LootTableSeed:5L}
oak_sign{front_text:{messages:["a",{text:"b",color:"red"},"",""]}}
furnace{cooking_time_spent:3s,Items:[{Slot:0b,id:"raw_iron",count:2}]}
jigsaw{name:"a:b",pool:"c:d"}
command_block{Command:"say hi",auto:1b}
decorated_pot{sherds:["brick","angler_pottery_sherd","brick","brick"]}
skeleton_skull
spawner{SpawnData:{entity:{id:"pig"}}}
lectern[has_book=true]{Book:{id:"writable_book",count:1},Page:0}
white_banner{patterns:[{pattern:"cross",color:"red"}]}
beehive[honey_level=3]
beehive{bees:[{entity_data:{id:"bee",NoAI:1b},ticks_in_hive:5,min_ticks_in_hive:600}]}
campfire{Items:[{Slot:1b,id:"beef",count:1}]}
structure_void
suspicious_sand{item:{id:"stick",count:1}}
chiseled_bookshelf[slot_0_occupied=true]{Items:[{Slot:0b,id:"book",count:1}]}
structure_block[mode=data]{mode:"DATA",metadata:"hey"}
copper_golem_statue
oak_shelf
oak_shelf{Items:[{Slot:1b,id:"stick",count:1}]}
sculk_catalyst
fire
water
lava'''.split('\n')
THINGS = '''armor_stand{NoGravity:1b,ShowArms:1b}
item{Item:{id:"stone",count:3},NoGravity:1b}
pig{NoAI:1b,Age:-100}
pig{NoAI:1b,Passengers:[{id:"chicken",NoAI:1b}]}
minecart{Passengers:[{id:"villager",NoAI:1b}]}
oak_boat
oak_chest_boat{Items:[{Slot:0b,id:"stone"}]}
block_display{block_state:{Name:"stone"}}
item_display{item:{id:"stone"}}
text_display{text:"hi"}
interaction{width:2f,height:1f}
villager{NoAI:1b,VillagerData:{profession:"farmer",level:2,type:"desert"}}
shulker{NoAI:1b,AttachFace:2b}
slime{NoAI:1b,Size:2}
bee{NoAI:1b}
end_crystal
marker{data:{a:1}}
arrow{NoGravity:1b,inGround:1b}
experience_orb{Value:3,NoGravity:1b}
item_frame{Facing:1b,Fixed:1b,Item:{id:"map"}}
glow_item_frame{Facing:3b,Fixed:1b,ItemRotation:3b}
painting{variant:"kebab"}
painting{variant:"bust",facing:1b}
painting{variant:"wanderer",facing:2b}
painting{variant:"creebet",facing:3b}'''.split('\n') + [f'item_frame{{Facing:{i}b,Fixed:1b,Item:{{id:"stick"}}}}' for i in range(6)]
LOW = -58
# Fields that go with time or that no two servers have alike.
OWN = 'UUID', 'Age', 'Air', 'OnGround', 'fall_distance'


def case(seed, i):
    """The chunk of a case, what puts it down and saves it, and the command that places it again a chunk further."""
    rng = random.Random(seed * 1000 + i)
    cx, cz = i % 8 * 2, (seed * 64 + i // 8) * 2 + 4096 + int(os.environ.get('FURTHER', 0))
    lo, size = (cx * 16 + 3, LOW, cz * 16 + 3), (rng.randint(1, 7), rng.randint(1, 5), rng.randint(1, 7))
    some = rng.sample(T.BLOCKS, rng.randint(2, 8)) + rng.sample(DATA, rng.randint(1, 4))
    lines = [f'setblock {lo[0] + x} {lo[1] + y} {lo[2] + z} {rng.choice(some)} strict'
             for x in range(size[0]) for z in range(size[2]) for y in range(size[1]) if rng.random() < .7]
    rng.shuffle(lines)
    for _ in range(rng.randint(0, 5)):
        kind, _, data = rng.choice(THINGS).partition('{')
        at = ' '.join(f'{a + rng.uniform(-.5, n + .5):.3f}' for a, n in zip(lo, size))
        lines.append(f'summon {kind} {at} {{{data or "}"}')
    x, y, z = lo[0] - 2, lo[1] + 6, lo[2] - 2
    lines.append(f'setblock {x} {y} {z} structure_block[mode=save]{{mode:"SAVE",name:"saved:s{seed}_{i}",posX:2,posY:-6,posZ:2,'
                 f'sizeX:{size[0]},sizeY:{size[1]},sizeZ:{size[2]},ignoreEntities:{rng.choice([0, 0, 0, 1])}b}}')
    lines.append(f'setblock {x} {y + 1} {z} redstone_block')
    turned = rng.choice(['none', '180', 'clockwise_90', 'counterclockwise_90']), rng.choice(['none', 'front_back', 'left_right'])
    again = f'place template saved:s{seed}_{i} {cx * 16 + 16 + rng.randint(6, 9)} {LOW} {cz * 16 + rng.randint(6, 9)} {" ".join(turned)} 1 7'
    return (cx, cz), lines, again + rng.choice(['', ' strict'])


def beings(d, at, cache):
    """The entities of a chunk by kind and place."""
    region = W.region_dir(d, 'minecraft:overworld')
    out = collections.defaultdict(list)
    for e in (W.chunk(region[:-len('region')] + 'entities', *at, cache) or {}).get('Entities', []):
        if e['id'] == 'minecraft:item' and not e.get('NoGravity'):
            if e['Item']['id'] not in T.CHANCE:
                out['dropped', e['Item']['id']] += [{}] * e['Item']['count']
            continue
        e = {k: v for k, v in e.items() if k not in OWN and (e['id'], k) != ('minecraft:tnt', 'Motion')}  # (Lit TNT hops at random.)
        e['attributes'] = sorted(a['id'] for a in e.get('attributes', []))
        if 'Passengers' in e:
            e['Passengers'] = [(p['id'], p['Pos']) for p in e['Passengers']]
        out[(e['id'], *(round(float(v), 2) for v in e['Pos']))].append(e)
    return out


def differences(a, b):
    """What two chunks have not alike, as (what, vanilla's, Flint's)."""
    (a, a_beings), (b, b_beings) = a, b
    for one in a, b:  # (When a fire looks around next is up to chance.)
        one.update({k: 'soon' for k in one if k[0] == 'block_ticks' and k[-1] == 'minecraft:fire'})
    for k in sorted((k for k in set(a) | set(b) if a.get(k) != b.get(k)), key=str):
        yield k, a.get(k), b.get(k)
    for k in sorted(set(a_beings) | set(b_beings), key=str):
        if len(a_beings[k]) != len(b_beings[k]):
            yield k, len(a_beings[k]), len(b_beings[k])
            continue
        for x, y in zip(a_beings[k], b_beings[k]):
            for f in sorted(set(x) | set(y)):
                if json.dumps(x.get(f), sort_keys=True, default=str) != json.dumps(y.get(f), sort_keys=True, default=str):
                    yield (*k, f), x.get(f), y.get(f)


def main():
    ports, password, dirs = sys.argv[1:3], sys.argv[3], sys.argv[4:6]
    n, seed = (int(v) for v in (sys.argv[6:] + ['40', '1'][len(sys.argv) - 6:]))
    only, wide = os.environ.get('ONLY'), int(os.environ.get('WIDE', 170))
    con = [Rcon(int(p.rpartition(':')[2]), password) for p in ports]

    def both(c, quiet=False):
        a, b = (k.cmd(c) for k in con)
        if a != b and not quiet:
            print(f'ANSWER to {c[:100]}: {a[:wide]} | {b[:wide]}')

    cases = {i: case(seed, i) for i in range(n) if not only or str(i) in only.split(',')}
    for d in dirs:
        pack = f'{d}/world/datapacks/saved_fuzz'
        os.makedirs(f'{pack}/data/saved/function', exist_ok=True)
        with open(f'{pack}/pack.mcmeta', 'w') as f:
            f.write('{"pack":{"description":"saved_fuzz.py","min_format":80,"max_format":1000}}')
        for i, (_, lines, _) in cases.items():
            with open(f'{pack}/data/saved/function/s{seed}_{i}.mcfunction', 'w') as f:
                f.write('\n'.join(lines))
    for c in ('tick freeze', 'gamerule random_tick_speed 0', 'gamerule spawn_mobs false', T.DROPS, T.DROPS.replace('block', 'entity'), 'reload', 'datapack enable "file/saved_fuzz"', 'forceload remove all'):
        both(c, True)
    for z in sorted({at[1] for at, _, _ in cases.values()}):
        both(f'forceload add 0 {z * 16} 255 {z * 16 + 31}')
    T.wait_for(con, [(x + i, z) for (x, z), _, _ in cases.values() for i in (0, 1)])
    for (cx, cz), _, _ in cases.values():  # (Flint does not save flat land in which nothing was done.)
        both(f'fill {cx * 16} 40 {cz * 16} {cx * 16 + 16} 40 {cz * 16} barrier')
    for i in cases:
        both(f'function saved:s{seed}_{i}')
    time.sleep(1)
    for _, _, again in cases.values():
        both(again)
    both('save-all flush', True)
    time.sleep(2)
    bad, seen = [], 0
    caches = [({}, {}) for _ in dirs]
    for i, ((cx, cz), _, again) in cases.items():
        wrong = []
        for at, name in (((cx, cz), 'saved'), ((cx + 1, cz), 'again')):
            a, b = ((T.look(d, at, c, False), beings(d, at, e)) for d, (c, e) in zip(dirs, caches))
            if a[0] is None or b[0] is None:
                wrong.append((name, 'chunk', a[0] is not None, b[0] is not None))
                continue
            seen += len(a[0]) + sum(map(len, a[1].values()))
            wrong += [(name, *w) for w in differences(a, b)]
        if wrong:
            bad.append(i)
            print(f'## {i}: {again}\n   {len(wrong)} differ')
            for name, what, x, y in wrong[:8]:
                print('  ', name, what, ':', str(x)[:wide], '|', str(y)[:wide])
    print(f'seed {seed}: {len(cases)} builds saved and placed again, {len(bad)} differ ({", ".join(map(str, bad))}); {seen} things looked at')


if __name__ == '__main__':
    main()
