#!/usr/bin/env python3
"""What a Java client asks for by keys and menus, on vanilla and on Flint: game modes (F3 + F4), difficulty, its lock and the
game rules in the world options, data of mobs and blocks (F3 + I), a spectator's clicks and journeys, and the middle mouse
button on every block and every mob.

  ask_sweep.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [menus] [data] [spectate] [blocks] [mobs]
               [creative] [writing] [blows]

Both servers: a fresh superflat world, offline mode, spawn protection off. After every question a player asks for the data
of a block that has none, with a number of its own: what comes before that answer belongs to the question. ONLY=text plays
only the questions with this in their name, SHOW=1 prints the answers.
"""
import json
import os
import re
import struct
import sys
import time
import uuid
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from java_diff import Bot, plain
from javabot import rvi, st, vi
from vanilla_run import Rcon, nbt

ME, OTHER = 'Asker', 'Friend'
ALL = ['menus', 'data', 'spectate', 'blocks', 'mobs', 'creative', 'writing', 'blows']
# (What a player hears of all the time.)
NOISE = 'set_time move_entity_pos move_entity_rot move_entity_pos_rot rotate_head set_entity_motion entity_position_sync system_chat_ player_info_update waypoint level_chunk_with_light set_chunk_cache_center'.split()
SPOT = (0, -60, 0)
RULES = [('advance_weather', 'false'), ('advance_weather', 'true'), ('advance_weather', '1'), ('advance_weather', 'TRUE'), ('random_tick_speed', '5'), ('random_tick_speed', '-1'), ('random_tick_speed', '3 '), ('random_tick_speed', '+3'),
         ('random_tick_speed', '3'), ('fire_spread_radius_around_player', '-1'), ('fire_spread_radius_around_player', '-2'), ('fire_spread_radius_around_player', '128'), ('max_snow_accumulation_height', '9'), ('max_snow_accumulation_height', ''),
         ('max_minecart_speed', '9'), ('reduced_debug_info', 'true'), ('reduced_debug_info', 'false'), ('limited_crafting', 'true'), ('limited_crafting', 'false'), ('immediate_respawn', 'false'), ('max_command_forks', '99999999999')]
STICK = '{id:"minecraft:stick",count:3}'
# Blocks with something in them.
FULL = ['chest{Items:[{Slot:3b,id:"minecraft:stick",count:3}],CustomName:"Mine"}', 'chest{LootTable:"minecraft:chests/igloo_chest",LootTableSeed:5L}', 'chest{lock:{items:"minecraft:stick"}}', 'barrel{Items:[{Slot:0b,id:"minecraft:dirt",count:64}]}',
        'furnace{lit_time_remaining:20s,Items:[{Slot:1b,id:"minecraft:coal",count:1}]}', 'furnace{CustomName:{text:"Hot",color:"red"}}', 'blue_shulker_box{Items:[{Slot:9b,id:"minecraft:stick",count:3}]}', 'hopper{TransferCooldown:5}',
        'brewing_stand{Fuel:3b}', 'campfire{Items:[{Slot:0b,id:"minecraft:beef",count:1}]}', 'jukebox{RecordItem:{id:"minecraft:music_disc_13",count:1}}', 'lectern[has_book=true]{Book:{id:"minecraft:writable_book",count:1},Page:0}',
        'oak_sign{front_text:{messages:["a","b",{text:"c",bold:1b},""],color:"red",has_glowing_text:1b},is_waxed:1b}', 'oak_wall_hanging_sign{back_text:{messages:["","","x",""]}}', 'white_banner{patterns:[{pattern:"minecraft:cross",color:"red"}],CustomName:"Flag"}',
        'red_wall_banner', 'decorated_pot{sherds:{back:{id:"minecraft:brick"},left:{id:"minecraft:arms_up_pottery_sherd"}},item:' + STICK + '}', 'chiseled_bookshelf[slot_0_occupied=true]{Items:[{Slot:0b,id:"minecraft:book",count:1}],last_interacted_slot:0}',
        'player_head{profile:{name:"Notch",id:[I;1,2,3,4]}}', 'player_wall_head{note_block_sound:"minecraft:block.bell.use",custom_name:"Head"}', 'beehive[honey_level=5]{bees:[{entity_data:{id:"minecraft:bee"},min_ticks_in_hive:600,ticks_in_hive:0}]}', 'bee_nest[honey_level=2]',
        'spawner{SpawnData:{entity:{id:"minecraft:pig"}},Delay:30s}', 'trial_spawner', 'vault', 'beacon{primary_effect:"minecraft:speed"}', 'command_block{Command:"say hi",auto:1b}', 'chain_command_block[conditional=true]', 'structure_block{name:"a:b",mode:"SAVE"}', 'jigsaw{name:"a:b"}',
        'light[level=3]', 'light[level=15,waterlogged=true]', 'test_block[mode=log]{message:"hm",mode:"log"}', 'test_instance_block', 'suspicious_sand{LootTable:"minecraft:archaeology/desert_well"}', 'suspicious_gravel{item:' + STICK + '}', 'conduit', 'bell', 'enchanting_table{CustomName:"E"}',
        'ender_chest', 'end_gateway{Age:5L,ExactTeleport:1b}', 'creaking_heart', 'sculk_sensor', 'calibrated_sculk_sensor', 'sculk_shrieker', 'sculk_catalyst', 'daylight_detector', 'comparator{OutputSignal:3}', 'crafter{disabled_slots:[I;1,2]}', 'dispenser', 'dropper{CustomName:"D"}',
        'copper_golem_statue[copper_golem_pose=sitting]', 'copper_golem_statue{custom_name:"Bob"}', 'waxed_oxidized_copper_golem_statue[copper_golem_pose=star]', 'oak_shelf{Items:[{Slot:1b,id:"minecraft:stick",count:3}]}', 'skeleton_skull', 'moving_piston', 'trapped_chest', 'white_bed[part=head]',
        'chest{components:{"minecraft:lore":["x"],"minecraft:custom_data":{a:1}}}', 'potted_oxeye_daisy', 'red_candle_cake[lit=true]', 'cave_vines_plant[berries=true]', 'melon_stem', 'pumpkin_stem', 'sweet_berry_bush[age=3]', 'pitcher_crop[age=4,half=upper]', 'torchflower_crop',
        'oak_door[half=upper]', 'sunflower[half=upper]', 'piston_head', 'water', 'lava', 'powder_snow', 'bubble_column', 'fire', 'nether_portal', 'end_portal', 'frosted_ice', 'budding_amethyst', 'infested_stone', 'reinforced_deepslate', 'player_wall_head', 'big_dripleaf_stem',
        'oak_slab[type=double]', 'snow[layers=5]', 'candle[candles=4]', 'sea_pickle[pickles=3]', 'turtle_egg[eggs=4]', 'glow_lichen[down=true]', 'respawn_anchor[charges=2]', 'composter[level=5]', 'water_cauldron[level=2]', 'powder_snow_cauldron', 'lava_cauldron']
MORE = {'item_frame': ['{Facing:1b,Item:%s}' % STICK, '{Facing:1b,CustomName:"F"}', '{Facing:1b}'], 'glow_item_frame': ['{Facing:1b}'], 'painting': ['{facing:2b,variant:"minecraft:kebab"}'], 'armor_stand': ['{}', '{Marker:1b}', '{Small:1b,Invisible:1b}'],
        'item': ['{Item:%s,PickupDelay:32767s}' % STICK], 'tropical_fish': ['{Variant:65536}'], 'arrow': ['{inGround:1b}'], 'interaction': ['{width:1f,height:1f}'], 'item_display': ['{item:%s}' % STICK], 'block_display': ['{block_state:{Name:"minecraft:stone"}}'],
        'falling_block': ['{BlockState:{Name:"minecraft:sand"},NoGravity:1b}'], 'tnt': ['{fuse:3000s,NoGravity:1b}'], 'mannequin': ['{}'], 'sheep': ['{Color:3b}', '{CustomName:"jeb_",IsBaby:1b,Age:-9000}'], 'experience_orb': ['{Value:3s}'], 'leash_knot': [], 'player': [],
        'fishing_bobber': [], 'ender_dragon': [], 'lightning_bolt': [], 'end_crystal': ['{}'], 'evoker_fangs': [], 'ominous_item_spawner': [], 'cushion': ['{}']}


class Asker(Bot):
    """Sorts what it hears by the question before, and knows entities by the last part of their UUID."""
    def __init__(self, name):
        self.by_uuid, self.answered, self.answers = {}, -1, []
        super().__init__(name)

    def norm(self, name, d):
        if name == 'add_entity':
            i, j = rvi(d, 0)
            self.by_uuid[int.from_bytes(d[j + 12:j + 16], 'big')] = i
        if name == 'tag_query':
            n, j = rvi(d, 0)
            data = plain(nbt(d, j + 1, d[j])[0]) if d[j] else None
            if n >= 1 << 20: self.answered = n
            return f'{n} {json.dumps(data, sort_keys=True)}'
        if name == 'game_rule_values':
            n, j = rvi(d, 0)
            out = []
            for _ in range(2 * n):
                k, j = rvi(d, j)
                out.append(d[j:j + k].decode())
                j += k
            return sorted(zip(out[::2], out[1::2]))
        if name == 'set_camera': return self.ent(rvi(d, 0)[0])
        return super().norm(name, d)


class Side:
    def __init__(self, ports, password):
        self.port, rcon = map(int, ports.split(':'))
        self.cmd = Rcon(rcon, password).cmd
        self.asked = 1 << 20
        for c in ('tick unfreeze', 'gamerule spawn_mobs false', 'gamerule advance_time false', 'gamerule random_tick_speed 3', 'gamerule respawn_radius 0', 'gamerule send_command_feedback true', 'time set 18000', 'weather clear 1000000', 'difficulty easy', 'setworldspawn 0 -60 0', f'deop {ME}', 'kill @e[type=!player]'): self.cmd(c)
        javabot.HOST, javabot.PORT = '127.0.0.1', self.port
        self.bot, self.friend = Asker(ME), Asker(OTHER)
        for b in (self.bot, self.friend):
            b.sock.settimeout(0.01)
            b.pump(1)
        for c in (f'gamemode creative {ME}', f'gamemode creative {OTHER}', f'tp {ME} 0.5 -60 0.5 0 0', f'tp {OTHER} 4.5 -60 9.5 0 0', f'clear {ME}', f'attribute {ME} block_interaction_range base reset'): self.cmd(c)
        self.wait(0.5)

    def wait(self, secs):
        self.bot.pump(secs / 2)
        self.friend.pump(secs / 2)

    def send(self, name, data): self.bot.send(Bot.sends[name], data)

    def ask(self, *packets):
        """What each of the packets was answered."""
        first = self.asked
        for name, data in packets:
            self.bot.step = 'asked'
            self.send(name, data)
            self.send('block_entity_tag_query', vi(self.asked) + javabot.pos_long(0, 300, 0))
            self.asked += 1
        self.bot.log.clear()
        for _ in range(900):
            if self.bot.answered >= self.asked - 1: break
            self.bot.pump(0.02)
        self.bot.pump(0.12)
        out, now = [[] for _ in packets], 0
        for _, n, x in self.bot.log:
            if n == 'tag_query' and int(x.split()[0]) >= 1 << 20: now = min(int(x.split()[0]) - first + 1, len(packets) - 1)
            elif n not in NOISE: out[now].append(f'{n} {x}')
        self.friend.pump(0.02)
        return out

    def summon(self, kinds, at=lambda i: (i % 12 - 6, -60, 3 + i // 12)):
        """One of each kind, by number."""
        self.cmd('tick unfreeze')
        self.cmd('kill @e[type=!player]')
        self.wait(1.2)
        self.cmd('tick freeze')
        for i, (kind, data) in enumerate(kinds):
            x, y, z = at(i)
            still = '{NoAI:1b,Silent:1b,PersistenceRequired:1b,NoGravity:1b,UUID:[I;0,1,2,%d]' % (1000 + i)
            said = self.cmd(f'summon {kind} {x + .5} {y} {z + .5} {still + ("," + data[1:] if data != "{}" else "}")}')
            if 'ummoned' not in said: print(f'{self.port}: {kind}: {said}')
        self.wait(1)
        return [self.bot.by_uuid.get(1000 + i, 1 << 30) for i in range(len(kinds))]


def both(sides, what): return list(pool.map(what, sides))


def told(label, names, answers, noise=lambda x: x):
    """Print where two lists of answers differ."""
    differ = 0
    for name, a, b in zip(names, *answers):
        # (Flint leaves `minecraft:` out of a waypoint's style.)
        style = lambda x: x.replace('116d696e6563726166743a64656661756c74', '0764656661756c74') if 'waypoint' in x else x
        # (Vanilla swings the arm twice at once for a block that was used, and tells what it told again of a new item.)
        again = lambda x, before: x == before and re.match('(watcher: )?(swing_anim|set_entity_d)', x)
        a, b = ([style(noise(x)) for x, before in zip(v, [None] + v) if not again(x, before)] for v in (a, b))
        if 'SHOW' in os.environ: print(f'{name}:', *(f'\n    {x[:300]}' for x in a))
        # (The parts of an item come in the order of a hash map: the same bytes will do.)
        key = lambda x: ''.join(sorted(x)) if x.startswith('container_set_slot') and len(x) > 60 else x
        ka, kb = [key(x) for x in a], [key(x) for x in b]
        only = [x for x in a if key(x) not in kb], [x for x in b if key(x) not in ka]
        if any(only) or len(a) != len(b):
            differ += 1
            print(f'{label}: {name}')
            for who, l in zip(('vanilla', 'flint  '), only): [print(f'    only {who} {x[:600]}') for x in l]
            if not any(only): print(f'    how often: vanilla {[x for x in a if a.count(x) != b.count(x)]} flint {[x for x in b if a.count(x) != b.count(x)]}'[:900])
    print(f'{label}: {len(names)} asked, {differ} differ', flush=True)


def wanted(l): return [x for x in l if os.environ.get('ONLY', '') in str(x)]


def menus(sides):
    rule = {n.removeprefix('minecraft:'): i for i, n in Bot.kinds['game_rule'].items()}
    asks = [(f'mode {g}', ('change_game_mode', vi(g))) for g in (0, 1, 2, 3, 3, 0, 7, -1, 1)] + [(f'difficulty {d}', ('change_difficulty', vi(d))) for d in (0, 1, 2, 3, 3, 5, -1)]
    asks += [('lock', ('lock_difficulty', b'\1')), ('difficulty 1 locked', ('change_difficulty', vi(1))), ('lock again', ('lock_difficulty', b'\1')), ('unlock', ('lock_difficulty', b'\0')), ('difficulty 1', ('change_difficulty', vi(1)))]
    asks += [('rule values', ('client_command', vi(2)))] + [(f'rule {n} = {v!r}', ('set_game_rule', vi(1) + vi(rule[n]) + st(v))) for n, v in RULES] + [('two rules', ('set_game_rule', vi(2) + vi(rule['pvp']) + st('false') + vi(rule['pvp']) + st('true'))), ('no rules', ('set_game_rule', vi(0))),
                                                               ('rule values again', ('client_command', vi(2)))]
    asks = wanted([('ping', ('ping_request', struct.pack('>q', 123456789012)))] + asks)
    for op in (False, True):
        said = both(sides, lambda s: (s.cmd(f'{"op" if op else "deop"} {ME}'), s.wait(0.3), s.ask(*(p for _, p in asks)))[2])
        # (Who may not is not even told the number.)
        # (A tick between two questions tells of the first alone.)
        said = [[[x for x in l if not x.startswith(('update_attributes', 'set_entity_data', 'player_abilities', 'sound', 'entity_event spawner', 'level_event', 'remove_entities'))] for l in a] for a in said]
        told('operator' if op else 'nobody', [n for n, _ in asks] if op else ['all'], said if op else [[sum(a, [])] for a in said])
        both(sides, lambda s: (s.friend.log.clear(), s.cmd(f'gamemode creative {ME}')))


def mobs(kinds):
    return [(k, d) for k in kinds for d in MORE.get(k, ['{}'])]


def data(sides):
    both(sides, lambda s: (s.cmd(f'op {ME}'), s.cmd(f'op {OTHER}'), s.cmd('tick freeze')))
    kinds = wanted(mobs(KINDS))
    ids = both(sides, lambda s: s.summon(kinds))
    said = both(sides, lambda s: s.ask(*(('entity_tag_query', vi(i) + vi(e)) for i, e in enumerate(ids[sides.index(s)]))))
    skip = re.compile(r'"(Pos|Motion|Age|age|Rotation|UUID|attributes|Brain|OnGround|fall_distance|TicksFrozen|variant|Variant|sound_variant|HandDropChances|equipment|Fire|Air|PortalCooldown|seed|Offers|[a-zA-Z_]*(tick|Tick|Time|time|cooldown|Cooldown)[a-zA-Z_]*)": ')

    def fields(x):
        n, _, v = x.partition(' ')
        if n != 'tag_query': return ''
        if not v.partition(' ')[2].startswith('{'): return x
        return n + ' ' + ', '.join(f'{k}={json.dumps(w, sort_keys=True)}' for k, w in json.loads(v.partition(' ')[2]).items() if not skip.match(f'"{k}": '))
    told('data of mobs', [f'{k} {d}' for k, d in kinds], said, fields)
    blocks = wanted(FULL)
    both(sides, lambda s: put(s, blocks))
    said = both(sides, lambda s: s.ask(*(('block_entity_tag_query', vi(i) + javabot.pos_long(*cell(i))) for i in range(len(blocks)))))
    told('data of blocks', blocks, [[[x for x in l if x.startswith('tag_query')] for l in a] for a in said])
    both(sides, lambda s: (put(s, []), s.cmd('tick unfreeze')))


def cell(i): return (i % 40 - 20, -60 + i // 1600 * 2, i // 40 % 40 - 20)


def put(side, blocks):
    side.cmd('kill @e[type=!player]')
    for y in range(-60, -50, 4): side.cmd(f'fill -21 {y} -21 21 {y + 3} 21 air strict')
    for c in ('gamerule random_tick_speed 0', 'tick freeze', f'attribute {ME} block_interaction_range base set 64'): side.cmd(c)
    for i, b in enumerate(blocks):
        said = side.cmd('setblock {} {} {} {} strict'.format(*cell(i), b))
        if 'hanged' not in said and not b.startswith(('air', 'cave_air', 'void_air')): print(f'{side.port}: {b}: {said}')
    side.wait(0.5)


def blocks(sides):
    states = wanted([n.removeprefix('minecraft:') for n in json.load(open(f'{REPORTS}/blocks.json'))] + FULL)
    both(sides, lambda s: (s.cmd(f'op {ME}'), s.cmd(f'recipe give {ME} *'), s.wait(1), put(s, states)))
    for mode, with_data in (('creative', 1), ('creative', 0), ('survival', 1)):
        def go(s):
            for c in (f'clear {ME}', f'gamemode {mode} {ME}'): s.cmd(c)
            if mode == 'survival':
                # (Only what they have: a few of the things around them.)
                for i, b in enumerate(('chest', 'oak_sign', 'stone', 'white_banner', 'cake', 'light', 'poppy', 'oak_planks', 'bamboo', 'beehive', 'glow_berries', 'decorated_pot')): s.cmd(f'item replace entity {ME} container.{i * 3} with {b} 2')
            s.send('set_carried_item', struct.pack('>h', 0))
            s.wait(0.4)
            return s.ask(*(('pick_item_from_block', javabot.pos_long(*cell(i)) + bytes([with_data])) for i in range(len(states))))
        told(f'blocks picked, {mode}{", with data" if with_data else ""}', states, both(sides, go))
    both(sides, lambda s: (put(s, []), s.cmd('tick unfreeze'), s.cmd(f'gamemode creative {ME}'), s.cmd(f'attribute {ME} block_interaction_range base reset')))


def picks(sides):
    kinds = wanted(mobs(KINDS))
    both(sides, lambda s: (s.cmd(f'op {ME}'), s.cmd('tick freeze'), s.cmd(f'attribute {ME} entity_interaction_range base set 64'), s.cmd(f'clear {ME}')))
    both(sides, lambda s: (s.cmd(f'recipe give {ME} *'), s.wait(1)))
    ids = both(sides, lambda s: s.summon(kinds))
    both(sides, lambda s: s.wait(0.5))
    for with_data in (0, 1):
        told('mobs picked' + ', with data' * with_data, [f'{k} {d}' for k, d in kinds], both(sides, lambda s: s.ask(*(('pick_item_from_entity', vi(e) + bytes([with_data])) for e in ids[sides.index(s)]))))
    both(sides, lambda s: (s.cmd('tick unfreeze'), s.cmd(f'attribute {ME} entity_interaction_range base reset')))


def spectate(sides):
    kinds = wanted(mobs(KINDS))
    both(sides, lambda s: (s.cmd(f'op {ME}'), s.cmd('tick freeze'), s.cmd(f'attribute {ME} entity_interaction_range base set 64')))
    ids = both(sides, lambda s: s.summon(kinds))
    for mode in ('creative', 'spectator'):
        both(sides, lambda s: (s.cmd(f'gamemode {mode} {ME}'), s.wait(0.3)))
        # (Nobody can be followed twice in a row: in between somebody goes back to their own eyes.)
        said = both(sides, lambda s: s.ask(*(x for e in ids[sides.index(s)] for x in (('spectator_action', vi(e + 1)), ('change_game_mode', vi(3)), ('teleport_to_entity', uuid.uuid3(uuid.NAMESPACE_DNS, 'x').bytes)))))
        told(f'seen through by a {mode}', [f'{k} {d}' for k, d in kinds], [[sum(v[i:i + 3], []) for i in range(0, len(v), 3)] for v in said], lambda x: x)
        both(sides, lambda s: (s.cmd(f'gamemode creative {ME}'), s.wait(0.2), s.cmd(f'tp {ME} 0.5 -60 0.5 0 0'), s.wait(0.2)))
    both(sides, lambda s: (s.cmd('tick unfreeze'), s.cmd(f'attribute {ME} entity_interaction_range base reset'), s.cmd('kill @e[type=!player]'), s.cmd(f'gamemode spectator {ME}'), s.cmd('execute in the_nether run forceload add 100 100'), s.wait(2)))

    def journeys(s):
        s.cmd('execute in the_nether run summon armor_stand 100.5 90 100.5 {UUID:[I;0,1,2,1],NoGravity:1b,Rotation:[30f,40f]}')
        s.cmd('summon armor_stand 7.5 -60 100.5 {UUID:[I;0,1,2,2],NoGravity:1b,Rotation:[-50f,10f]}')
        who = [struct.pack('>iiii', 0, 1, 2, 9), struct.pack('>iiii', 0, 1, 2, 2), javabot_uuid(OTHER), struct.pack('>iiii', 0, 1, 2, 1), javabot_uuid(OTHER)]
        out = []
        for w in who:
            out += [[x for x in l if x.split()[0] in ('player_position', 'respawn', 'set_camera', 'game_event')] for l in s.ask(('teleport_to_entity', w))]
            s.wait(0.5)
        return out
    told('journeys', ['nobody', 'far away', 'a friend', 'in the Nether', 'back to the friend'], both(sides, journeys))
    both(sides, lambda s: (s.cmd(f'gamemode creative {ME}'), s.cmd('kill @e[type=!player]')))


def blows(sides):
    # (Who hits a thing on the ground, an orb or an arrow is thrown out; markers have no size.)
    kinds = wanted([(k, '{}') for k in KINDS if k not in ('player', 'item', 'experience_orb', 'arrow', 'spectral_arrow', 'trident', 'marker', 'lightning_bolt', 'fishing_bobber', 'mannequin')])
    both(sides, lambda s: (s.cmd('scoreboard objectives remove used'), s.cmd(f'op {ME}'), s.cmd(f'gamemode survival {ME}'), s.cmd(f'attribute {ME} entity_interaction_range base set 64'), s.cmd(f'attribute {ME} attack_speed base set 1024')))
    for item in 'iron_sword', 'mace', 'iron_spear', 'stick[weapon={}]', 'shears':
        name = item.split('[')[0]

        def one(s, who, kind):
            s.cmd(f'item replace entity {ME} weapon.mainhand with {item}')
            s.cmd(f'scoreboard players set {ME} used 0')
            s.wait(0.1)
            s.ask(('attack', vi(who)))
            left = s.cmd(f'execute if entity @e[type={kind}]')
            return [s.cmd(f'data get entity {ME} SelectedItem'), s.cmd(f'scoreboard players get {ME} used'), left.split('.')[0]]
        both(sides, lambda s: (s.cmd(f'scoreboard objectives add used minecraft.used:minecraft.{name}')))
        ids = both(sides, lambda s: s.summon(kinds))
        told(f'hit with {item}', [k for k, _ in kinds], both(sides, lambda s: [one(s, who, k) for who, (k, _) in zip(ids[sides.index(s)], kinds)]))
        both(sides, lambda s: s.cmd('scoreboard objectives remove used'))
    both(sides, lambda s: (s.cmd('tick unfreeze'), s.cmd('kill @e[type=!player]'), s.cmd(f'attribute {ME} entity_interaction_range base reset'), s.cmd(f'attribute {ME} attack_speed base reset'), s.cmd(f'clear {ME}'), s.cmd(f'gamemode creative {ME}')))


def javabot_uuid(name):
    import hashlib
    h = bytearray(hashlib.md5(f'OfflinePlayer:{name}'.encode()).digest())
    h[6], h[8] = h[6] & 15 | 48, h[8] & 63 | 128
    return bytes(h)


def creative(sides):
    item = {n.removeprefix('minecraft:'): i for i, n in Bot.kinds['item'].items()}

    def stack(name, count=1): return vi(count) + vi(item[name]) + b'\0\0' if count else b'\0'
    asks = [(f'{n} x{c} in {slot}', slot, stack(n, c)) for slot, n, c in (
        (36, 'stone', 1), (36, 'stone', 64), (36, 'stone', 65), (36, 'stone', 99), (36, 'stone', 1), (36, 'air', 0), (0, 'stone', 5), (1, 'stone', 5), (4, 'oak_log', 5), (1, 'air', 0), (4, 'air', 0),
        (45, 'shield', 1), (45, 'shield', 2), (45, 'torch', 3), (45, 'air', 0), (46, 'stone', 1), (200, 'stone', 1), (5, 'iron_helmet', 1), (5, 'iron_helmet', 1), (5, 'diamond_helmet', 1), (5, 'dirt', 5),
        (5, 'carved_pumpkin', 1), (6, 'elytra', 1), (6, 'golden_chestplate', 1), (6, 'air', 0), (7, 'leather_leggings', 1), (8, 'netherite_boots', 1), (8, 'iron_helmet', 1), (5, 'air', 0), (7, 'air', 0), (8, 'air', 0),
        (9, 'map', 1), (35, 'egg', 16), (35, 'egg', 17), (35, 'ender_pearl', 16), (44, 'clock', 64), (40, 'bundle', 1), (40, 'air', 0), (-1, 'stone', 3), (-999, 'egg', 17), (-1, 'air', 0), (-2, 'iron_sword', 1))]
    asks = wanted(asks)
    for mode in 'creative', 'survival':
        both(sides, lambda s: (s.cmd(f'op {ME}'), s.cmd(f'recipe give {ME} *'), s.cmd(f'clear {ME}'), s.cmd('kill @e[type=item]'), s.cmd(f'gamemode {mode} {ME}'), s.wait(1)))
        # (Each alone: some of it comes at the end of the tick, and somebody watches.)
        heard = both(sides, lambda s: [one_slot(s, slot, stack) for _, slot, stack in asks])
        told(f'put into a slot, {mode}', [a[0] for a in asks], heard)
    # Thrown as fast as can be: how many come out?
    both(sides, lambda s: (s.cmd('tick unfreeze'), s.cmd(f'gamemode creative {ME}'), s.wait(5), s.cmd('kill @e[type=item]')))
    both(sides, lambda s: [s.send('set_creative_mode_slot', struct.pack('>h', -1) + stack('stone', 1 + i % 64)) for i in range(200)])
    both(sides, lambda s: s.wait(1))
    print('thrown at once:', *both(sides, lambda s: s.cmd('execute store result score n n run data get entity @e[type=item,limit=1] Item.count') and s.cmd('execute if entity @e[type=item]')))


def writing(sides):
    book = lambda slot, pages, title=None: ('edit_book', vi(slot) + vi(len(pages)) + b''.join(map(st, pages)) + (b'\1' + st(title) if title is not None else b'\0'))
    long = 'Ünicode ' * 100
    texts = (['a'], [], ['', 'two', ''], ['a\nb', '§cred§r', '{"text":"x"}', '\t\x07'], [long[:1024]], ['p'] * 100)
    held = ('writable_book', 'written_book', 'writable_book[custom_name="Diary",writable_book_content={pages:["old"]}]', 'stick[writable_book_content={pages:["old"]}]', 'stick', 'writable_book[lore=["l"],enchantments={sharpness:3},max_stack_size=16] 5')
    asks = [(f'{h} in {slot}: {len(t)} pages, title {title!r}', h, slot, book(slot, t, title)) for h in held for slot in (0, 3, 40) for t in texts[:3] for title in (None, 'Mine')]
    asks += [(f'pages {i}, title {title!r}', held[0], 0, book(0, t, title)) for i, t in enumerate(texts) for title in (None, '', '§aA' + 'x' * 28, ' Mine ')]
    asks += [(f'slot {n}', held[0], 9, book(n, ['a'])) for n in (9, 36, 41, -1, 100)]
    asks = wanted(asks)

    def one_book(s, a):
        where = f'container.{a[2]}' if a[2] != 40 else 'weapon.offhand'
        s.cmd(f'clear {ME}')
        s.cmd(f'item replace entity {ME} {where} with {a[1]}')
        s.bot.pump(0.03)
        return s.ask(a[3])[0] + [s.cmd(f'data get entity {ME} Inventory'), s.cmd(f'data get entity {ME} equipment')]
    both(sides, lambda s: (s.cmd(f'op {ME}'), s.cmd(f'recipe give {ME} *'), s.cmd(f'gamemode survival {ME}'), s.wait(1)))
    told('books written', [a[0] for a in asks], both(sides, lambda s: [one_book(s, a) for a in asks]), lambda x: '' if x.startswith(('update_adv', 'recipe_book')) else x)

    at = (2, -60, 0)
    sign = lambda lines, side=1, at=at: ('sign_update', javabot.pos_long(*at) + b''.join(map(st, lines)) + vi(side))
    click = ('use_item_on', vi(0) + javabot.pos_long(*at) + vi(3) + struct.pack('>fff', 0.5, 1.0, 0.5) + b'\0\0' + vi(1))
    signs = ('oak_sign', 'oak_sign{front_text:{messages:[{text:"x",color:"red",bold:true},"b","c","d"],color:"blue",has_glowing_text:1b}}', 'oak_hanging_sign', 'oak_sign{is_waxed:1b}', 'stone')
    lines = (['a', 'b', 'c', 'd'], ['', '', '', ''], ['§cred', '{"text":"x"}', 'x' * 384, ' a '], ['§k§l', 'ü\n', '\x07', '§'])
    asks = [(f'{b}, {"clicked" if c else "not clicked"}, side {side}, lines {i}', b, c, sign(l, side)) for b in signs for c in (1, 0) for side in (0, 1) for i, l in enumerate(lines)]
    asks = wanted(asks)

    def one_sign(s, a):
        s.cmd('setblock {} {} {} air strict'.format(*at))
        s.cmd('setblock {} {} {} {} strict'.format(*at, a[1]))
        s.wait(0.24)
        first = s.ask(click)[0] if a[2] else []
        first += s.ask(a[3])[0]
        return first + ['again: ' + x for x in s.ask(a[3])[0]] + [s.cmd('data get block {} {} {}'.format(*at))]
    both(sides, lambda s: (s.cmd(f'clear {ME}'), s.cmd(f'tp {ME} 1.5 -60 2.5 160 20'), s.wait(0.3)))
    told('signs written', [a[0] for a in asks], both(sides, lambda s: [one_sign(s, a) for a in asks]))
    both(sides, lambda s: s.cmd('setblock {} {} {} air strict'.format(*at)))


def one_slot(s, slot, stack):
    s.friend.log.clear()
    out = s.ask(('set_creative_mode_slot', struct.pack('>h', slot) + stack))[0]
    s.friend.pump(0.06)
    skip = lambda x: x.startswith(('block_update', 'update_advancements', 'recipe_book_add', 'level_particles'))
    return [x for x in out if not skip(x)] + ['watcher: ' + x for x in (f'{n} {x}' for _, n, x in s.friend.log) if not skip(x)]


def main():
    global KINDS, REPORTS
    vanilla, flint, password, REPORTS, *what = sys.argv[1:]
    packets = json.load(open(f'{REPORTS}/packets.json'))['play']
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    Bot.sends = {k.removeprefix('minecraft:'): v['protocol_id'] for k, v in packets['serverbound'].items()}
    for reg, v in json.load(open(f'{REPORTS}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    KINDS = sorted(n.removeprefix('minecraft:') for n in Bot.kinds['entity_type'].values())
    sides = [Side(vanilla, password), Side(flint, password)]
    for w in what or ALL: {'menus': menus, 'data': data, 'spectate': spectate, 'blocks': blocks, 'mobs': picks, 'creative': creative, 'writing': writing, 'blows': blows}[w](sides)


if __name__ == '__main__':
    pool = ThreadPoolExecutor(2)
    main()
