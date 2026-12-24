#!/usr/bin/env python3
"""Things done at random to players who are dead, asleep, riding, spectating, blocking, flying or busy with a screen.

  states_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. In every batch Ann is put
into one state again and again (STATE=dead,asleep chooses which), and then she and Bob are hurt, healed, moved, dressed, given
effects, set upon each other, or send what their games would send; all that three players are told must be the same, and so must
what is saved of Ann.
"""
import os
import random
import re
import struct
import time

import command_fuzz as cz
import told_fuzz as tf
from javabot import pos_long, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
STATES = {
    'dead': ['gamemode survival Ann', 'kill Ann'],
    'asleep': ['gamemode survival Ann', 'tp Ann 3.5 -60 -3.5', 'time set midnight', '!Ann use 3 -60 -5 1', '!Ann wait 4'],
    'boat': ['kill @e[tag=seat]', 'summon oak_boat -3.5 -60 3.5 {Tags:["seat"]}', 'ride Ann mount @e[tag=seat,limit=1]'],
    'horse': ['kill @e[tag=seat]', 'summon horse -3.5 -60 3.5 {Tags:["seat"],NoAI:1b,Tame:1b,Variant:0,equipment:{saddle:{id:"saddle"}},attributes:[{id:"max_health",base:20}],Health:20f}', 'ride Ann mount @e[tag=seat,limit=1]'],
    'watching': ['kill @e[tag=seat]', 'summon cow -3.5 -60 3.5 {Tags:["seat"],NoAI:1b}', 'gamemode spectator Ann', 'spectate @e[tag=seat,limit=1] Ann'],
    'watching Bob': ['gamemode survival Bob', 'gamemode spectator Ann', 'spectate Bob Ann'],
    'blocking': ['gamemode survival Ann', 'item replace entity Ann weapon.mainhand with shield', '!Ann throw 0 0', '!Ann wait 6'],
    'eating': ['gamemode survival Ann', 'item replace entity Ann weapon.mainhand with golden_apple[consumable={consume_seconds:100000}]', '!Ann throw 0 0'],
    'flying': ['gamemode creative Ann', '!Ann fly 1'],
    'chest': ['setblock 2 -60 3 chest{Items:[{Slot:0b,id:"stone",count:3},{Slot:5b,id:"stick",count:9}]}', '!Ann use 2 -60 3 1'],
    'crafting': ['item replace entity Ann player.crafting.0 with oak_log 3', 'item replace entity Ann hotbar.3 with stick 5', '!Ann click 39 0 0'],
    'sneaking': ['gamemode survival Ann', '!Ann input 32'],
    'burning': ['gamemode survival Ann', 'setblock 0 -60 0 fire', '!Ann wait 3', 'setblock 0 -60 0 air'],
    'glowing': ['effect give Ann glowing 100', 'effect give Ann invisibility 100', 'team join red Ann'],
    'dead twice': ['gamerule immediate_respawn true', 'gamemode survival Ann', 'kill Ann', '!Ann back'],
}
ITEMS = '''stone diamond_sword iron_helmet elytra totem_of_undying[count=1] shield air bread stick[count=12] iron_chestplate[enchantments={thorns:3}] diamond_boots[enchantments={feather_falling:4}] carved_pumpkin trident bow arrow[count=9]
golden_apple bundle leather_leggings wooden_axe'''.replace('[count=1]', '').replace('stick[count=12]', 'stick').replace('arrow[count=9]', 'arrow').split()
SLOTS = 'weapon.mainhand weapon.offhand armor.head armor.chest armor.legs armor.feet hotbar.0 hotbar.4 inventory.7 player.cursor player.crafting.1 armor.body saddle'.split()
EFFECTS = 'speed slowness strength instant_health instant_damage jump_boost nausea regeneration resistance fire_resistance water_breathing invisibility blindness night_vision hunger weakness poison wither health_boost absorption saturation glowing levitation luck slow_falling bad_omen darkness infested oozing weaving wind_charged'.split()
ATTRIBUTES = 'max_health scale movement_speed attack_damage armor armor_toughness gravity step_height attack_speed block_interaction_range entity_interaction_range knockback_resistance luck max_absorption jump_strength safe_fall_distance camera_distance waypoint_transmit_range'.split()
HURT = 'generic fall lava in_fire drown magic wither freeze arrow mob_attack player_attack explosion sonic_boom starve cactus lightning_bolt fly_into_wall out_of_world generic_kill thorns'.split()
SAVED = 'Health Inventory active_effects attributes Air Fire Pos Rotation equipment foodLevel XpLevel SleepingX sleeping_pos RootVehicle AbsorptionAmount playerGameType previousPlayerGameType abilities respawn Dimension LastDeathLocation DeathTime ShoulderEntityLeft SelectedItemSlot Glowing Tags fall_distance'.split()


class Maker:
    def __init__(self, r, state):
        self.r, self.state, self.next = r, state, STATES[state][::-1]

    def of(self, *what):
        return self.r.choice(what)

    def step(self):
        r = self.r
        if self.next: return self.next.pop()
        if r.random() < 0.12:
            self.next = STATES[self.state][::-1]
            return self.next.pop()
        w = 'Ann' if r.random() < 0.8 else 'Bob'
        other = 'Bob' if w == 'Ann' else 'Ann'
        of = self.of
        near = lambda: f'{of(-2.5, 0.5, 2.5, 4.5)} {of(-60, -60, -58)} {of(-1.5, 0.5, 2.5)}'
        return of(
            lambda: f'damage {w} {of(1, 2, 5, 30)} {of(*HURT)}', lambda: f'damage {w} {of(1, 4)} {of("player_attack", "arrow", "thrown", "trident")} by {other}',
            lambda: f'effect give {w} {of(*EFFECTS)} {of(1, 30, "infinite")} {of(0, 1, 4)} {of("true", "false")}', lambda: f'effect clear {w}', lambda: f'effect clear {w} {of(*EFFECTS)}',
            lambda: f'item replace entity {w} {of(*SLOTS)} with {of(*ITEMS)}', lambda: f'item replace entity {w} {of(*SLOTS)} with {of(*ITEMS)}', lambda: f'give {w} {of(*ITEMS)}', lambda: f'clear {w}', lambda: f'enchant {w} sharpness 2',
            lambda: f'attribute {w} {of(*ATTRIBUTES)} base set {of(0, 0.5, 1, 2, 10, 30)}', lambda: f'attribute {w} {of(*ATTRIBUTES)} modifier add f:x {of(-0.5, 0.5, 2)} {of("add_value", "add_multiplied_base", "add_multiplied_total")}',
            lambda: f'attribute {w} {of(*ATTRIBUTES)} modifier remove f:x', lambda: f'attribute {w} {of(*ATTRIBUTES)} base reset',
            lambda: f'gamemode {of("survival", "creative", "adventure", "spectator")} {w}', lambda: f'tp {w} {near()}', lambda: f'tp {w} {near()} {of(0, 90, 180)} {of(-45, 0, 45)}', lambda: f'tp {w} {other}', lambda: f'tp {w} ~ ~1 ~ ~20 ~',
            lambda: f'rotate {w} {of(0, 45, 180)} {of(0, 30)}', lambda: f'ride {w} dismount', lambda: f'ride {w} mount @e[tag=seat,limit=1]', lambda: f'ride {other} mount @e[tag=seat,limit=1]', lambda: f'execute in the_nether run tp {w} 4.5 100 4.5',
            lambda: f'execute in overworld run tp {w} 0.5 -60 0.5', lambda: f'xp {of("add", "set")} {w} {of(1, 5, 30)} {of("levels", "points")}', lambda: f'title {w} {of("title", "subtitle", "actionbar")} "x"', lambda: f'tag {w} {of("add", "remove")} t',
            lambda: f'team {of("join red", "join blue", "leave")} {w}', lambda: f'spawnpoint {w} {of(0, 3)} -60 {of(0, 4)}', lambda: f'kill {w}', lambda: 'kill @e[tag=seat]', lambda: f'data modify entity @e[tag=seat,limit=1] {of("Fire set value 60s", "Health set value 3f", "NoGravity set value 1b", "Invisible set value 1b")}',
            lambda: f'damage @e[tag=seat,limit=1] {of(1, 40)} {of("generic", "player_attack by Bob")}', lambda: f'setblock {of("0 -60 0", "3 -60 -5", "2 -60 3", "0 -61 0", "0 -59 0", "-4 -60 3")} {of("air", "stone", "water", "fire", "powder_snow", "lava", "cobweb", "sand", "sweet_berry_bush[age=3]")}',
            lambda: f'execute at {w} run setblock ~ ~ ~ {of("air", "water", "fire", "powder_snow", "stone", "cobweb", "honey_block", "nether_portal")}', lambda: 'fill -4 -61 -4 4 -61 4 stone',
            lambda: f'data get entity {w} {of(*SAVED)}', lambda: f'data get entity {w} {of(*SAVED)}', lambda: f'data get entity {w} {of(*SAVED)}', lambda: f'spectate {of(other, "@e[tag=seat,limit=1]")} {w}', lambda: f'execute as {w} run spectate',
            lambda: f'execute at {w} run summon {of("arrow", "snowball", "wind_charge", "egg")} ~ ~1 ~1.6 {{Motion:[0d,0d,-0.8d]}}', lambda: f'execute at {w} run summon item ~ ~ ~ {{Item:{{id:"{of("stick", "stone", "diamond")}",count:3}}}}', lambda: f'execute at {w} run summon experience_orb ~ ~ ~ {{Value:5s}}',
            lambda: f'recipe give {w} minecraft:stick', lambda: f'difficulty {of("peaceful", "easy", "normal", "hard")}', lambda: f'gamerule {of("immediate_respawn", "keep_inventory", "pvp")} {of("true", "false")}',
            lambda: f'execute as {w} at @s run playsound entity.pig.ambient master @s', lambda: f'waypoint modify {w} color {of("red", "blue")}', lambda: f'execute if entity @a[name={w},{of("gamemode=survival", "distance=0..", "level=0..5", "team=red", "nbt={Health:20f}", "x_rotation=0")}]',
            lambda: f'!{w} hit', lambda: f'!{other} hit', lambda: f'!{other} hit', lambda: f'!{w} throw {of(0, 90)} {of(0, 45)}', lambda: f'!{w} use {of("2 -60 3", "3 -60 -5", "0 -61 1")} 1', lambda: f'!{w} click {of(36, 37, 39, 9, 0, 1, 5, -999)} {of(0, 1)} {of(0, 0, 1, 4)}', lambda: f'!{w} close',
            lambda: f'!{w} drop {of(4, 5)}', lambda: f'!{w} swap', lambda: f'!{w} hold {of(0, 3, 4)}', lambda: f'!{w} input {of(0, 32, 16, 1, 64)}', lambda: f'!{w} swing', lambda: f'!{w} fly {of(0, 1)}', lambda: f'!{w} back', lambda: f'!{w} wake', lambda: f'!{w} let', lambda: f'!{w} sprint {of(1, 2)}',
            lambda: f'!Ann wait {of(5, 20)}')()


def steps(n):
    names = [s for s in STATES if s.replace(' ', '_') in os.environ.get('STATE', ' '.join(k.replace(' ', '_') for k in STATES)).replace(',', ' ').split()]
    m = Maker(random.Random(SEED * 100000 + n), names[(n + SEED * 5) % len(names)])
    return [m.step() for _ in range(LENGTH)]


class Side(tf.Side):
    def __init__(self, *a):
        super().__init__(*a)
        for b in self.bots[:2]:
            b.up, b.back = b.back, lambda b=b: setattr(b, 'died', False)  # (They stay on the death screen until told.)

    def begin(self):
        s = self.server
        for b in self.bots[:2]:
            b.close()
            b.up()
        time.sleep(0.3)
        for c in ('ride Ann dismount', 'ride Bob dismount', 'difficulty normal', 'execute as Ann run spectate', 'gamemode survival @a', 'effect clear @a', 'clear @a', 'xp set @a 0 levels', 'xp set @a 0 points', 'time set noon', 'setworldspawn 0 -60 0', 'gamerule respawn_radius 0',
                  'gamerule immediate_respawn false', 'gamerule keep_inventory false', 'gamerule pvp true', 'gamerule spawn_monsters false', 'gamerule fire_spread_radius_around_player 0', 'team add red', 'team add blue', 'team leave @a', 'team modify red color red', 'tag Ann remove t', 'tag Bob remove t',
                  'gamerule natural_health_regeneration false', 'fill -8 -61 -8 8 -61 8 stone', 'fill -8 -60 -8 8 -50 8 air', 'execute in the_nether run fill 3 100 3 7 102 7 air', 'setblock 3 -60 -5 red_bed[part=foot,facing=north]', 'setblock 3 -60 -6 red_bed[part=head,facing=north]', 'spawnpoint @a 0 -60 0',
                  *(f'attribute {w} {a} {x}' for w in ('Ann', 'Bob') for a in ATTRIBUTES for x in ('base reset', 'modifier remove f:x')), 'effect give @a instant_health 1 5', 'effect give @a saturation 1 20', 'waypoint modify Ann color reset', 'waypoint modify Bob color reset',
                  'execute in overworld run tp Ann 0.5 -20 0.5 0 0', 'execute in overworld run tp Bob 1.5 -20 1.5 0 0', 'execute in overworld run tp Ann 0.5 -60 0.5 0 0', 'execute in overworld run tp Bob 1.5 -60 1.5 0 0'): s.cmd(c)
        for b in self.bots[:2]:
            b.send(43, b'\0')
            b.send(54, struct.pack('>h', 0))
        time.sleep(0.3)
        for _ in range(2): s.cmd('kill @e[type=!player]')
        super().begin()

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, what, *more = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        if what == 'use': bot.use_on(*map(int, more))
        elif what == 'throw': bot.use_item(*map(float, more))
        elif what == 'wait': time.sleep(int(more[0]) / tf.RATE)
        elif what == 'click': bot.click(*map(int, more))
        elif what == 'close': bot.close()
        elif what in ('drop', 'swap', 'let'): bot.send(41, vi({'swap': 8, 'let': 6}.get(what) or int(more[0])) + pos_long(0, 0, 0) + b'\0' + vi(0))
        elif what == 'hold': bot.send(54, struct.pack('>h', int(more[0])))
        elif what == 'input': bot.send(43, bytes([int(more[0])]))
        elif what == 'swing': bot.send(46)
        elif what == 'fly': bot.send(40, bytes([2 * int(more[0])]))
        elif what == 'back': bot.up()
        elif what == 'wake': bot.send(42, vi(0) + vi(0) + vi(0))
        elif what == 'sprint': bot.send(42, vi(0) + vi(int(more[0])) + vi(0))
        elif what == 'hit':
            ids = sorted((bot.ent(i) != 'player', i) for i, _ in list(bot.stands.items()) if bot.ent(i) in ('player', 'cow', 'horse', 'oak_boat'))
            if ids: bot.send(1, vi(ids[0][1]))
        time.sleep(3 / tf.RATE)
        return ''


if __name__ == '__main__':
    tf.main(Side, steps)
