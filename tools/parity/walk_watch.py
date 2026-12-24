#!/usr/bin/env python3
"""Players who walk, turn, crouch, glide, ride and get hurt at random, and what others beside them are told, tick by tick.

  walk_watch.py WORK_DIR VANILLA_DIR FLINT_BINARY [SEED] [COUNT] REPORTS

Every lane has a player who does something each time the server marks a tick (at five ticks a second, so that the answer is
there before the next one), and commands do things to them. One watcher hangs between four lanes, as in course_watch.py. A
second vanilla runs beside: lanes in which those two disagree are left out. LANE, SHOW, LINES and BUT as in course_watch.py.
SPEEDS=1 also compares the motion that the server itself gives each player at the start of a tick.
STEER=1 has them ride most of the time, on what they steer: boats, saddled horses, camels, pigs and striders.
TERRAIN=1 has them walk on, in and against all kinds of blocks, water and lava, instead of in an empty box.
ITEMS=1 has them use what they hold (food, drinks, bows, shields, armour, made up things), place blocks and dig, all while they walk.
OWN=1 also compares what the players themselves are told (with ITEMS=1).
TOUCH=1 puts a mob or a thing that stands still beside each of them: they click it with whatever it takes, hit it and sit on it.
PAIRS=1 puts a second player into every lane: they walk about each other, get in each other's way and hit each other.
SHOTS=1 shoots at them with all that flies (with ITEMS=1 they also raise shields).
"""
import collections
import hashlib
import json
import os
import random
import re
import shutil
import struct
import sys
import threading
import time
import uuid

import course_fuzz as cf
import world_swap as ws
import course_watch as cw
import java_diff
import hold_fuzz
import javabot
import shots
from javabot import rvi, vi

TICKS = 130
SPEEDS, PAIRS, STEER, TERRAIN, ITEMS, OWN, TOUCH, SHOTS = (os.environ.get(k) for k in ('SPEEDS', 'PAIRS', 'STEER', 'TERRAIN', 'ITEMS', 'OWN', 'TOUCH', 'SHOTS'))
ITEMS = ITEMS or TOUCH
SADDLED = 'Tame:1b,equipment:{saddle:{id:saddle}},'
RIDES = {'oak_boat': '', 'bamboo_chest_raft': '', 'horse': SADDLED, 'camel': SADDLED, 'pig': SADDLED, 'strider': SADDLED, 'nautilus': SADDLED, 'skeleton_horse': SADDLED} if STEER else {k: '' for k in ('pig', 'oak_boat', 'minecart', 'horse', 'armor_stand')}
# What takes what (TOUCH=1).
OWNED = 'Tame:1b,Owner:{owner},'
TAKES = '''sheep shears wheat red_dye blue_dye white_dye
cow bucket wheat
mooshroom bucket bowl shears wheat poppy
goat bucket wheat
pig carrot saddle carrot_on_a_stick potato
chicken wheat_seeds egg
rabbit carrot dandelion
wolf beef red_dye wolf_armor shears bone armadillo_scute
cat cod red_dye string
parrot wheat_seeds cookie
horse saddle golden_apple golden_carrot sugar iron_horse_armor leather_horse_armor[dyed_color=255] shears
donkey chest saddle wheat golden_carrot
mule chest saddle apple
llama red_carpet chest hay_block
trader_llama blue_carpet hay_block
camel cactus saddle
skeleton_horse saddle
zombie_horse saddle red_mushroom iron_horse_armor
strider warped_fungus saddle warped_fungus_on_a_stick
happy_ghast red_harness snowball blue_harness shears
nautilus pufferfish saddle iron_nautilus_armor
axolotl water_bucket tropical_fish_bucket
cod water_bucket
tadpole water_bucket slime_ball
frog slime_ball
bee poppy honey_bottle
turtle seagrass
panda bamboo
fox sweet_berries
armadillo brush spider_eye
allay stone amethyst_shard
dolphin cod
snow_golem shears carved_pumpkin snowball
iron_golem iron_ingot
copper_golem honeycomb iron_axe shears poppy
creeper flint_and_steel fire_charge
bogged shears
zombie_villager golden_apple
piglin gold_ingot
villager emerald bread
sulfur_cube stone oak_planks shears slime_ball ice
armor_stand iron_helmet diamond_chestplate leather_boots iron_sword shield stone carved_pumpkin
item_frame stone clock filled_map iron_sword
oak_boat stone
minecart stone
chest_minecart stone
furnace_minecart coal charcoal
tnt_minecart flint_and_steel
interaction stone
end_crystal stone
slime slime_ball
ghast snowball'''.split('\n')
HORSES = 'horse donkey mule llama trader_llama skeleton_horse zombie_horse'.split()
ANYTHING = 'name_tag[custom_name="Bob"] name_tag lead lead shears golden_dandelion stick stick iron_sword mace golden_axe[enchantments={fire_aspect:2}] stick[enchantments={knockback:1}] potion[potion_contents={potion:swiftness}] apple glass_bottle flint_and_steel stone bundle air'.split()
WHO = 'WV' if PAIRS else 'W'
START = 14  # (By then everybody has arrived.)
ORDERS = ['tp {w} {at}', 'tp {w} {at} {yaw} {pitch}', 'tp {w} ~ ~ ~ {yaw} {pitch}', 'rotate {w} {yaw} {pitch}', 'damage {w} {hurt} player_attack at ~-2 ~ ~1', 'damage {w} {hurt} player_attack at ~3 ~1 ~2', 'damage {w} {hurt} fall at ~ ~ ~5', 'effect give {w} {effect} {n} {amp}',
          'effect clear {w}', 'attribute {w} scale base set {scale}', 'attribute {w} movement_speed base set 0.2', 'item replace entity {w} {slot} with {item}', 'ride {w} mount @e[tag=r{lane},limit=1]', 'ride {w} dismount',
          'execute as {w} at @s run tp @s ~{d} ~ ~', 'gamemode {mode} {w}', 'execute as {w} at @s run summon wind_charge ~ ~0.2 ~ {{Motion:[0d,-1d,0d]}}', 'tp @e[tag=r{lane},limit=1] {at}', 'kill {w}', 'item replace entity {w} armor.chest with elytra',
          'execute as {w} at @s run summon snowball ~0.1 ~3 ~0.05 {{Motion:[0d,-1d,0d]}}', 'effect give {w} levitation 1 {amp}']
if STEER: ORDERS += ['ride {w} mount @e[tag=r{lane},limit=1]'] * 12 + ['damage @e[tag=r{lane},limit=1] {hurt} player_attack at ~-2 ~ ~1', 'execute as @e[tag=r{lane},limit=1] at @s run tp @s ~{d} ~ ~', 'rotate @e[tag=r{lane},limit=1] {yaw} {pitch}', 'effect give @e[tag=r{lane},type=!oak_boat,type=!bamboo_chest_raft,limit=1] {effect} {n} {amp}', 'execute at @e[tag=r{lane},limit=1] run summon wind_charge ~ ~0.2 ~1 {{Motion:[0d,-1d,0d]}}']
# (Nothing that flies off by chance.)
USED = '''bow bow crossbow shield shield spyglass goat_horn[instrument=seek_goat_horn] brush iron_spear trident bread apple golden_apple enchanted_golden_apple honey_bottle milk_bucket ominous_bottle dried_kelp
potion[potion_contents={potion:swiftness}] potion[potion_contents={potion:long_invisibility}] potion[potion_contents={potion:strong_healing}] totem_of_undying[consumable={}] iron_helmet diamond_chestplate leather_leggings
golden_boots elytra carved_pumpkin skeleton_skull turtle_helmet stone oak_slab torch oak_stairs iron_pickaxe diamond_shovel shears white_wool ladder glass lantern water_bucket powder_snow_bucket'''.split()
EFFECTS = 'speed slowness invisibility glowing levitation slow_falling absorption jump_boost'.split()
SLOTS = 'armor.head armor.chest armor.legs armor.feet weapon.mainhand weapon.offhand'.split()


def life(n, who='W'):
    """What a player of a lane does, {tick: things}, and the commands to them."""
    r = random.Random(cf.SEED * 7919 + n + 'WV'.index(who) * 500009)
    name = f'{who}{n}'
    does, orders, mode = {}, {}, r.choice(('creative', 'survival', 'survival'))
    if TOUCH: return touches(r, n, name, does, orders, mode)
    calm = r.random() < 0.4
    way, down = [0.0, 0.0], False
    # (Where they stand once they are there is told first.)
    does[START - 4] = [('move', None, None, False)]
    ride = r.choice(list(RIDES))
    for t in range(START, TICKS):
        does[t] = acts = []
        if r.random() < 0.15: way = [r.uniform(-0.4, 0.4), r.uniform(-0.4, 0.4)] if r.random() < 0.75 else [0.0, 0.0]
        k = r.random()
        if k < 0.04:
            down = not down
            acts.append(('input', 0x20 if down else 0))
        elif k < 0.08: acts.append(('command', r.choice((1, 2, 1, 2, 6))))
        elif k < 0.11: acts.append(('swing',))
        elif k < 0.13: acts.append(('hold', r.randrange(9)))
        elif PAIRS and k < 0.23: acts.append(('hit',))
        k = r.random()
        turn = r.uniform(-60, 60), r.uniform(-20, 20)
        up = r.choice((0, 0, 0, 0.42, 0.2, -0.1, -0.4, -0.7))
        step = (*way[:1], up, way[1]) if r.random() < 0.9 else tuple(r.uniform(-1.5, 1.5) for _ in range(3))
        ground = r.random() < 0.5
        if k < 0.45: acts.append(('move', step, None, ground))
        elif k < 0.7: acts.append(('move', step, turn, ground))
        elif k < 0.8: acts.append(('move', None, turn, ground))
        elif k < 0.85: acts.append(('move', None, None, ground))
        if STEER:
            if r.random() < 0.85: acts.append(('steer', tuple(v * 0.8 for v in step), turn, r.random() < 0.8))
            if r.random() < 0.1: acts.append(('paddle', r.randrange(4)))
            if r.random() < 0.05: acts.append(('leap', r.choice((3, 3, 4)), r.randrange(101)))
    for t in range(START, TICKS - 6, 9 if calm else 4):
        x, y, z = cw.corner(n)
        some = lambda k: round(r.uniform(-k, k), 3)
        orders[t] = [f'execute at {name} run ' + r.choice(ORDERS).format(w=name, lane=n, at=f'{x + r.randrange(3, cf.W - 3)}.5 {y + r.randrange(1, 5)} {z + r.randrange(3, cf.W - 3)}.5', yaw=some(180), pitch=some(80), hurt=r.choice((0.5, 1, 3)),
                     effect=r.choice(EFFECTS), n=r.choice((1, 2, 30)), amp=r.randrange(4), scale=r.choice((0.5, 1, 1.5)), slot=r.choice(SLOTS), item=r.choice(('stone', 'iron_helmet', 'elytra', 'iron_sword', 'air')), d=some(3), mode=r.choice(('creative', 'survival', 'spectator', 'survival')))]
    if ITEMS:
        for t in range(START, TICKS):
            if r.random() < 0.55: does[t].append(some_use(r))
        for t in range(START - 2, TICKS - 6, 7):
            what = r.choice(USED) if r.random() < 0.75 else r.choice(('stick', 'stone', 'iron_sword')) + f'[{",".join(hold_fuzz.made_up(r))}]'
            orders.setdefault(t, []).append(f'item replace entity {name} {r.choice(("weapon.mainhand", "weapon.mainhand", "weapon.offhand", "hotbar.3"))} with {what}{r.choice(("", " 3")) if "[" not in what else ""}')
            if r.random() < 0.2: orders[t].append(f'effect give {name} hunger 1 255 true')
    for t in range(START, TICKS - 6, 5) if SHOTS else ():
        what, _, more = r.choice(shots.FLYING).partition(' ')
        start, end = [r.uniform(-4, 4), r.uniform(-0.5, 3), r.uniform(-4, 4)], [r.uniform(-0.5, 0.5), r.uniform(0.1, 2), r.uniform(-0.5, 0.5)]
        motion = shots.aimed(start, end, r.choice((0.3, 0.6, 1.2, 2, 3)))
        owner = f',Owner:{uuid_of(name)}' if r.random() < 0.2 else ''
        orders.setdefault(t, []).append(f'execute at {name} run summon {what} {" ".join(f"~{v:.3f}" for v in start)} {{UUID:[I;{n},{100 + t + 200 * (who == "V")},0,7],Motion:{motion}{owner}{"," * bool(more)}{more}}}')
        if r.random() < 0.15: orders[t].append(f'effect give {name} instant_health')
    if STEER: orders[START - 2] = [f'item replace entity {name} weapon.offhand with {"warped_fungus" if ride == "strider" else "carrot"}_on_a_stick', f'ride {name} mount @e[tag=r{n},limit=1]']
    return does, orders, mode, ride


def touches(r, n, name, does, orders, mode):
    """They stay beside it, click and hit it. What falls or flies out of it goes where chance takes it: it is gone at once."""
    kind, *takes = TAKES[(n + cf.SEED * 13) % len(TAKES)].split()
    its = f'@e[tag=r{n},limit=1]'
    RIDES[kind] = 'attributes:[{id:max_health,base:20d},{id:movement_speed,base:0.2d},{id:jump_strength,base:0.6d}],Strength:3,' * (kind in HORSES) + r.choice(('', '', 'Age:-24000,', OWNED, OWNED, OWNED, 'Health:1f,', 'equipment:{{saddle:{{id:saddle}}}},' + OWNED)).format(owner=uuid_of(name))
    does[START - 4] = [('move', None, None, False)]
    for t in range(START, TICKS):
        does[t] = acts = []
        k = r.random()
        if k < 0.5: acts.append(('touch', int(r.random() < 0.2), r.random() < 0.15))
        elif k < 0.6: acts.append(('strike',))
        elif k < 0.65: acts.append(('use', int(r.random() < 0.2)))
        elif k < 0.68: acts.append(('hand', r.choice((6, 8))))
        elif k < 0.73: acts.append(('move', (r.uniform(-0.3, 0.3), -0.5, r.uniform(-0.3, 0.3)), (r.uniform(-60, 60), r.uniform(-20, 20)), True))
        if t % 10 == 9 and 'move' not in [a[0] for a in acts]: acts.append(('move', (0, -2, 0), None, True))
        # (Off its back again, and the screens shut.)
        if t % 16 == 0: acts.append(('input', 0x20))
        if t % 16 == 2: acts.append(('input', 0))
        if t % 5 == 0: acts.append(('shut',))
    for t in range(START - 1, TICKS):
        orders[t] = [f'execute at {name} run kill @e[type=item,distance=..12]', f'execute at {name} run kill @e[type=experience_orb,distance=..12]']
        if (t - START) % 9 == 0: orders[t] += [f'item replace entity {name} {r.choice(("weapon.mainhand", "weapon.mainhand", "weapon.offhand"))} with {r.choice(takes * 3 + ANYTHING)}{r.choice(("", " 5"))}']
        if (t - START) % 20 == 0: orders[t] += [f'execute unless predicate {{type:entity_properties,entity:this,predicate:{{vehicle:{{}}}}}} at {its} run tp {name} ~1.6 ~ ~{r.choice((0, 0.5, -0.5))}'.replace('execute unless', f'execute as {name} unless')]
        if r.random() < 0.02: orders[t] += [f'data merge entity {its} {{{r.choice(("Age:0", "Age:-24000", "InLove:600", "Health:1f", "Sheared:0b", "Sheared:1b", "Fire:40s", "Invulnerable:1b", "Invulnerable:0b"))}}}']
    return does, orders, mode, kind


def uuid_of(name):
    u = uuid.UUID(bytes=hashlib.md5(b'OfflinePlayer:' + name.encode()).digest(), version=3).bytes
    return '[I;' + ','.join(map(str, struct.unpack('>iiii', u))) + ']'


def some_use(r):
    k = r.random()
    if k < 0.4: return ('use', int(r.random() < 0.3))
    if k < 0.5: return ('hand', 6)  # (Lets go.)
    if k < 0.57: return ('hand', 8)  # (Swaps hands.)
    if k < 0.62: return ('hold', r.choice((0, 0, 3)))
    near = r.randrange(-2, 3), r.randrange(-2, 3), r.randrange(-2, 3)
    if k < 0.8: return ('click', int(r.random() < 0.2), near, r.randrange(6))
    return ('dig', r.choice((0, 0, 0, 1, 2, 3, 3)), near, r.randrange(6))


FLOOR = ['stone', 'soul_sand', 'magma_block', 'slime_block', 'honey_block', 'ice', 'blue_ice', 'mud', 'dirt_path', 'farmland', 'hay_block', 'soul_soil', 'white_wool', 'sculk', 'glass', 'gravel', 'grass_block', 'oak_leaves', 'copper_grate', 'water', 'water', 'lava', 'powder_snow']
CLIMBED = ['ladder[facing=north]', 'vine[south=true]', 'scaffolding', 'twisting_vines_plant', 'weeping_vines_plant', 'cave_vines_plant', 'water', 'cobweb', 'honey_block', 'bubble_column', 'oak_trapdoor[open=true]', 'iron_chain']


def terrain(n):
    """What stands in a lane, {place: block}. (Where they come to is free.)"""
    r = random.Random(cf.SEED * 104729 + n)
    blocks, place = {}, lambda: (r.randrange(cf.W), r.randrange(cf.W))
    for _ in range(18):
        (x, z), what = place(), r.choice(FLOOR)
        for dx in range(r.randrange(1, 5)):
            for dz in range(r.randrange(1, 5)): blocks[x + dx, -1, z + dz] = what
    for _ in range(30):
        x, z = place()
        blocks[x, 0, z] = r.choice(cf.GROUND)
    for _ in range(6):
        (x, z), what = place(), r.choice(CLIMBED)
        for y in range(r.randrange(2, 7)): blocks[x, y, z], blocks[x, y, z + 1] = what, 'stone'
    return {p: b for p, b in blocks.items() if 0 <= p[0] < cf.W and 0 <= p[2] < cf.W and not (5 <= p[0] <= 9 and 5 <= p[2] <= 9)}


class Eye(cw.Watcher):
    """What the server says at once to what somebody did belongs to the next tick: vanilla looks at it only then."""

    def norm(self, name, d):
        if name == 'system_chat' and b'a tick' in d: self.marked = time.time()
        late = bool(ITEMS and self.tick) and time.time() > self.marked + 0.11
        self.tick += 1.5 * late
        try: return super().norm(name, d)
        finally: self.tick -= 1.5 * late


OF_ONE = set('''set_entity_data update_attributes entity_event damage_event hurt_animation update_mob_effect remove_mob_effect set_entity_motion set_equipment
swing_animation set_passengers projectile_power'''.split())
UNHEARD = set('''move_entity_pos move_entity_pos_rot move_entity_rot rotate_head entity_position_sync teleport_entity add_entity remove_entities initialize_border recipe_book_add
update_recipes update_advancements update_tags login respawn set_default_spawn_position player_info_update player_info_remove move_minecart_along_track block_event level_particles
custom_payload debug_sample resource_pack_push store_cookie waypoint system_chat'''.split())


class Own(Eye):
    """What a player is told, apart from how others move: told by hand, it has no connection."""

    def __init__(self, of, lane):
        self.of, self.lane, self.marked, self.name = of, lane, 0, of.name + ' own'
        self.tick, self.notes, self.lane_of, self.told, self.usual, self.ents, self.id, self.unfelt = 0, [], {}, {}, {}, {}, None, set()
        self.has, self.able = {}, {}

    def slots(self, name, d):
        """What is new in the slots: vanilla also tells all of them at once, and some twice."""
        w, j = rvi(d, 0)
        _, j = rvi(d, j)
        if name == 'container_set_slot':
            new = {(w, struct.unpack_from('>h', d, j)[0]): d[j + 2:].hex()}
        else:
            n, j = rvi(d, j)
            new = {}
            for i in range(n):
                k = self.stack_end(d, j)
                if k == len(d) and i < n - 1: return ['all slots, some with components']
                new[w, i], j = d[j:k].hex(), k
        out = [f'window {w} slot {i}: {v}' for (w, i), v in new.items() if self.has.get((w, i), '00') != v]
        self.has.update(new)
        return out

    def hears(self, name, d):
        self.id = self.of.id
        if name == 'system_chat' and b'a tick' in d:
            self.marked, self.tick = time.time(), self.tick + 1
            return
        if name in ('add_entity', 'remove_entities'): java_diff.Bot.norm(self, name, d)
        if name == 'remove_entities':
            n, j = rvi(d, 0)
            for _ in range(n):
                gone, j = rvi(d, j)
                self.ents.pop(gone, None)
        if name == 'respawn': self.told = {}
        if name in UNHEARD or name in cw.SKIP or not self.tick: return
        if name in OF_ONE and (struct.unpack_from('>i', d)[0] if name == 'entity_event' else rvi(d, 0)[0]) != self.id: return
        late = time.time() > self.marked + 0.11
        self.tick += 1.5 * late
        said = self.slots(name, d) if name in ('container_set_content', 'container_set_slot') else java_diff.Bot.norm(self, name, d)
        if name in ('player_abilities', 'set_experience'): said, self.able[name] = [] if said == self.able.get(name) else said, said
        if name == 'block_update' and self.of.pos:
            # (What is below who stands on air, told every 200 ticks: not the same ones.)
            at = java_diff.javabot.unpos(struct.unpack_from('>q', d)[0])
            if all(abs(a - b) <= c for a, b, c in zip((at[0] + 0.5, at[1] + 1, at[2] + 0.5), self.of.pos, (0.8, 0.5, 0.8))): said = []
        # (A client is silent about whom it does not know.)
        if name == 'sound_entity' and re.search(' from [?<]', said): said = []
        for one in said if isinstance(said, list) else [said]: self.note(self.lane, self.name, name, re.sub('^me ', self.of.name + ' ', one))
        self.tick -= 1.5 * late


class Walker(java_diff.Bot):
    """Does what is due when the server says that a tick has begun."""

    def __init__(self, name, lane):
        self.tick, self.does, self.dead = 0, {}, 0
        low = (0.3, 0.0, 0.3) if TERRAIN or TOUCH else (1.0, 1.0, 1.0)
        self.box = [(c + b, c + top) for c, b, top in zip(cw.corner(lane), low, (cf.W - 1.0, cf.H - 2.5, cf.W - 1.0))]
        self.due, self.late, self.other, self.under, self.back, self.up, self.at = [], (0.06 if name[0] == 'W' else 0.09) + 0.07 * bool(ITEMS), None, None, [], None, (0, 0, 0)
        self.own, self.beside, self.mine = None, None, lane
        self.name = name
        self.own = Own(self, lane)
        super().__init__(name)

    def send(self, what, data=b''):
        # (Vanilla looks at what came once a tick: someone sent back is there no sooner than in the next one.)
        if what in (0, 44) and self.tick: self.back.append((what, data))
        else: super().send(what, data)

    def pump(self, secs):
        super().pump(secs)
        # (Once that tick is surely over.)
        while self.due and time.time() >= self.due[0][0]:
            t = self.due.pop(0)[1]
            while self.back: super().send(*self.back.pop(0))
            if t == self.up: self.send(12, vi(0))
            for a in self.does.get(t, ()):
                if t > self.dead: self.act(a)
            self.send(13)

    def norm(self, name, d):
        if OWN: self.own.hears(name, d)
        if name == 'system_chat' and b'a tick' in d:
            self.tick += 1
            self.due.append((time.time() + self.late, self.tick))
        elif TOUCH and name == 'add_entity':
            i, j = rvi(d, 0)
            if struct.unpack_from('>iiii', d, j) == (self.mine, 1, 0, 7): self.beside = i
        elif name == 'mount_screen_open': self.window = rvi(d, 0)[0]
        elif name == 'system_chat' and b'mount is' in d:
            self.under = [float(v) for v in re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', cw.pieces(d))]
        elif ITEMS and name == 'player_rotation':
            # (Items are used where they look.)
            yaw, by, pitch, by_too = struct.unpack('>f?f?', d)
            self.rot = [yaw + self.rot[0] * by, min(max(pitch + self.rot[1] * by_too, -90.0), 90.0)]
        elif name == 'player_combat_kill':
            # (They get up at once or later, and do nothing until they surely are back. A body is gone after a second.)
            wait = random.Random(self.name + str(self.tick)).choice((0, 0, 1, 3, 8, 19, 20, 24))
            self.dead, self.up = self.tick + wait + 1, self.tick + wait
            if not wait: self.send(12, vi(0))
        return []

    def act(self, a):
        if a[0] == 'input': self.send(43, bytes([a[1]]))
        elif a[0] == 'command': self.send(42, vi(self.id) + vi(a[1]) + vi(0))
        elif a[0] == 'swing': self.send(46)
        elif a[0] == 'touch':
            if self.beside: self.send(26, vi(self.beside) + vi(a[1]) + b'\0' + bytes([a[2]]))
        elif a[0] == 'strike':
            if self.beside: self.send(1, vi(self.beside))
        elif a[0] == 'shut': self.send(19, vi(self.window or 0))
        elif a[0] in ('use', 'hand', 'click', 'dig'):
            self.dig_seq += 1
            seq = vi(self.dig_seq)
            if a[0] == 'use': self.send(67, vi(a[1]) + seq + struct.pack('>ff', *self.rot))
            elif a[0] == 'hand': self.send(41, vi(a[1]) + javabot.pos_long(0, 0, 0) + b'\0' + vi(0))
            elif self.pos:
                # (What they began to dig they go on with.)
                if a[0] == 'click' or a[1] == 0: self.at = [int(p // 1) + d for p, d in zip(self.pos, a[2])]
                at = javabot.pos_long(*self.at)
                if a[0] == 'click': self.send(66, vi(a[1]) + at + vi(a[3]) + struct.pack('>fff', 0.5, 0.5, 0.5) + b'\0\0' + seq)
                else: self.send(41, vi(a[1]) + at + bytes([a[3]]) + seq)
        elif a[0] == 'hit':
            if self.tick > self.other.dead: self.send(1, vi(self.other.id))
        elif a[0] == 'leap': self.send(42, vi(self.id) + vi(a[1]) + vi(a[2]))
        elif a[0] == 'paddle': self.send(35, bytes([a[1] & 1, a[1] >> 1]))
        elif a[0] == 'steer':
            if self.under:
                self.under = [min(max(p + s, lo + 0.4), hi - 0.4) for p, s, (lo, hi) in zip(self.under, a[1], self.box)]
                self.send(34, struct.pack('>dddff', *self.under, self.rot[0] + a[2][0], a[2][1]) + bytes([a[3]]))
        elif a[0] == 'hold': self.send(54, struct.pack('>h', a[1]))
        elif self.pos:
            _, step, turn, ground = a
            # (Never through a wall of the lane.)
            if step: self.pos = [min(max(p + s, lo), hi) if lo - 1 <= p <= hi + 1 else p for p, s, (lo, hi) in zip(self.pos, step, self.box)]
            if turn: self.rot = [self.rot[0] + turn[0], min(max(self.rot[1] + turn[1], -90.0), 90.0)]
            at, rot, g = struct.pack('>ddd', *self.pos), struct.pack('>ff', *self.rot), bytes([ground])
            if step and turn: self.send(31, at + rot + g)
            elif step: self.send(30, at + g)
            elif turn: self.send(32, rot + g)
            else: self.send(33, g)


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    pack = f'{folder}/world/datapacks/s'
    os.makedirs(f'{pack}/data/s/function')
    open(f'{pack}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 1, "max_format": 999}}')
    lanes = [n for n in range(cf.COUNT) if not cw.LANE or n == int(cw.LANE)]
    build, clock, lives = [], {}, {(w, n): life(n, w) for n in lanes for w in WHO}
    groups = sorted({(n % 8 // 2, n // 8 // 2) for n in lanes})
    for n in lanes:
        x, y, z = cw.corner(n)
        ride = lives['W', n][3]
        build += [f'fill {x - 1} {y - 1} {z - 1} {x + cf.W} {y + cf.H} {z + cf.W} barrier', f'fill {x} {y} {z} {x + cf.W - 1} {y + cf.H - 1} {z + cf.W - 1} air']
        if TERRAIN:
            build += [f'fill {x - 1} {y - 2} {z - 1} {x + cf.W} {y - 2} {z + cf.W} barrier']
            build += [f'setblock {x + a} {y + b} {z + c} {what}' for (a, b, c), what in sorted(terrain(n).items(), key=lambda e: e[0][1])]
            # (What cannot stay there falls off, anywhere.)
            for t in (START - 6, START - 3): clock.setdefault(t, []).append('kill @e[type=item]')
        # They come from elsewhere: what is told of them starts to count then.
        clock.setdefault(1, []).append(f'summon {ride} {x + 4}.5 {y} {z + 4}.5 {{Tags:[r{n}],UUID:[I;{n},1,0,7],NoAI:1b,{RIDES[ride]}Silent:{int(not TOUCH)}b}}')
        for w in WHO:
            _, orders, mode, _ = lives[w, n]
            clock[1].extend([f'gamemode {mode} {w}{n}', f'execute in overworld run tp {w}{n} {x + 7}.5 {y} {z + 7 + (w == "V")}.5 0 0'])
            for t, c in orders.items(): clock.setdefault(t, []).extend(c)
            # (Where the server has what they steer is where they go on from.)
            if STEER:
                for t in range(START - 1, TICKS): clock.setdefault(t, []).insert(0, f'tellraw {w}{n} ' + json.dumps(['mount is ', {'nbt': 'Pos', 'entity': f'@e[tag=r{n},limit=1]'}]))
            for who, name in ((f'{w}{n}', f'{w}{n}'), (f'R{n}', f'@e[tag=r{n},limit=1]'))[:2 if STEER or SPEEDS == '2' else 1] if SPEEDS else ():
                ask = json.dumps([f'speed {who} ', {'nbt': 'Motion', 'entity': name}, ' ground ', {'nbt': 'OnGround', 'entity': name}] + [' at ', {'nbt': 'Pos', 'entity': name}] * (SPEEDS == '2'))
                for t in range(START, TICKS): clock.setdefault(t, []).insert(0, f'tellraw @a[name=P{groups.index((n % 8 // 2, n // 8 // 2))}] {ask}')
    start = [f'schedule function s:at{t} {t + 1}t append' for t in range(1, TICKS + 2)]
    files = [('build', build), ('start', start)] + [(f'at{t}', ['tellraw @a "a tick"'] + clock.get(t, [])) for t in range(1, TICKS + 2)]
    for name, lines in files: open(f'{pack}/data/s/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
    s = ws.Server(kind, folder, where, 'flat', 'false')
    for c in ('spawn_mobs false', 'random_tick_speed 0', 'advance_time false', *(('block_drops false',) if ITEMS else ()), 'max_block_modifications 100000', 'natural_health_regeneration false', 'keep_inventory true', 'show_death_messages false', 'immediate_respawn true', 'respawn_radius 0', 'show_advancement_messages false'): s.cmd(f'gamerule {c}')
    s.cmd('tick unfreeze')
    rows = (cf.COUNT + 7) // 8
    for row in range(rows): s.cmd(f'forceload add 0 {row * cf.APART} 255 {row * cf.APART + 31}')
    s.cmd('execute in the_nether run forceload add 0 0 15 15')
    s.cmd('execute in the_nether run fill 2 99 2 13 102 13 barrier')
    s.cmd('execute in the_nether run fill 3 100 3 12 101 12 air')
    s.cmd('function s:build')
    bots, walkers = [], {}

    def pump(secs):
        end = time.time() + secs
        while time.time() < end:
            for b in bots: b.pump(0.0005)

    def join(bot):
        with ws.JOIN:
            javabot.HOST, javabot.PORT = '127.0.0.1', ws.PORTS[kind][0]
            bots.append(b := bot())
        b.sock.settimeout(0.0005)
        while not b.pos: pump(0.1)
        return b
    eyes = []
    for i, (a, b) in enumerate(groups):
        eyes.append(join(lambda: Eye(f'P{i}')))
        s.cmd(f'gamemode spectator P{i}')
        s.cmd(f'tp P{i} {(a * 2 + 1) * cf.APART - 0.5} {cf.BASE + 3} {(b * 2 + 1) * cf.APART - 0.5}')
    for n in lanes:
        x, y, z = cw.corner(n)
        for w in WHO:
            walkers[w, n] = b = join(lambda: Walker(f'{w}{n}', n))
            b.does = lives[w, n][0]
            s.cmd(f'execute in the_nether run tp {w}{n} {n % 8 + 4} 100 {n // 8 % 8 + 4}')
            s.cmd(f'spawnpoint {w}{n} {x + 7} {y} {z + 7 + (w == "V")}')
            for e in eyes: e.lane_of[b.id], e.ents[b.id], e.usual[b.id] = n, f'{w}{n}', 2
        if PAIRS: walkers['W', n].other, walkers['V', n].other = walkers['V', n], walkers['W', n]
    pump(5)
    s.cmd(f'tick rate {4 if ITEMS else 5}')
    if 'Failed to load function' in open(f'{folder}/server.log').read(): print(f'A FUNCTION IS WRONG: {folder}/server.log', flush=True)
    s.cmd('function s:start')
    try:
        while eyes[0].tick <= TICKS: pump(0.1)
    except EOFError:
        s.stop()
        raise
    for mine, bot in [({b * 16 + a * 2, b * 16 + a * 2 + 1, b * 16 + 8 + a * 2, b * 16 + 9 + a * 2}, eye) for (a, b), eye in zip(groups, eyes)] + [({n}, b.own) for (_, n), b in walkers.items() if OWN]:
        for t, late, lane, who, name, said in ((int(n[0]), n[0] % 1 > 0, *n[1:]) for n in bot.notes):
            said = re.sub(r'<(\d+)>', lambda m: bot.ents.get(int(m[1]), '?'), said)
            if name == 'add_entity' and who[0] in WHO: said = said[:-4]  # (Their heads start anywhere.)
            # (The colours of effects come in no order.)
            said = re.sub(r'(?<=t17=0[2-9])(1cff[0-9a-f]{6})+', lambda m: ''.join(sorted(re.findall('.{10}', m[0]))), said)
            if said.endswith('data 0 0') and '2001 at' in said: continue  # (Air that breaks.)
            # (Vanilla swings twice when something is done to a block, and still says which hand it was when nothing is used.)
            if name == 'swing_animation' and out[lane] and (t, who, name, said) in out[lane][-9:]: continue
            if name == 'set_entity_data' and said.endswith(' 8=2'): said = said[:-1] + '0'
            # (Flint says it at once when an item is used up.)
            if kind == 'flint' and who[0] in WHO and said.endswith(' 8=0') and not late: t += 1
            # (What falls out of it flies where chance has it.)
            if TOUCH and (who in ('item?', 'experience_orb?', 'player?') or 'sound' in name and '.ambient' in said): continue
            if name == 'player_position': said = ' '.join(f'{v:.5f}' for v in struct.unpack_from('>6d', bytes.fromhex(said))) + said[96:]
            if name == 'explode': said = said[:48]  # (How many blocks it reached is a throw of dice.)
            if lane in mine and START <= t <= TICKS and not (cw.BUT and re.search(cw.BUT, f'{who} {name} {said}')): out[lane].append((t, who, name, said))
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    cw.read_reports(sys.argv[6])
    Walker.names, Walker.kinds = cw.Watcher.names, cw.Watcher.kinds
    said = [collections.defaultdict(list) for _ in range(3)]
    jobs = [threading.Thread(target=run, args=j) for j in ((k, f'{work}/{k}', w, o) for k, w, o in zip(('vanilla', 'twin', 'flint'), (vanilla, vanilla, flint), said))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    cw.compare(said, lambda n: life(n)[2], lambda n, who: '')


if __name__ == '__main__':
    main()
