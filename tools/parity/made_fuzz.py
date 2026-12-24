#!/usr/bin/env python3
"""Made-up items in play: a stick that is eaten, worn, thrown or held up as a shield, a stone that is a weapon ...

  made_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. Any item gets one to three
components it does not come with (the values are item_values.py's), and then players use it in the air, on blocks and on mobs, hit,
dig, wear, drop and swap it, mobs hold and wear it, dispensers fire it, hoppers and furnaces take it. All that three players are
told must be the same, and so must what is saved of the items. PART=consumable,weapon takes these components only.
WIRE=1 goes through all the values once instead (LENGTH=100, 5 batches): how is each of them sent?
"""
import os
import random
import struct
import time

import command_fuzz as cz
import item_values
import told_fuzz as tf
from decor_fuzz import lp_vec3
from javabot import pos_long, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
# What an item does (three times as likely), and what it only looks like or says.
DOES = '''max_stack_size max_damage damage unbreakable intangible_projectile glider use_effects minimum_attack_charge damage_type enchantments can_break can_place_on attribute_modifiers food consumable use_remainder
use_cooldown damage_resistant tool weapon attack_range equippable repairable death_protection blocks_attacks piercing_weapon kinetic_weapon attack_animation interact_animation block_transformer dispense_behavior dye
charged_projectiles bundle_contents potion_contents suspicious_stew_effects entity_data block_entity_data instrument ominous_bottle_amplifier jukebox_playable lodestone_tracker firework_explosion fireworks container
block_state break_sound compostable cooking_fuel brewing_fuel mob_visibility villager_food bucket_entity_data map_id recipes written_book_content writable_book_content'''.split()
LOOKS = 'custom_name item_name lore rarity item_model custom_data enchantment_glint_override tooltip_display trim dyed_color banner_patterns base_color profile pot_decorations custom_model_data stored_enchantments repair_cost'.split()
VALUES = {k: [v for v in item_values.GOOD[k] if 'nope' not in v] for k in DOES + LOOKS}
ITEMS = '''stick stick stone stone apple diamond_sword iron_axe iron_pickaxe iron_hoe iron_chestplate leather_helmet elytra shield bow crossbow trident mace iron_spear snowball egg ender_pearl wind_charge fire_charge potion splash_potion
lingering_potion glass_bottle honey_bottle milk_bucket water_bucket bucket bundle chest oak_log oak_sign pig_spawn_egg book writable_book written_book filled_map map armor_stand painting item_frame oak_boat minecart white_banner compass clock
brush shears flint_and_steel wolf_armor saddle white_carpet bone_meal honeycomb red_dye firework_rocket firework_star goat_horn spyglass fishing_rod name_tag lead music_disc_cat totem_of_undying carved_pumpkin player_head coal blaze_powder
enchanted_book suspicious_stew golden_apple chorus_fruit wheat_seeds cake ominous_bottle bread arrow tipped_arrow'''.split()
SLOTS = 'weapon.mainhand weapon.mainhand weapon.mainhand weapon.offhand weapon.offhand armor.head armor.chest armor.legs armor.feet hotbar.4'.split()
MOBS = {'cow': 'cow', 'zombie': 'husk', 'stand': 'armor_stand', 'wolf': 'wolf', 'villager': 'villager'}
BLOCKS = {'chest': (3, -60, 3), 'dispenser': (-3, -60, 3), 'furnace': (4, -60, 1), 'hopper': (-4, -59, 1), 'brewing_stand': (4, -60, -1), 'jukebox': (2, -60, -2), 'composter': (-2, -60, -2), 'chiseled_bookshelf': (3, -60, -2), 'decorated_pot': (-3, -60, -2),
          'lectern': (0, -60, -3), 'campfire': (1, -60, -3), 'water_cauldron': (-1, -60, -3), 'oak_shelf': (4, -60, 0), 'crafter': (-4, -60, 0)}
HOLDS = {'chest': 27, 'dispenser': 9, 'furnace': 3, 'hopper': 5, 'brewing_stand': 5, 'chiseled_bookshelf': 6, 'decorated_pot': 1, 'oak_shelf': 3, 'crafter': 9, 'jukebox': 1, 'campfire': 4, 'lectern': 1}
KINDS = 'player cow husk armor_stand wolf villager item_frame boat minecart'.split()
HURT = 'generic fall lava in_fire magic arrow mob_attack player_attack explosion sonic_boom starve cactus thorns'.split()


class Maker:
    def __init__(self, r):
        self.r, self.parts = r, [p for p in os.environ.get('PART', '').split(',') if p]
        self.made, self.next = [], []

    def item(self):
        r = self.r
        if self.made and r.random() < 0.35: return r.choice(self.made)
        pool = self.parts or DOES * 3 + LOOKS
        parts = {k: r.choice(VALUES[k]) for k in r.sample(pool, min(len(set(pool)), r.choice((1, 1, 2, 2, 3))))}
        self.made.append(f'{r.choice(ITEMS)}[{",".join(f"{k}={v}" for k, v in parts.items())}]')
        return self.made[-1]

    def step(self):
        r = self.r
        if self.next: return self.next.pop(0)
        of, item = lambda *a: r.choice(a), self.item
        w = 'Ann' if r.random() < 0.75 else 'Bob'
        other = 'Bob' if w == 'Ann' else 'Ann'
        near = of(*BLOCKS)
        x, y, z = BLOCKS[near]
        mob = f'@e[tag={of(*MOBS)},limit=1]'
        hand = of('weapon.mainhand', 'weapon.mainhand', 'weapon.offhand')
        have = f'item replace entity {w} {hand} with {item()} {of(1, 1, 3)}'
        h = int(hand.endswith('offhand'))
        air = f'!{w} throw {h} {of(0, 90, 180)} {of(0, 45, -60)}'
        onto = f'!{w} use {h} {x} {y} {z} {of(1, 1, 3)}'
        chains = [
            [have, air, f'!{w} wait {of(3, 12, 35)}', f'!{w} let'], [have, air, air], [have, air, f'!{w} wait 40'], [have, onto], [have, f'!{w} use {h} {of("0 -61 -1", "2 -61 1", "-2 -61 0")} 1'], [have, onto, onto],
            [have, f'!{w} touch {of(*range(9))} {h}', f'!{w} touch {of(*range(9))} {h}'], [f'item replace entity {w} weapon.mainhand with {item()}', f'!{w} wait {of(1, 15)}', f'!{w} hit {of(*range(6))}', f'!{w} hit {of(0, 1)}'],
            [f'item replace entity {w} weapon.mainhand with {item()}', f'!{w} dig {of("0 -61 1", "3 -60 3", "0 -61 -1", "-3 -60 -2")}', f'!{w} wait {of(5, 30)}', f'!{w} dug {of("0 -61 1", "3 -60 3", "0 -61 -1", "-3 -60 -2")}'],
            [f'item replace entity {w} {of(*SLOTS)} with {item()}', f'!{w} wait 2', f'!{other} hit 0', f'damage {w} {of(1, 4, 40)} {of(*HURT)}'], [have, air, f'!{w} wait 6', f'!{other} hit 0', f'damage {w} 4 {of("arrow", "mob_attack")} by {mob}'],
            [f'item replace entity {mob} {of("weapon.mainhand", "weapon.offhand", "armor.head", "armor.chest", "armor.body", "saddle")} with {item()}', f'damage {mob} {of(1, 5)} {of("player_attack by Bob", "in_fire", "fall", "arrow")}'],
            [f'item replace block -3 -60 3 container.{of(0, 4)} with {item()} {of(1, 2)}', 'setblock -3 -61 3 redstone_block', 'setblock -3 -61 3 stone'], [f'item replace block {x} {y} {z} container.{r.randrange(HOLDS.get(near, 1))} with {item()}', f'data get block {x} {y} {z}'],
            [f'item replace block 4 -60 1 container.1 with {item()}', 'item replace block 4 -60 1 container.0 with beef 2', '!Ann wait 20', 'data get block 4 -60 1'], [f'item replace block 4 -60 -1 container.4 with {item()}', '!Ann wait 5', 'data get block 4 -60 -1'],
            [f'give {w} {item()}', f'!{w} {of("drop 4", "drop 5", "swap")}'], [f'summon item {of(-1.5, 2.5)} -59 {of(-0.5, 1.5)} {{Item:{{id:stone}},Tags:[lies]}}', f'item replace entity @e[tag=lies,limit=1] contents with {item()}', 'damage @e[tag=lies,limit=1] 1 in_fire'],
            [f'item replace entity {w} hotbar.0 with {item()}', f'item replace entity {w} hotbar.1 with {item()}', f'!{w} click 36 0 0', f'!{w} click 37 {of(0, 1)} 0', f'!{w} click 36 0 0', f'!{w} close'], [f'item replace entity {w} hotbar.2 with {item()}', f'!{w} click 38 0 1'],
            [f'data get entity {w} {of("Inventory", "equipment", "SelectedItem", "active_effects", "foodLevel")}'], [f'data get entity {mob} {of("equipment", "Health", "active_effects")}'], [f'execute if items entity {w} {of("weapon", "armor.*", "container.*")} {of(*ITEMS)}'], [f'enchant {w} sharpness 1'],
            [f'gamemode {of("survival", "survival", "creative", "adventure")} {w}'], [f'effect clear {w}', f'effect give {w} instant_health 1 4'], [f'!{w} swap'], [f'!{w} hold {of(0, 0, 4)}'], [f'!{w} input {of(0, 32)}'], [f'clear {w}'], [f'item replace entity {w} weapon.mainhand from entity {mob} armor.head'],
        ]
        self.next = r.choice(chains)
        return self.next.pop(0)


def steps(n):
    if os.environ.get('WIRE'):
        # (Every value once, just held.)
        every = [f'item replace entity Ann weapon.mainhand with {"spawner" if k == "entity_data" else "stick"}[{k}={v}]' for k, l in item_values.GOOD.items() for v in l if 'nope' not in v]
        return every[n * LENGTH:][:LENGTH] or ['clear Ann']
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.step() for _ in range(LENGTH)]


class Side(tf.Side):
    def begin(self):
        s = self.server
        for c in ('gamerule block_drops true', 'gamerule spawn_monsters false', 'gamerule mob_griefing false', 'gamerule fire_spread_radius_around_player 0', 'gamerule natural_health_regeneration false', 'gamerule immediate_respawn true', 'gamerule keep_inventory false',
                  'gamerule random_tick_speed 0', 'gamerule tnt_explodes false', 'difficulty normal', 'time set noon', 'gamemode survival @a', 'effect clear @a', 'clear @a', 'xp set @a 0 levels', 'xp set @a 0 points', 'effect give @a instant_health 1 5',
                  'effect give @a saturation 1 20', 'execute in overworld run tp Ann 0.5 -60 0.5 0 0', 'execute in overworld run tp Bob 1.5 -60 1.5 180 0', 'fill -8 -60 -8 8 -52 8 air', 'fill -8 -61 -8 8 -61 8 stone'): s.cmd(c)
        for b in self.bots[:2]:
            b.close()
            b.send(43, b'\0')
            b.send(54, struct.pack('>h', 0))
        time.sleep(0.3)
        for _ in range(2): s.cmd('kill @e[type=!player]')
        s.cmd('clear @a')
        for b, p in BLOCKS.items(): s.cmd(f'setblock {" ".join(map(str, p))} {b}{"[level=2]" if "cauldron" in b else "[facing=up]" if b == "dispenser" else ""}')
        for i, (tag, kind) in enumerate(MOBS.items()):
            s.cmd(f'summon {kind} {(-1.5, 0.5, 2.5, -0.5, -2.5)[i]} -60 {(1.5, 2.5, 0.5, -1.5, 0.5)[i]} {{Tags:[{tag}],NoAI:1b,Silent:0b,PersistenceRequired:1b,attributes:[{{id:max_health,base:60}},{{id:knockback_resistance,base:1}}],Health:60f}}')
        s.cmd('summon item_frame 1 -59 -3 {Facing:0b,Tags:[frame]}')
        super().begin()

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, what, *more = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        n = [float(v) for v in more]
        if what in ('use', 'throw'): bot.dig_seq += 1
        if what == 'use': bot.send(66, vi(int(n[0])) + pos_long(*map(int, n[1:4])) + vi(int(n[4])) + struct.pack('>fff', 0.5, 0.5, 0.5) + b'\0\0' + vi(bot.dig_seq))
        elif what == 'throw': bot.send(67, vi(int(n[0])) + vi(bot.dig_seq) + struct.pack('>ff', n[1], n[2]))
        elif what == 'wait': time.sleep(n[0] / tf.RATE)
        elif what == 'click': bot.click(*map(int, n))
        elif what == 'close': bot.close()
        elif what in ('dig', 'dug'):
            bot.dig_seq += 1
            bot.send(41, vi(0 if what == 'dig' else 3) + pos_long(*map(int, n)) + b'\1' + vi(bot.dig_seq))
        elif what in ('drop', 'swap', 'let'): bot.send(41, vi({'swap': 8, 'let': 6}.get(what) or int(n[0])) + pos_long(0, 0, 0) + b'\0' + vi(0))
        elif what == 'hold': bot.send(54, struct.pack('>h', int(n[0])))
        elif what == 'input': bot.send(43, bytes([int(n[0])]))
        elif what in ('hit', 'touch'):
            near = sorted((KINDS.index(bot.ent(i)), *(round(v / 4096, 1) for v in s.at), i) for i, s in list(bot.stands.items()) if bot.ent(i) in KINDS)
            if near:
                e = near[int(n[0]) % len(near)][-1]
                bot.send(1, vi(e)) if what == 'hit' else bot.send(26, vi(e) + vi(int(n[1])) + lp_vec3(0.0, 0.5, 0.0) + b'\0')
        time.sleep(3 / tf.RATE)
        return ''


if __name__ == '__main__':
    tf.main(Side, steps)
