#!/usr/bin/env python3
"""Right clicks at random by a player on a vanilla server and on Flint: any item, on any block in any
state, on any face and spot of it, from any direction, sneaking or not, in survival or creative.

  use_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]
  TRANSFORMERS=my:own,.. (tools that turn blocks into others by a data pack's own rules)
  STEPS=3 (so many clicks in every box, one after another, each with another item)
  DIG=1 (breaks the block instead, at one blow, with tools of all kinds)
  INTO=1 (blocks of all kinds, put where something soft or wet is)
  GRID=1 (each item that does something of its own on a block of each class, standing and sneaking: some 37 rounds from seed 0 on)
  ONLY=oak_slab,.. (items)  ON=candle,.. (blocks clicked)  OTHER=shield (other hand)  CASES=5,17 (only these boxes of the round)

Both servers: a superflat world that does not pause when empty, offline mode, spawn protection off
and in Flint `[anticheat] enabled = false` (it refuses clicks on a side the player cannot see), nobody
else there. A round is 756 closed boxes of bedrock with a few blocks in each; the player stands in the
middle with a long arm and clicks once in every box. The blocks of every box, what the player holds
afterwards and what came into being are compared. What differs is played again a few times: what rolls
dice comes out alike sooner or later.
What hangs or stands by where the head looks (signs, banners, torches, skulls, paintings) often comes out
another way on vanilla here, as if it went by an older look of this test player: Flint goes by the one sent.
"""
import json
import math
import os
import random
import re
import socket
import struct
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import block_fuzz
import dispense_fuzz as boxes
import javabot
from block_fuzz import Blocks, Side
from mob_sweep import snbt

boxes.CHUNKS = 6
boxes.CELLS = CELLS = 6 * 9 * 14
ME = 'Clicker'
STAND = (48.5, 131.0, 10.5)
# Things that do something of their own to blocks, and blocks that care where they are put.
ITEMS = '''iron_axe iron_axe iron_shovel iron_hoe shears honeycomb honeycomb bone_meal bone_meal bone_meal flint_and_steel flint_and_steel fire_charge bucket water_bucket lava_bucket
powder_snow_bucket glass_bottle potion potion glowstone brush ink_sac glow_ink_sac red_dye white_dye item_frame glow_item_frame painting armor_stand end_crystal oak_boat minecart chest_minecart
lead name_tag debug_stick ender_eye compass filled_map book writable_book written_book enchanted_book music_disc_13 firework_rocket pig_spawn_egg wheat_seeds carrot potato beetroot_seeds
melon_seeds pumpkin_seeds torchflower_seeds pitcher_pod nether_wart cocoa_beans sweet_berries glow_berries kelp seagrass sugar_cane cactus bamboo string redstone lily_pad
candle candle red_candle cake sea_pickle turtle_egg snow oak_slab oak_slab stone_slab oak_stairs oak_trapdoor oak_door iron_door oak_fence oak_fence_gate cobblestone_wall glass_pane iron_bars
ladder vine glow_lichen sculk_vein lever stone_button oak_button torch soul_torch redstone_torch lantern iron_chain end_rod lightning_rod rail powered_rail repeater comparator tripwire_hook hopper
piston observer dispenser chest trapped_chest barrel furnace crafter shulker_box ender_chest oak_sign oak_hanging_sign white_banner red_bed skeleton_skull player_head decorated_pot flower_pot
oak_log hay_block bone_block purpur_pillar pointed_dripstone sulfur_spike icicle big_dripleaf small_dripleaf dripstone_block pink_petals wildflowers leaf_litter scaffolding bell grindstone anvil stonecutter
oak_sapling azalea mangrove_propagule brown_mushroom crimson_fungus tall_grass sunflower fern short_grass dandelion wither_rose spore_blossom hanging_roots pale_hanging_moss weeping_vines twisting_vines
amethyst_cluster small_amethyst_bud tube_coral_fan tube_coral dead_tube_coral_fan chorus_flower chorus_plant campfire oak_shelf copper_golem_statue copper_chest creaking_heart resin_clump
oak_leaves sponge wet_sponge tnt carved_pumpkin wither_skeleton_skull sand structure_void light barrier moss_carpet pale_moss_carpet white_carpet jigsaw frogspawn firefly_bush cactus_flower
stick dirt stone diamond_sword air air air air air'''.split()
MORE = {'potion': ['potion_contents:{potion:water}'], 'debug_stick': ['', 'debug_stick_state:{oak_slab:"type"}'], 'light': ['', 'block_state:{level:"3"}'],
        'oak_slab': ['', '', '', 'block_state:{type:"top"}'], 'decorated_pot': ['', 'pot_decorations:[brick,angler_pottery_sherd,brick,brick]'], 'chest': ['', 'container:[{slot:3,item:{id:stone,count:5}}]'],
        'oak_sign': ['', 'block_entity_data:{id:sign,is_waxed:1b}'], 'copper_golem_statue': ['', 'block_state:{copper_golem_pose:"star"}'], 'candle': ['', '', 'block_state:{candles:"3"}']}
ON = boxes.FRONT + '''oak_slab oak_slab oak_slab stone_slab oak_stairs candle candle candle_cake cake cake repeater comparator lever oak_trapdoor oak_door oak_fence_gate stone_button note_block jukebox flower_pot
potted_dandelion daylight_detector lectern chiseled_bookshelf bell sea_pickle turtle_egg snow snow scaffolding vine glow_lichen sculk_vein big_dripleaf big_dripleaf_stem redstone_wire redstone_ore end_portal_frame
respawn_anchor composter cauldron water_cauldron oak_log oak_wood stripped_oak_log pumpkin suspicious_sand dragon_egg white_bed oak_hanging_sign oak_wall_sign player_head tnt rail redstone_torch pointed_dripstone sulfur_spike
wildflowers pink_petals leaf_litter bamboo cactus sugar_cane chorus_flower kelp seagrass light barrier structure_void creaking_heart resin_clump copper_golem_statue oak_shelf iron_chain lantern soul_lantern'''.split()
DIG = 'DIG' in os.environ
STEPS = int(os.environ.get('STEPS', 1))
AGAIN = int(os.environ.get('AGAIN', 8 if DIG else 4))
SILK, LUCK = 'enchantments={silk_touch:1}', 'enchantments={fortune:3}'
TOOLS = '''iron_pickaxe iron_pickaxe iron_pickaxe wooden_pickaxe stone_pickaxe netherite_pickaxe iron_axe iron_axe iron_shovel iron_shovel iron_hoe shears shears diamond_sword golden_pickaxe mace trident
stick brush air air air debug_stick oak_slab flint_and_steel fishing_rod'''.split()
# AIR=1: from within the box, aimed at a block or past it, as Java's second message of a click and Bedrock's own.
AIR = 'AIR' in os.environ
if AIR:
    ITEMS = '''bucket bucket bucket bucket water_bucket water_bucket lava_bucket powder_snow_bucket cod_bucket axolotl_bucket tadpole_bucket milk_bucket oak_boat oak_boat bamboo_raft oak_chest_boat lily_pad lily_pad
glass_bottle glass_bottle glass_bottle frogspawn frogspawn ender_eye ender_pearl snowball egg experience_bottle splash_potion wind_charge firework_rocket fishing_rod map writable_book goat_horn bundle iron_helmet elytra
apple crossbow bow trident spyglass shield brush pig_spawn_egg cod_spawn_egg minecart stone stick air'''.split()
# INTO=1: blocks of all kinds, put where something soft or wet is already.
INTO, SOFT = 'INTO' in os.environ, '''water water water water lava lava snow snow short_grass fern tall_grass large_fern dead_bush seagrass tall_seagrass kelp kelp_plant fire soul_fire vine glow_lichen
sculk_vein resin_clump light structure_void bubble_column leaf_litter crimson_roots warped_roots nether_sprouts hanging_roots short_dry_grass tall_dry_grass bush pale_hanging_moss cobweb powder_snow
oak_slab candle sea_pickle pink_petals turtle_egg scaffolding tube_coral dead_tube_coral_fan torch redstone_wire rail tripwire'''.split()
# GRID=1: all of these on a block of each class.
GRID, GRIDS, ACTS = 'GRID' in os.environ, [], '''iron_axe iron_shovel iron_hoe shears honeycomb bone_meal flint_and_steel fire_charge potion glass_bottle bucket water_bucket lava_bucket powder_snow_bucket
brush ink_sac glow_ink_sac red_dye debug_stick lead compass filled_map written_book writable_book enchanted_book book music_disc_13 ender_eye end_crystal armor_stand item_frame painting firework_rocket
pig_spawn_egg minecart name_tag candle oak_sign oak_hanging_sign white_banner shulker_box wet_sponge skeleton_skull torch string cake glow_berries oak_slab stone_pressure_plate stick air'''.split()
IN = (1.5, 1.0, 1.5)  # (Where the player's feet are.)
OFF = ['shield', 'torch', 'stone', 'bone_meal', 'oak_slab']


class Click:
    """A box and the click in it."""
    def __init__(self, blocks, r, nth=None):
        def one(names): return r.choice([n for n in names if n in blocks.states])
        item = r.choice(os.environ['ONLY'].split(',')) if 'ONLY' in os.environ else r.choice(ITEMS) if r.random() < 0.75 else r.choice(EVERY)
        # (Java's game uses these up in a second message, after the click on the block.)
        while not AIR and 'BEDROCK' in os.environ and re.search('bucket|boat|raft|lily_pad|glass_bottle|frogspawn', item) and 'ONLY' not in os.environ: item = r.choice(ITEMS)
        if INTO and 'ONLY' not in os.environ: item = r.choice([i for i in EVERY if i in blocks.states])
        extra = r.choice(MORE.get(item, ['']))
        if DIG and 'ONLY' not in os.environ:
            item = r.choice(TOOLS)
            extra = r.choice(['', '', SILK, LUCK]) if item.endswith(('axe', 'shovel', 'hoe', 'shears')) else ''
        if 'TRANSFORMERS' in os.environ and item != 'air': extra = f'block_transformer:"{r.choice(os.environ["TRANSFORMERS"].split(","))}"'
        self.item = item + ('[' + extra.replace(':', '=', 1) + ']' if extra else '') + ' ' + str(1 if item in SINGLE else r.choice([1, 2, 16]))
        self.other = os.environ['OTHER'] if 'OTHER' in os.environ else r.choice(OFF) if r.random() < 0.1 else 'air'
        self.mode = r.choice(['survival', 'survival', 'creative', 'adventure'] if r.random() < 0.3 else ['survival', 'creative'])
        on = one(os.environ['ON'].split(',')) if 'ON' in os.environ else one(ON) if r.random() < 0.7 else r.choice(blocks.names)
        # Often the thing itself: half slabs, candles, layers.
        if item in blocks.states and r.random() < 0.25: on = item
        self.blocks = {(2, 1, 2): blocks.pick(r, r.choice(boxes.UNDER), True), (2, 2, 2): blocks.pick(r, on, r.random() < 0.35)}
        self.target = (2, 2, 2)
        if nth is not None:
            item, kind, sneak = GRIDS[nth % len(GRIDS)]
            extra = r.choice(MORE.get(item, ['']))
            self.item = item + ('[' + extra.replace(':', '=', 1) + ']' if extra else '') + (' 1' if item in SINGLE else ' 2')
            self.blocks[2, 2, 2] = blocks.pick(r, r.choice(kind), False)
        for _ in range(r.choice([0, 0, 1, 2, 5, 9])):
            at = tuple(r.choice([1, 2, 3]) for _ in range(3))
            if at != self.target: self.blocks[at] = blocks.pick(r, one(ON + boxes.UNDER), r.random() < 0.7)
        # (These blow up here, and set fires by dice.)
        self.blocks = {p: re.sub(r'charges=\d', 'charges=0', b) for p, b in self.blocks.items()}
        if r.random() < 0.25 and nth is None:
            self.target = r.choice([(2, 1, 2), (1, 0, 2), (0, 2, 2), (2, 4, 2)])  # (The ground, or a wall.)
            if self.target != (2, 1, 2): self.blocks[self.target] = blocks.pick(r, r.choice(['stone', 'dirt', 'oak_log', 'glass', 'oak_leaves', 'jungle_log']), True)
            self.face = {(2, 1, 2): 1, (1, 0, 2): 1, (0, 2, 2): 5, (2, 4, 2): 0}[self.target]
        else:
            self.face = r.choice([0, 1, 1, 2, 3, 4, 5])
        if INTO:
            # (Most of what is put somewhere goes to the block before the face that is clicked.)
            axis, high = [(1, 0), (1, 1), (2, 0), (2, 1), (0, 0), (0, 1)][self.face]
            into = tuple(v + (2 * high - 1) * (i == axis) for i, v in enumerate(self.target))
            if all(1 <= v <= 3 for v in into): self.blocks[into] = blocks.pick(r, r.choice(SOFT), False)
        spot = [r.choice([0.0, 0.1, 0.3, 0.45, 0.5, 0.55, 0.7, 0.9, 1.0]) for _ in range(3)]
        axis, high = [(1, 0), (1, 1), (2, 0), (2, 1), (0, 0), (0, 1)][self.face]
        if r.random() < 0.8: spot[axis] = float(high)
        self.spot = spot
        self.yaw, self.pitch = round(r.uniform(-180, 180), 1), round(r.choice([r.uniform(-90, 90), r.uniform(-40, 40)]), 1)
        self.sneak = r.random() < 0.3 if nth is None else sneak
        if AIR:
            self.blocks = {p: b for p, b in self.blocks.items() if p not in ((1, 1, 1), (1, 2, 1))}
            to = [a + b - c for a, b, c in zip(self.target, spot, IN)]
            to[1] -= 1.27 if self.sneak else 1.62
            self.yaw, self.pitch = round(math.degrees(math.atan2(-to[0], to[2])), 1), round(math.degrees(-math.atan2(to[1], math.hypot(to[0], to[2]))), 1)
        # (The clicks after the first go at the blocks as they are by then.)
        self.later = []

    def build(self, at):
        return [f'setblock {" ".join(str(a + b) for a, b in zip(at, p))} {b} strict' for p, b in self.blocks.items()]

    def hold(self):
        # (Milk may have washed away what keeps the player alive.)
        return [f'effect give {ME} resistance infinite 4 true', f'clear {ME}', f'gamemode {self.mode} {ME}', f'item replace entity {ME} weapon.mainhand with {self.item}', f'item replace entity {ME} weapon.offhand with {self.other}']

    def __str__(self):
        if self.later: return self.told() + ''.join(f'\n   then {c.told().split("; ")[0]}' for c in self.later)
        return self.told()

    def told(self):
        around = ', '.join(f'{b} at {" ".join(map(str, p))}' for p, b in self.blocks.items())
        return (f'{self.mode}{" sneaking" if self.sneak else ""} {self.item}{" (other hand " + self.other + ")" if self.other != "air" else ""} on {" ".join(map(str, self.target))} face {self.face} '
                f'at {" ".join(map(str, self.spot))} looking {self.yaw} {self.pitch}; {around}')


class Player(javabot.Client):
    done = 0

    def __init__(self, port):
        javabot.setup('127.0.0.1', port, '/tmp/use_fuzz', {})
        self.asked = False
        super().__init__(ME, '/tmp/use_fuzz')

    def take(self, secs, until=None):
        end = time.time() + secs
        while time.time() < end:
            try:
                d = self.sock.recv(1 << 18)
                if not d: raise EOFError('thrown out')
                self.buf += d
            except socket.timeout:
                pass
            for pid, data in self.frames():
                if self.state == 'config' and not self.asked:
                    self.asked = True
                    self.send(0, javabot.st('en_us') + b'\x04' + javabot.vi(0) + b'\1\x7f' + javabot.vi(1) + b'\0\1' + javabot.vi(0))
                if self.state == 'play' and pid == 5: self.done = javabot.rvi(data, 0)[0]
                elif self.state != 'play' or pid in (46, 51, 74): self.on_packet(pid, data)
            if until and until(): return True
        return until is None

    def stand(self, at):
        return self.take(2, lambda: self.pos and max(abs(a - b) for a, b in zip(self.pos, at)) < 0.01)

    def turn(self, c):
        self.sneak(c.sneak)
        self.look(c.yaw, c.pitch)
        self.send(13)

    def press(self, at, c):
        self.dig_seq += 1
        n = self.dig_seq
        if AIR: self.send(67, javabot.vi(0) + javabot.vi(n) + struct.pack('>ff', c.yaw, c.pitch))
        elif DIG: self.send(41, javabot.vi(0) + javabot.pos_long(*(a + b for a, b in zip(at, c.target))) + bytes([c.face]) + javabot.vi(n))
        else: self.send(66, javabot.vi(0) + javabot.pos_long(*(a + b for a, b in zip(at, c.target))) + javabot.vi(c.face) + struct.pack('>fff', *c.spot) + b'\0\0' + javabot.vi(n))
        return n

    def click(self, at, c):
        n = self.press(at, c)
        self.send(13)
        if not self.take(10, lambda: self.done >= n): raise RuntimeError('the click was never answered')
        self.send(19, javabot.vi(0))


class Hands:
    """A Bedrock player who clicks the same (`bedrock_diff hands`)."""
    def __init__(self, tool, url):
        self.run = subprocess.Popen([tool, 'hands', '-url', url, '-name', ME], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        if self.run.stdout.readline() != 'here\n': raise RuntimeError('no Bedrock player came')
        self.names, self.wrong = {}, 0  # (Items by the names of both games, as they turn up.)

    def take(self, secs): time.sleep(secs)

    def tell(self, **order):
        self.run.stdin.write(json.dumps(order) + '\n')
        self.run.stdin.flush()
        said = self.run.stdout.readline()
        if said != 'done\n': raise RuntimeError(said)

    def check(self, bag, gear, what):
        """What the player knows of the own belongings against what the server says they are."""
        places = {'offhand': (119, 0), 'head': (120, 0), 'chest': (120, 1), 'legs': (120, 2), 'feet': (120, 3)}
        real = {(0, int(i['Slot'].rstrip('b'))): (i['id'], int(i['count'])) for i in bag or []} | {places[k]: (i['id'], int(i['count'])) for k, i in (gear or {}).items() if k in places}
        end = time.time() + 0.5
        while True:
            self.run.stdin.write('{"Do": "bag"}\n')
            self.run.stdin.flush()
            known = {(w, i): (name, n) for w, i, name, n in json.loads(self.run.stdout.readline())}
            wrong = {p for p in set(real) | set(known) if real.get(p, (0, 0))[1] != known.get(p, (0, 0))[1] or p in real and self.names.get(real[p][0], known[p][0]) != known[p][0]}
            if not wrong or time.time() > end: break
            time.sleep(0.005)
        for p in wrong: print(f'  the Bedrock player thinks {p} holds {known.get(p)}, it is {real.get(p)}, after {what}')
        self.wrong += len(wrong)
        if not wrong: self.names |= {real[p][0]: known[p][0] for p in real}

    def stand(self, at):
        self.tell(Do='stand', Place=at)
        return True

    def turn(self, c): self.tell(Do='turn', Yaw=c.yaw, Pitch=c.pitch, Sneak=c.sneak)

    def click(self, at, c):
        self.tell(Do='use' if AIR else 'break' if DIG else 'click', Yaw=c.yaw, Pitch=c.pitch, Sneak=c.sneak, At=[a + b for a, b in zip(at, c.target)], Face=c.face, Spot=c.spot)


def play(side, clicks):
    first = []
    for k, c in enumerate(clicks):
        at = boxes.corner(k)
        if c is None: continue
        first.append(f'fill {" ".join(map(str, at))} {at[0] + 4} {at[1] + 4} {at[2] + 4} bedrock strict')
        first.append(f'fill {at[0] + 1} {at[1] + 1} {at[2] + 1} {at[0] + 3} {at[1] + 3} {at[2] + 3} air strict')
        first += c.build(at)
        for i, d in enumerate([c] + c.later):
            with open(os.path.join(side.pack, f'u{k}_{i}.mcfunction'), 'w') as f: f.write('\n'.join(d.hold()) + '\n')
    with open(os.path.join(side.pack, 'd0.mcfunction'), 'w') as f: f.write('\n'.join(first) + '\n')
    r = side.rcon.cmd
    r('reload')
    r('kill @e[type=!player]')
    r('function b:d0')
    r('kill @e[type=!player]')
    held = {}
    for i in range(STEPS):
        for k, c in enumerate(clicks):
            if c is None: continue
            d = ([c] + c.later)[i]
            # (Blocks are put by where the head looks, and vanilla turns it in the player's own tick.)
            if AIR:
                there = [a + b for a, b in zip(boxes.corner(k), IN)]
                # (An ender pearl thrown in the box before may take the player away again.)
                for _ in range(5):
                    r(f'tp {ME} {" ".join(map(str, there))} {d.yaw} {d.pitch}')
                    if side.player.stand(there): break
                else: raise RuntimeError(f'never got to box {k}, the one before: {clicks[k - 1]}')
            side.player.turn(d)
            r(f'function b:u{k}_{i}')
            time.sleep(0.01)
            side.player.click(boxes.corner(k), d)
            said = r(f'data get entity {ME} Inventory')
            hand = r(f'data get entity {ME} equipment')
            if isinstance(side.player, Hands): side.player.check(*(boxes.plain(snbt(s.split('entity data: ')[1])) if 'entity data: ' in s else None for s in (said, hand)), d.told())
            held[k] = held.get(k, []) + [json.dumps(boxes.plain(snbt(s.split('entity data: ')[1])), sort_keys=True) if 'entity data: ' in s else '' for s in (said, hand)]
    if AIR: r(f'tp {ME} {" ".join(map(str, STAND))}')
    side.step(4)
    out = boxes.read(side)
    # (A Bedrock player's id is another one.)
    for box in out: box.update({at: re.sub(r'"Owner": \[[^]]*\]', '"Owner"', v if isinstance(v, str) else json.dumps(v)) for at, v in box.items() if 'Owner' in str(v)})
    for k, h in held.items():
        # (How many maps each world has already does not matter.)
        for i, x in enumerate(h): out[k][f'{"other" if i % 2 else "held"} {i // 2 + 1}'] = re.sub(r'"map_id": "\d+"', '"map_id"', x) if x != '{}' else ''
    return out


OUT = ('command_block', 'structure_block', 'jigsaw', 'test_', 'spawner', 'vault', 'moving_piston', 'end_gateway', 'end_portal', 'nether_portal')


def items_of(reports):
    global EVERY, SINGLE
    folder = os.path.join(reports, 'minecraft', 'components', 'item')
    EVERY, SINGLE = [], {'air'}
    for f in sorted(os.listdir(folder)):
        with open(os.path.join(folder, f)) as file: comps = json.load(file)['components']
        if f[:-5] not in ('ender_dragon_spawn_egg', 'wither_spawn_egg'): EVERY.append(f[:-5])  # (These two eat the other boxes.)
        if comps.get('minecraft:max_stack_size', 1) == 1: SINGLE.add(f[:-5])


def classes_of(blocks, reports):
    """The blocks of each class (which class a block is of stands in one of Flint's own tables)."""
    with open(f'{reports}/registries.json') as f: ids = json.load(f)['minecraft:block']['entries']
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../src/assets/block_extra.bin'), 'rb') as f: raw = f.read()
    at, out = 2, {}
    for name in sorted(ids, key=lambda n: ids[n]['protocol_id']):
        at += 16
        said = []
        for _ in range(2):
            said.append(raw[at + 1:at + 1 + raw[at]].decode())
            at += 1 + raw[at]
        if name.split(':')[1] in blocks.states: out.setdefault(said[0], []).append(name.split(':')[1])
    return [out[k] for k in sorted(out)]


def main():
    ports, password, reports, worlds = [p.split(':') for p in sys.argv[1:3]], sys.argv[3], sys.argv[4], sys.argv[5:7]
    rounds, seed = (int(sys.argv[i]) if len(sys.argv) > i else d for i, d in ((7, 1), (8, 1)))
    items_of(reports)
    block_fuzz.OUT = OUT
    blocks = Blocks(reports)
    if GRID:
        GRIDS.extend((i, k, s) for i in (os.environ['ONLY'].split(',') if 'ONLY' in os.environ else ACTS) for k in classes_of(blocks, reports) for s in (False, True))
        random.Random(1).shuffle(GRIDS)
        print(f'{len(GRIDS)} clicks wait, {math.ceil(len(GRIDS) / CELLS)} rounds')
    sides = [Side(p[1], password, w) for p, w in zip(ports, worlds)]
    for s, p in zip(sides, ports):
        r = s.rcon.cmd
        r('tick unfreeze')
        r('tick rate 20')
        s.player = Hands(*os.environ['BEDROCK'].split(',')) if 'BEDROCK' in os.environ and s is sides[1] else Player(int(p[0]))
        s.player.take(3)
        if isinstance(s.player, Player) and ': 0.0f' in r(f'data get entity {ME} Health'):
            s.player.send(12, b'\0')
            s.player.take(1)
        x, y, z = STAND
        r(f'forceload add 0 0 {boxes.CHUNKS * 16 - 1} 31')
        r(f'setblock {int(x)} {int(y) - 1} {int(z)} barrier')
        r(f'tp {ME} {x} {y} {z} 0 0')
        for a, v in (('block_interaction_range', 64), ('block_break_speed', 1024 if DIG else 1)): r(f'attribute {ME} {a} base set {v}')
        r(f'effect give {ME} haste infinite 255 true' if DIG else f'effect clear {ME} haste')
        r(f'effect give {ME} resistance infinite 4 true')
        s.player.take(3)
        r('tick rate 1000')
        r('tick freeze')
    total = 0
    only = [int(k) for k in os.environ.get('CASES', '').split(',') if k]
    with ThreadPoolExecutor(2) as pool:
        for n in range(seed, seed + rounds):
            clicks = [Click(blocks, random.Random(n * 100000 + k), n * CELLS + k if GRID else None) for k in range(CELLS)]
            for k, c in enumerate(clicks):
                for i in range(1, STEPS):
                    c.later.append(Click(blocks, random.Random(n * 100000 + k + i * 10000000)))
                    if c.later[-1].target[0] == 2 and c.later[-1].target[2] == 2: continue
                    c.later[-1].target = (2, 2, 2)
            if only: clicks = [c if k in only else None for k, c in enumerate(clicks)]
            got = list(pool.map(lambda s: play(s, clicks), sides))
            left = {k: ([a], [b]) for k, (a, b) in enumerate(zip(*got)) if a != b}
            for _ in range(AGAIN):
                if not left: break
                again = list(pool.map(lambda s: play(s, [c if k in left else None for k, c in enumerate(clicks)]), sides))
                for k in list(left):
                    for some, now in zip(left[k], again): some.append(now[k])
                    if any(a in left[k][1] for a in left[k][0]): del left[k]
            for k, (some, others) in left.items():
                total += 1
                a, b = some[0], others[0]
                print(f'{n}/{k}: {clicks[k]}' + (' (rolls dice?)' if len(set(map(str, some))) > 1 else ''))
                for at in sorted(set(a) | set(b), key=str):
                    where = at if isinstance(at, str) else ' '.join(map(str, at))
                    if a.get(at) != b.get(at): print(f'    {where}: vanilla {str(a.get(at))[:260]}\n{" " * (6 + len(where))}flint   {str(b.get(at))[:260]}')
            sys.stdout.flush()
    for s in sides:
        s.rcon.cmd('kill @e[type=!player]')
        s.rcon.cmd('tick rate 20')
    if 'BEDROCK' in os.environ: print(f'the Bedrock player was wrong about {sides[1].player.wrong} places of the bag')
    print(f'{rounds * CELLS} {"blocks broken" if DIG else "clicks" + " in the air" * AIR}, {total} differ')


if __name__ == '__main__':
    main()
