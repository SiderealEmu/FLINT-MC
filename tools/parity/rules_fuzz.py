#!/usr/bin/env python3
"""Playing under game rules that change at random: what falls, hurts, breaks, is said and is lost.

  rules_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. A rule is set, then
something happens that hangs on it: players are hurt, killed and born again, hit each other, dig, blow things up, type
commands, throw pearls; things are shot, trampled and washed together. All that three players are told must be the same, and so
must what players and blocks have saved afterwards.
"""
import random
import re
import time

import told_fuzz as tf
from javabot import pos_long, st, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
# (What a batch begins with: vanilla's own, but for what is chance or takes its time.)
USUAL = dict(block_drops='true', mob_drops='true', entity_drops='true', block_explosion_drop_decay='true', mob_explosion_drop_decay='true', tnt_explosion_drop_decay='false', command_blocks_work='true', command_block_output='true',
             drowning_damage='true', elytra_movement_check='true', ender_pearls_vanish_on_death='true', fall_damage='true', fire_damage='true', freeze_damage='true', global_sound_events='true', immediate_respawn='false', keep_inventory='false',
             lava_source_conversion='false', limited_crafting='false', locator_bar='true', log_admin_commands='true', mob_griefing='true', natural_health_regeneration='true', player_movement_check='true', players_sleeping_percentage='100',
             projectiles_can_break_blocks='true', pvp='true', reduced_debug_info='false', send_command_feedback='true', show_advancement_messages='true', show_death_messages='true', tnt_explodes='true', water_source_conversion='true')
FIXED = 'spawn_mobs false,advance_time false,advance_weather false,random_tick_speed 0,respawn_radius 0,spawn_monsters false,fire_spread_radius_around_player 0'.split(',')
THINGS = '''diamond_sword[enchantments={"minecraft:vanishing_curse":1}] stone iron_helmet ender_pearl wooden_pickaxe bread flint_and_steel totem_of_undying diamond_pickaxe[enchantments={"minecraft:silk_touch":1}] air
elytra[enchantments={"minecraft:binding_curse":1,"minecraft:vanishing_curse":1}] iron_axe'''.split()


class Maker:
    def __init__(self, r):
        self.r, self.next = r, []

    def of(self, *what):
        return self.r.choice(what)

    def rule(self, *names):
        """One of these rules, or any."""
        r = self.r
        name = self.of(*(names or USUAL))
        value = self.of(0, 1, 50, 51, 100, 101) if name == 'players_sleeping_percentage' else self.of('true', 'false')
        return f'gamerule {name} {value}'

    def who(self):
        return self.of('Ann', 'Ann', 'Bob')

    # Each of these says which rules it hangs on, and what happens.
    def hurt(self):
        w = self.who()
        kind = self.of('drown', 'fall', 'on_fire', 'in_fire', 'lava', 'freeze', 'hot_floor', 'stalagmite', 'ender_pearl', 'campfire', 'generic', 'starve', 'dry_out', 'fly_into_wall', 'out_of_world')
        return ('drowning_damage', 'fall_damage', 'fire_damage', 'freeze_damage'), [f'damage {w} {self.of(1, 3, 3, 30)} {kind}', f'data get entity {w} Health']

    def die(self):
        w = self.who()
        return ('keep_inventory', 'immediate_respawn', 'show_death_messages', 'ender_pearls_vanish_on_death'), [
            f'item replace entity {w} {self.of("hotbar.0", "armor.head", "armor.chest", "inventory.5", "weapon.offhand")} with {self.of(*THINGS)}', f'xp {self.of("add", "set")} {w} {self.of(3, 7, 40)} levels',
            *([f'item replace entity {w} hotbar.0 with ender_pearl', f'!{w} throw 0 -80'] if self.r.random() < 0.3 else []),
            self.of(f'kill {w}', f'damage {w} 100 {self.of("generic", "fall", "lava", "player_attack by " + ("Bob" if w == "Ann" else "Ann"), "arrow", "magic")}'),
            f'data get entity {w} Inventory', f'data get entity {w} XpLevel']

    def fight(self):
        w = self.who()
        return ('pvp',), [f'item replace entity {w} weapon.mainhand with {self.of("diamond_sword", "stick", "snowball", "iron_axe", "air")}', self.of(f'!{w} hitplayer', f'!{w} hitplayer', f'!{w} throw {-45 if w == "Ann" else 135} 10')]

    def dig(self):
        w = self.who()
        block = self.of('torch', 'short_grass', 'tnt', 'tnt[unstable=true]', 'wheat[age=7]', 'poppy', 'redstone_wire', 'scaffolding', 'slime_block', 'flower_pot', 'chest{Items:[{Slot:0b,id:"stone",count:3}]}'.replace(' ', ''))
        return ('block_drops', 'tnt_explodes', 'entity_drops'), [f'gamemode {self.of("survival", "survival", "creative")} {w}', f'setblock 2 -60 3 {block}', self.of(f'!{w} dig 2 -60 3', 'setblock 2 -60 3 air destroy', 'setblock 2 -61 3 air')] + ['setblock 2 -61 3 obsidian']

    def boom(self):
        w = self.who()
        lit = self.of([f'item replace entity {w} weapon.mainhand with {self.of("flint_and_steel", "fire_charge")}', 'setblock -3 -60 3 tnt', f'!{w} use -3 -60 3 1'], ['setblock -3 -60 3 tnt', 'setblock -2 -60 3 redstone_block'],
                      ['summon tnt -3 -60 3 {fuse:2}'], ['summon creeper -3 -60 3 {Fuse:2s,ignited:1b}'], ['summon tnt_minecart -3 -60 3 {fuse:3}'], ['summon wind_charge -3 -59 3 {Motion:[0d,-1d,0d]}'],
                      ['summon end_crystal -3 -60 3', 'damage @e[type=end_crystal,limit=1] 1'])
        return ('tnt_explodes', 'mob_griefing', 'block_explosion_drop_decay', 'tnt_explosion_drop_decay', 'mob_explosion_drop_decay', 'projectiles_can_break_blocks'), [*lit, f'!{w} wait 12', 'setblock -3 -60 3 air', 'setblock -2 -60 3 air', 'kill @e[type=item]']

    def shoot(self):
        block, shot = self.of(('decorated_pot', 'arrow'), ('chorus_flower', 'arrow'), ('chorus_flower', 'snowball'), ('decorated_pot', 'egg'), ('tnt', 'small_fireball'), ('stone', 'small_fireball'), ('oak_trapdoor', 'wind_charge'),
                              ('decorated_pot', 'wind_charge'), ('candle[lit=true]', 'wind_charge'), ('stone', 'wither_skull'), ('campfire[lit=false]', 'small_fireball'))
        by = self.of('', '', ',Owner:[I;1,2,3,4]')
        return ('projectiles_can_break_blocks', 'mob_griefing', 'tnt_explodes', 'block_drops'), [f'setblock 5 -60 -3 {block}', f'summon {shot} 5.5 -59.6 -1.5 {{Motion:[0d,0d,-0.9d]{by}}}', '!Ann wait 8', 'setblock 5 -60 -3 air', 'kill @e[type=item]']

    def trample(self):
        return ('mob_griefing', 'fall_damage', 'block_drops'), ['setblock 5 -61 3 farmland', 'setblock 5 -60 3 wheat[age=3]', f'summon {self.of("cow", "zombie", "fox")} 5.5 {self.of(-56, -52)} 3.5 {{NoAI:{self.of(0, 0, 1)}b}}', '!Ann wait 16', 'kill @e[type=!player]', 'setblock 5 -60 3 air']

    def pick_up(self):
        mob = self.of('zombie', 'skeleton', 'piglin', 'allay')
        return ('mob_griefing', 'mob_drops'), [f'summon {mob} -5.5 -60 -3.5 {{CanPickUpLoot:1b,PersistenceRequired:1b,NoAI:1b,Tags:["p"]}}', f'summon item -5.5 -60 -3.5 {{Item:{{id:"{self.of("iron_helmet", "stone", "gold_ingot")}"}},PickupDelay:0s}}', '!Ann wait 6',
                                              'data get entity @e[tag=p,limit=1] equipment', self.of('kill @e[tag=p]', 'damage @e[tag=p,limit=1] 100 player_attack by Ann'), '!Ann wait 25', 'kill @e[type=!player]']

    def drop(self):
        mob = self.of('cow', 'armor_stand', 'chest_minecart', 'oak_boat', 'sheep', 'item_frame', 'painting', 'zombie', 'iron_golem')
        more = {'chest_minecart': ',Items:[{Slot:0b,id:"stone"}]', 'zombie': ',equipment:{mainhand:{id:"iron_sword"}},drop_chances:{mainhand:2f}'}.get(mob, '')
        return ('mob_drops', 'entity_drops', 'show_death_messages'), [f'summon {mob} -5.5 -60 0.5 {{NoAI:1b,CustomName:"Moo"{more}}}', self.of('kill @e[type=!player]', f'damage @e[type={mob},limit=1] 100 player_attack by {self.who()}', f'damage @e[type={mob},limit=1] 100 fall'),
                                                                     '!Ann wait 25', 'kill @e[type=!player]']

    def pet(self):
        return ('show_death_messages', 'mob_drops'), [f'summon {self.of("wolf", "cat", "parrot")} -5.5 -60 0.5 {{NoAI:1b,CustomName:"Rex",Owner:"{self.who()}"}}', self.of('kill @e[type=!player]', 'damage @e[type=!player,limit=1] 100 lava', 'damage @e[type=!player,limit=1] 100 player_attack by Bob')]

    def pool(self):
        fluid = self.of('water', 'lava')
        return ('water_source_conversion', 'lava_source_conversion'), [f'setblock -6 -61 -6 {fluid}', f'setblock -4 -61 -6 {fluid}', f'!Ann wait {12 if fluid == "water" else 65}', 'setblock -6 -61 -6 air', '!Ann wait 30', 'fill -6 -61 -6 -4 -61 -6 air']

    def type(self):
        w = self.who()
        c = self.of('time set 6000', 'give @s stone', 'gamerule pvp', 'say hi', 'xp add @s 1', 'kill @e[type=pig]', 'me waves', 'nothing', 'tp @s ~ ~ ~', 'effect give @s speed', 'setblock 6 -60 6 stone')
        return ('log_admin_commands', 'send_command_feedback', 'command_block_output'), [f'{self.of("op", "op", "deop")} {w}', f'!{w} type {c}']

    def block_says(self):
        return ('command_block_output', 'command_blocks_work', 'log_admin_commands', 'send_command_feedback'), [
            'setblock 6 -60 -6 air', f'setblock 6 -60 -6 {self.of("", "repeating_", "chain_")}command_block{{Command:"{self.of("say hi", "time set 1000", "nothing", "xp add Ann 1", "give Bob stick")}",auto:{self.of("0b", "1b")}}}', 'setblock 6 -60 -5 redstone_block',
            'data get block 6 -60 -6 LastOutput', 'fill 6 -60 -6 6 -60 -5 air']

    def tell(self):
        w = self.who()
        return ('show_advancement_messages', 'log_admin_commands', 'send_command_feedback'), [f'advancement {self.of("grant", "grant", "revoke")} {w} {self.of("only minecraft:story/mine_stone", "only minecraft:end/dragon_egg", "only minecraft:adventure/root", "until minecraft:story/lava_bucket")}']

    def craft(self):
        w = self.who()
        return ('limited_crafting',), [f'recipe {self.of("give", "take")} {w} {self.of("minecraft:oak_planks", "*", "minecraft:stick")}', f'item replace entity {w} player.crafting.{self.r.randrange(4)} with {self.of("oak_log", "oak_log", "oak_planks", "air")}',
                                       f'!{w} takes', f'clear {w}']

    def sleep(self):
        w = self.who()
        return ('players_sleeping_percentage',), [f'time set {self.of("midnight", "midnight", "noon")}', f'!{w} use 3 -60 -5 1', *([f'!{"Bob" if w == "Ann" else "Ann"} use -3 -60 -5 1'] if self.r.random() < 0.4 else []), '!Ann wait 5', self.rule('players_sleeping_percentage'),
                                                  *self.of([f'!{w} wake'], [f'damage {w} 1 generic'], ['!Ann wait 105', f'!{w} wake']), 'tp Ann 0.5 -60 0.5', 'tp Bob 1.5 -60 1.5', 'time set noon']

    def eye(self):
        w = self.who()
        return ('global_sound_events',), ['setblock 9 -60 -8 end_portal_frame[facing=south]', f'item replace entity {w} weapon.mainhand with ender_eye', f'!{w} use 9 -60 -8 1', 'fill 9 -60 -7 11 -60 -5 air']

    def rush(self):
        w = self.who()
        return ('player_movement_check', 'elytra_movement_check'), [f'gamemode survival {w}', f'!{w} rush {self.of(5, 9.5, 10.5, 14, 30)}', f'data get entity {w} Pos', f'tp {w} {"0.5 -60 0.5" if w == "Ann" else "1.5 -60 1.5"}']

    def mend(self):
        w = self.who()
        return ('natural_health_regeneration',), [f'damage {w} 4 generic', f'!{w} wait 45', f'data get entity {w} Health', f'data get entity {w} foodSaturationLevel']

    def step(self):
        r = self.r
        if self.next: return self.next.pop()
        if r.random() < 0.12: return self.of(lambda: self.rule(), lambda: self.rule('reduced_debug_info', 'locator_bar', 'immediate_respawn', 'limited_crafting'), lambda: f'gamemode {self.of("survival", "survival", "creative", "adventure")} {self.who()}',
                                             lambda: f'give {self.who()} {self.of(*THINGS)}')()
        names, what = self.of(self.hurt, self.hurt, self.die, self.die, self.fight, self.dig, self.dig, self.boom, self.shoot, self.trample, self.pick_up, self.drop, self.pet, self.pool, self.type, self.type, self.block_says, self.tell, self.craft, self.sleep, self.eye, self.rush,
                              self.mend)()
        self.next = what[::-1]
        return self.rule(*names) if r.random() < 0.75 else self.next.pop()


EYES = [(1, 0, 'south'), (2, 0, 'south'), (3, 0, 'south'), (0, 1, 'east'), (0, 2, 'east'), (0, 3, 'east'), (4, 1, 'west'), (4, 2, 'west'), (4, 3, 'west'), (1, 4, 'north'), (2, 4, 'north'), (3, 4, 'north')]


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.step() for _ in range(LENGTH)]


class Side(tf.Side):
    def begin(self):
        s = self.server
        for c in [f'gamerule {k} {v}' for k, v in USUAL.items()] + [f'gamerule {c}' for c in FIXED]: s.cmd(c)
        for c in ('gamemode survival @a', 'op Ann', 'deop Bob', 'effect clear @a', 'clear @a', 'xp set @a 0 levels', 'xp set @a 0 points', 'recipe take @a *', 'time set noon', 'setworldspawn 0 -60 0', 'fill -12 -61 -12 12 -61 12 obsidian', 'fill -12 -60 -12 12 -50 12 air',
                  'fill -6 -61 -6 -4 -61 -6 air', 'fill -6 -62 -6 -4 -62 -6 obsidian', 'setblock 3 -60 -5 red_bed[part=foot,facing=north]', 'setblock 3 -60 -6 red_bed[part=head,facing=north]', 'setblock -3 -60 -5 red_bed[part=foot,facing=north]',
                  'setblock -3 -60 -6 red_bed[part=head,facing=north]', 'effect give @a instant_health', 'effect give @a saturation 1 20', 'tp Ann 0.5 -60 0.5 0 0', 'tp Bob 1.5 -60 1.5 0 0'): s.cmd(c)
        for x, z, f in EYES[1:]: s.cmd(f'setblock {8 + x} -60 {z - 8} end_portal_frame[facing={f},eye=true]')
        time.sleep(0.3)
        for _ in range(2): s.cmd('kill @e[type=!player]')
        super().begin()

    def say(self, c):
        out = super().say(c)
        if re.match(r'(kill|damage) (Ann|Bob)( (30|100) .*)?$', c):
            # (Whom somebody reborn sees is chance on vanilla: who stood in a chunk that was not sent yet shows only once they move on.)
            for at in ('Ann 0.5 -20 0.5', 'Bob 1.5 -20 1.5', 'Ann 0.5 -60 0.5 0 0', 'Bob 1.5 -60 1.5 0 0'):
                self.server.cmd(f'tp {at}')
                time.sleep(3 / tf.RATE)
            self.settle()
        return out

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, what, *more = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        if what == 'use': bot.use_on(*map(int, more))
        elif what == 'throw': bot.use_item(*map(float, more))
        elif what == 'dig':
            bot.dig_seq += 1
            bot.send(41, vi(0) + pos_long(*map(int, more)) + b'\1' + vi(bot.dig_seq))
        elif what == 'wait': time.sleep(int(more[0]) / tf.RATE)
        elif what == 'type': bot.send(7, st(' '.join(more)))
        elif what == 'takes': bot.click(0, 0, 1)
        elif what == 'wake': bot.send(42, vi(0) + vi(0) + vi(0))
        elif what == 'rush':
            x, y, z = bot.pos
            bot.move(x, y, z + float(more[0]))
        elif what == 'hitplayer':
            ids = [i for i, _ in list(bot.stands.items()) if bot.ent(i) == 'player']
            if ids: bot.send(1, vi(ids[-1]))
        time.sleep(3 / tf.RATE)
        return ''


if __name__ == '__main__':
    tf.main(Side, steps)
