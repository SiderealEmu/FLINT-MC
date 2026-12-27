#!/usr/bin/env python3
"""Items shot out of dispensers and droppers at blocks, on a vanilla server and on Flint: any item
that does something of its own, any block in any state in front, something under it and around it.

  dispense_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]
  ONLY=bucket,shears dispense_fuzz.py ...       (only these items)
  OWN=place_block,shoot_projectile ...          (behaviour lists on the item itself, beginning with one of
                                                these; OWN=all: any)

Both servers: a superflat world that does not pause when empty. No player is needed. A round is
about 1,000 closed boxes of bedrock; in each a dispenser goes off once. Two ticks later the blocks
of every box, what the containers hold and what came into being are compared. Not compared: where
things are and how they fly (dice), nor what rolls dice as it comes (a mob's looks).
"""
import json
import os
import random
import re
import struct
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import block_fuzz
from block_fuzz import Blocks, Side, tidy
from mob_sweep import snbt
from vanilla_run import Chunk, Rcon, nbt

CHUNKS, ACROSS, LAYERS, PITCH, FLOOR = 8, 3, 14, 5, 96
AGAIN = 5
CELLS = CHUNKS * ACROSS * ACROSS * LAYERS
WAYS = {'east': (1, 0, 0), 'west': (-1, 0, 0), 'south': (0, 0, 1), 'north': (0, 0, -1), 'up': (0, 1, 0), 'down': (0, -1, 0)}
# What a dispenser does something with, and what is like it.
ITEMS = '''bucket bucket bucket water_bucket water_bucket lava_bucket lava_bucket powder_snow_bucket cod_bucket pufferfish_bucket axolotl_bucket tadpole_bucket
glass_bottle glass_bottle glass_bottle potion potion potion splash_potion lingering_potion experience_bottle bone_meal bone_meal bone_meal bone_meal
flint_and_steel flint_and_steel flint_and_steel fire_charge fire_charge shears shears shears honeycomb honeycomb honeycomb glowstone glowstone brush
tnt minecart chest_minecart hopper_minecart furnace_minecart tnt_minecart command_block_minecart oak_boat oak_boat birch_chest_boat bamboo_raft armor_stand armor_stand
arrow spectral_arrow tipped_arrow egg blue_egg snowball ice_ball wind_charge firework_rocket trident carved_pumpkin carved_pumpkin wither_skeleton_skull wither_skeleton_skull
creeper_head jack_o_lantern skeleton_skull shulker_box shulker_box red_shulker_box chest ender_chest iron_helmet elytra white_carpet red_harness saddle shield totem_of_undying
iron_axe iron_shovel iron_hoe iron_pickaxe diamond_sword stick dirt bee_spawn_egg pig_spawn_egg squid_spawn_egg shulker_spawn_egg
written_book music_disc_13 wheat_seeds ender_pearl goat_horn sponge sulfur_cube_bucket debug_stick ghast_spawn_egg'''.split()
MORE = {
    'potion': ['potion_contents:{potion:water}', 'potion_contents:{potion:water}', 'potion_contents:{potion:swiftness}', ''],
    'tipped_arrow': ['potion_contents:{potion:poison}'],
    'flint_and_steel': ['', '', 'damage:63', 'unbreakable:{}'], 'shears': ['', '', 'damage:237', 'unbreakable:{}'], 'brush': ['', 'damage:63'],
    'shulker_box': ['', 'container:[{slot:3,item:{id:stone,count:5}}],custom_name:"Mine"'],
    'chest': ['', 'container:[{slot:3,item:{id:stone,count:5}}]'],
    'armor_stand': ['', 'custom_name:"Stand"', 'entity_data:{id:armor_stand,Small:1b}'],
    'oak_boat': ['', 'custom_name:"Boat"'], 'minecart': ['', 'custom_name:"Cart"'],
    'firework_rocket': ['', 'fireworks:{flight_duration:2,explosions:[{shape:star,colors:[I;255]}]}'],
    'stick': ['', '', 'equippable:{slot:head}', 'dispense_behavior:shears', 'dispense_behavior:{type:"no_such"}'],
}
DAMAGEABLE = {'iron_helmet', 'elytra', 'flint_and_steel', 'shears', 'brush', 'trident', 'iron_axe', 'iron_shovel', 'iron_hoe', 'iron_pickaxe', 'diamond_sword', 'shield'}
SINGLE = DAMAGEABLE | {'oak_boat', 'birch_chest_boat', 'bamboo_raft', 'saddle', 'totem_of_undying', 'shulker_box', 'red_shulker_box', 'music_disc_13', 'goat_horn', 'potion', 'splash_potion', 'lingering_potion', 'debug_stick'}
# What such items are for.
FRONT = '''water water water lava lava powder_snow air air air cauldron water_cauldron water_cauldron lava_cauldron powder_snow_cauldron fire soul_fire campfire soul_campfire candle red_candle
candle_cake beehive beehive bee_nest bee_nest tnt grass_block dirt stone farmland wheat carrots melon_stem oak_sapling oak_leaves mangrove_leaves mangrove_propagule azalea
respawn_anchor respawn_anchor copper_block exposed_copper waxed_copper_block copper_chest copper_door copper_bulb copper_trapdoor lightning_rod copper_lantern copper_bars copper_chain copper_golem_statue
oak_sign oak_hanging_sign oak_log pumpkin carved_pumpkin rail powered_rail detector_rail bubble_column kelp seagrass tall_seagrass sea_pickle sugar_cane cactus bamboo bamboo_sapling
moss_block rooted_dirt netherrack crimson_nylium warped_nylium crimson_fungus glow_lichen big_dripleaf small_dripleaf cave_vines cave_vines_plant sweet_berry_bush cocoa tall_grass sunflower
short_grass fern pink_petals wildflowers leaf_litter bush firefly_bush hanging_moss pale_hanging_moss pale_moss_block mud packed_mud dirt_path coarse_dirt podzol soul_sand obsidian crying_obsidian
chest trapped_chest barrel hopper furnace dispenser shulker_box composter jukebox chiseled_bookshelf decorated_pot lectern crafter brewing_stand ender_chest shelf oak_shelf
snow_block iron_block white_wool oak_slab oak_stairs oak_fence glass iron_bars ladder torch redstone_wire tripwire sponge wet_sponge ice frosted_ice snow slime_block honey_block
flower_pot vine twisting_vines weeping_vines tube_coral tube_coral_block nether_wart sculk_vein attached_pumpkin_stem pitcher_crop torchflower_crop brown_mushroom end_rod scaffolding'''.split()
UNDER = 'stone stone dirt grass_block farmland sand water lava soul_sand mud moss_block netherrack warped_nylium end_stone obsidian oak_fence hopper rail snow_block iron_block magma_block oak_log air air'.split()
GONE = {'UUID', 'Pos', 'Motion', 'Rotation', 'Age', 'OnGround', 'fall_distance', 'Air', 'Fire', 'PortalCooldown', 'Invulnerable', 'Tags', 'HurtTime', 'DeathTime', 'HurtByTimestamp',
        'attributes', 'Health', 'Brain', 'inGround', 'shake', 'life', 'LifeTime', 'Life', 'last_hurt_by', 'fuse', 'inBlockState', 'cooldown', 'HasVisualFire', 'home_pos', 'in_ground_time', 'TicksFrozen'}


# What a behaviour of a list on the item itself is meant for: the items, and what is in front.
FIT = {
    'brush_armadillo': 'brush stick', 'charge_respawn_anchor': 'glowstone stick', 'convert_to_mud': 'potion stick', 'drop_item': 'stone stick',
    'empty_bucket': 'water_bucket lava_bucket powder_snow_bucket cod_bucket axolotl_bucket bucket stick', 'equip': 'iron_helmet elytra shield saddle carved_pumpkin stick',
    'equip_chest': 'chest stick', 'equip_sulfur_cube': 'tnt stone stick', 'fill_bottle': 'glass_bottle stick', 'fill_bucket': 'bucket stick glass_bottle',
    'grow_plant': 'bone_meal stick', 'ignite': 'flint_and_steel fire_charge stick', 'insert_into_container': 'stone shulker_box iron_axe', 'place_armor_stand': 'armor_stand stick',
    'place_block': '', 'place_boat': 'oak_boat birch_chest_boat bamboo_raft stick', 'place_minecart': 'minecart chest_minecart tnt_minecart stick', 'shear': 'shears stick',
    'shoot_projectile': 'arrow spectral_arrow snowball egg fire_charge wind_charge experience_bottle trident splash_potion stick', 'spawn_mob': 'pig_spawn_egg bee_spawn_egg stick',
    'spawn_golem_from_carved_pumpkin': 'carved_pumpkin jack_o_lantern stick', 'spawn_tnt': 'tnt stick', 'spawn_wither_from_wither_skeleton_skull': 'wither_skeleton_skull stick',
    'transform_block': 'honeycomb iron_axe iron_shovel iron_hoe stick',
}
BEFORE = {
    'grow_plant': 'wheat oak_sapling grass_block moss_block', 'fill_bucket': 'water lava powder_snow', 'ignite': 'campfire tnt candle air', 'place_boat': 'water air',
    'place_minecart': 'rail powered_rail air', 'transform_block': 'oak_log copper_block dirt grass_block rooted_dirt waxed_copper_block', 'convert_to_mud': 'dirt rooted_dirt',
    'place_block': 'air air air air water short_grass snow fire', 'shoot_projectile': 'air', 'spawn_mob': 'air water stone', 'charge_respawn_anchor': 'respawn_anchor',
    'insert_into_container': 'chest barrel hopper composter furnace',
}
NAMED = ['entity_data:{id:oak_boat}', 'entity_data:{id:cherry_chest_boat,CustomName:"hi"}', 'entity_data:{id:hopper_minecart,CustomName:"hi"}', 'entity_data:{id:pig,CustomName:"hi"}',
         'entity_data:{id:tnt_minecart}', '"!entity_data":{}']


def behaviour(r, kind):
    d = {'type': kind}
    if kind == 'shoot_projectile':
        d.update(power=r.choice([0, 0.5, 3]), uncertainty=0, scale=r.choice([0, 0.7, 1]), offset=[r.choice([0, 0.3]), r.choice([0, 0.1]), 0])
        if r.random() < 0.5: d['sound'] = {'sound': r.choice(['entity.pig.ambient', {'sound_id': 'my:own', 'range': 3}]), 'volume': 1, 'pitch': r.choice([1, {'type': 'constant', 'value': 0.5}])}
    if kind == 'transform_block': d['transformer'] = r.choice(os.environ.get('TRANSFORMERS', 'honeycomb,axe,shovel,hoe').split(','))
    return d


class Cell:
    """One dispenser and what is in front of it."""
    def __init__(self, blocks, r):
        self.way = r.choice(list(WAYS) + ['east', 'west'])
        self.kind = 'dropper' if r.random() < 0.12 else 'dispenser'
        item = r.choice(os.environ['ONLY'].split(',') if 'ONLY' in os.environ else ITEMS)
        extra = r.choice(MORE.get(item, ['']))
        first = None
        if 'OWN' in os.environ:
            first = r.choice(list(FIT) if os.environ['OWN'] == 'all' else os.environ['OWN'].split(','))
            if 'ONLY' not in os.environ: item = r.choice(FIT[first].split() or blocks.items) if r.random() < 0.9 else r.choice(ITEMS)
            extra = [r.choice(MORE.get(item, ['']))]
            if first in ('place_boat', 'place_minecart', 'spawn_mob') and r.random() < 0.4: extra = [r.choice(NAMED)]
            steps = [first] + [r.choice(list(FIT)) for _ in range(r.choice([0, 0, 1, 2]))] + ['drop_item'] * (r.random() < 0.7)
            extra = ','.join([x for x in extra if x and 'dispense_behavior' not in x] + ['dispense_behavior:' + json.dumps([behaviour(r, s) for s in steps])])
            self.kind = 'dispenser'
        count = 1 if item in SINGLE or 'OWN' in os.environ and blocks.most(item) == 1 else r.choice([1, 1, 2])
        self.item = f'{{id:{item},count:{count}' + (f',components:{{{extra}}}' if extra else '') + '}'
        front = blocks.pick(r, r.choice(FRONT), r.random() < 0.4) if r.random() < 0.8 else blocks.pick(r, r.choice(blocks.names), r.random() < 0.3)
        if first in BEFORE and r.random() < 0.8: front = blocks.pick(r, r.choice(BEFORE[first].split()), r.random() < 0.4)
        self.data = ''
        if r.random() < 0.3 and re.match('chest|barrel|hopper|dispenser|trapped|shulker_box', front): self.data = '{Items:[{Slot:0b,id:stone,count:3}]}'
        self.blocks = {(2, 1, 2): blocks.pick(r, r.choice(UNDER), True)}
        for _ in range(r.choice([0, 0, 1, 2, 4])):
            at = tuple(r.choice([1, 2, 3]) for _ in range(3))
            self.blocks[at] = blocks.pick(r, r.choice(FRONT + UNDER), True)
        if item in ('carved_pumpkin', 'wither_skeleton_skull', 'jack_o_lantern') and r.random() < 0.8:
            body, wide = r.choice([('snow_block', 0), ('iron_block', 1), ('soul_sand', 1), ('soul_soil', 1), ('copper_block', 0), ('weathered_copper', 0)])
            front, self.way, self.data = 'air', r.choice(['east', 'down']), ''
            top = 1 if body == 'copper_block' else 2
            self.blocks = {}
            self.up = 1
            self.blocks[2, 2, 2] = self.blocks[2, 1, 2] = body
            if wide: self.blocks[2, 2, 1] = self.blocks[2, 2, 3] = body
            if item == 'wither_skeleton_skull' and wide: self.blocks[2, 3, 1] = self.blocks[2, 3, 3] = r.choice(['wither_skeleton_skull', 'wither_skeleton_skull', 'air'])
        else:
            self.up = 0
        self.front = front

    def lines(self, at):
        """The commands that build it, and the one that sets it off."""
        d = WAYS[self.way]
        def cell(p): return ' '.join(str(a + b) for a, b in zip(at, p))
        target = (2, 2 + self.up, 2)
        gun = tuple(t - s for t, s in zip(target, d))
        power = tuple(t - 2 * s for t, s in zip(target, d))
        out = [f'setblock {cell(p)} {b} strict' for p, b in self.blocks.items() if p not in (target, gun)]
        out += [f'setblock {cell(target)} {self.front}{self.data} strict', f'setblock {cell(power)} stone strict', f'setblock {cell(gun)} {self.kind}[facing={self.way}]{{Items:[{{Slot:4b,{self.item[1:]}]}} strict']
        return out, f'setblock {cell(power)} redstone_block'

    def __str__(self):
        around = ', '.join(f'{b} at {" ".join(map(str, p))}' for p, b in self.blocks.items())
        return f'{self.kind} {self.way} {self.item} at {self.front}{self.data} (2 {2 + self.up} 2); {around}'


def corner(k):
    chunk, k = divmod(k, ACROSS * ACROSS * LAYERS)
    layer, k = divmod(k, ACROSS * ACROSS)
    return (chunk * 16 + k % ACROSS * PITCH, FLOOR + layer * PITCH, 16 + k // ACROSS * PITCH)


def build(side, cells):
    first, last = [], []
    for c in range(CHUNKS):
        for y in range(0, LAYERS * PITCH, 40):
            first.append(f'fill {c * 16} {FLOOR + y} 16 {c * 16 + 14} {FLOOR + min(y + 40, LAYERS * PITCH) - 1} 30 bedrock strict')
    for k, cell in enumerate(cells):
        x, y, z = corner(k)
        if cell is None: continue
        first.append(f'fill {x + 1} {y + 1} {z + 1} {x + 3} {y + 3} {z + 3} air strict')
        a, b = cell.lines((x, y, z))
        first += a
        last.append(b)
    for name, lines in (('d0', first), ('d1', last)):
        with open(os.path.join(side.pack, f'{name}.mcfunction'), 'w') as f: f.write('\n'.join(lines) + '\n')


# (Block entities that nothing was done to: Flint writes less down.)
NOISE = ('x', 'y', 'z', 'keepPacked', 'CookingTimes', 'CookingTotalTimes', 'front_text', 'back_text', 'triggered', 'last_interacted_slot', 'listener', 'countdown', 'server_data')
NOTHING = ('0', '0.0', '1.0', [], {}, None)


def plain(v):
    """Without the names' `minecraft:` and the letters of numbers."""
    if isinstance(v, dict): return {k.replace('minecraft:', ''): plain(x) for k, x in sorted(v.items())}
    if isinstance(v, list): return [plain(x) for x in v]
    return str(v).replace('minecraft:', '')


def born(side):
    """What came into being, by the box it is in: (name, data)."""
    out = {}
    said = side.rcon.cmd('execute as @e[type=!player] run data get entity @s').split(' has the following entity data: ')
    for before, now in zip(said, said[1:]):
        data = snbt(now[:now.rindex('}') + 1])
        x, y, z = (float(p.rstrip('d')) for p in data['Pos'])
        k = (int(x // 16) * LAYERS + int((y - FLOOR) // PITCH)) * ACROSS * ACROSS + int((z - 16) // PITCH) * ACROSS + int(x % 16 // PITCH)
        out.setdefault(k, []).append((before[before.rfind('}') + 1:].strip(), data))
    return out


def short(name, data):
    data = plain(data)
    if name == 'Experience Orb': return [name]
    if 'Brain' in data and 'ShowArms' not in data and 'Small' not in data:
        return [name, {k: data.get(k) for k in ('CustomName', 'FromBucket', 'Invul', 'PersistenceRequired', 'PlayerCreated')}]
    return [name, {k: v for k, v in data.items() if k not in GONE and v not in NOTHING}]


def read(side):
    """Every box: blocks, containers, entities."""
    side.rcon.cmd('save-all flush')
    out, files = [], {}
    chunks = []
    for c in range(CHUNKS):
        name = f'r.{c >> 5}.0.mca'
        if name not in files:
            with open(os.path.join(side.region, name), 'rb') as f: files[name] = f.read()
        data = files[name]
        off = struct.unpack_from('>I', data, ((c & 31) + 32) * 4)[0]
        n, how = struct.unpack_from('>IB', data, (off >> 8) * 4096)
        raw = data[(off >> 8) * 4096 + 5:(off >> 8) * 4096 + 4 + n]
        root = nbt(zlib.decompress(raw) if how == 2 else raw, 3, 10)[0]
        chunk = Chunk(root)
        chunk.data = {(b['x'], b['y'], b['z']): {k: v for k, v in b.items() if k not in NOISE} for b in root.get('block_entities', [])}
        chunks.append(chunk)
    there = born(side)
    for k in range(CELLS):
        x0, y0, z0 = corner(k)
        c = chunks[x0 >> 4]
        cell = {}
        for y in range(5):
            for z in range(5):
                for x in range(5):
                    at = (x0 + x, y0 + y, z0 + z)
                    b = tidy(c.get(*at).replace('minecraft:', ''))
                    if b == 'bedrock': continue
                    cell[x, y, z] = b
                    if at in c.data: cell[x, y, z, 'data'] = json.dumps({k: v for k, v in plain(c.data[at]).items() if v not in NOTHING}, sort_keys=True)
        for i, e in enumerate(sorted({json.dumps(short(*e), sort_keys=True) for e in there.get(k, [])})): cell['entity', i] = e
        out.append(cell)
    return out


def play(sides, cells):
    got = []
    for s in sides:
        build(s, cells)
        s.rcon.cmd('reload')
        s.rcon.cmd(f'forceload add 0 16 {CHUNKS * 16 - 1} 31')
        for c in range(CHUNKS):
            for _ in range(1000):
                if 'passed' in s.rcon.cmd(f'execute if loaded {c * 16} 100 16'): break
        s.rcon.cmd('kill @e[type=!player]')
        s.rcon.cmd('function b:d0')
        s.rcon.cmd('kill @e[type=!player]')
        s.rcon.cmd('function b:d1')
        s.step(5)
        got.append(read(s))
    return got


def main():
    ports, password, reports, worlds = sys.argv[1:3], sys.argv[3], sys.argv[4], sys.argv[5:7]
    rounds, seed = (int(sys.argv[i]) if len(sys.argv) > i else d for i, d in ((7, 1), (8, 1)))
    block_fuzz.OUT = ('command_block', 'structure_', 'jigsaw', 'test_', 'spawner', 'vault', 'moving_piston', 'end_gateway', 'end_portal', 'nether_portal')
    blocks = Blocks(reports)
    components = os.path.join(reports, 'minecraft', 'components', 'item')
    sizes = {n[:-5]: json.load(open(os.path.join(components, n)))['components'].get('minecraft:max_stack_size', 1) for n in os.listdir(components)}
    # (The blocks whose item has another name; a stalactite without a player is an error in vanilla.)
    seeds = ['redstone', 'string', 'wheat_seeds', 'melon_seeds', 'sweet_berries', 'cocoa_beans', 'carrot', 'nether_wart', 'powder_snow_bucket', 'stick', 'apple']
    blocks.items = [n for n in blocks.names if n in sizes] + seeds * 5
    blocks.most = lambda item: sizes.get(item, 64)
    global FRONT
    FRONT = [n for n in FRONT if n in blocks.states]
    sides = [Side(p, password, w) for p, w in zip(ports, worlds)]
    total = turned = 0
    for n in range(seed, seed + rounds):
        cells = [Cell(blocks, random.Random(n * 100000 + k)) for k in range(CELLS)]
        got = play(sides, cells)
        turned += sum(a.get((2, 2 + c.up, 2), 'air').split('[')[0] != c.front.split('[')[0] for c, a in zip(cells, got[0]))
        left = {k: ([a], [b]) for k, (a, b) in enumerate(zip(*got)) if a != b}
        # (What throws dice comes out alike sooner or later.)
        for _ in range(AGAIN):
            if not left: break
            again = play(sides, [c if k in left else None for k, c in enumerate(cells)])
            for k in list(left):
                for some, now in zip(left[k], again): some.append(now[k])
                if any(a in left[k][1] for a in left[k][0]): del left[k]
        for k, (some, others) in left.items():
            total += 1
            a, b = some[0], others[0]
            print(f'{n}/{k}: {cells[k]}')
            for at in sorted(set(a) | set(b), key=str):
                if a.get(at) != b.get(at): print(f'    {" ".join(map(str, at))}: vanilla {str(a.get(at))[:300]}\n{" " * (6 + len(" ".join(map(str, at))))}flint   {str(b.get(at))[:300]}')
        sys.stdout.flush()
    for s in sides: s.rcon.cmd('kill @e[type=!player]')
    print(f'{rounds * CELLS} boxes ({turned} with another block in front), {total} differ')


if __name__ == '__main__':
    main()
