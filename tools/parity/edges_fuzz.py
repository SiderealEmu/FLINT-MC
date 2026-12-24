#!/usr/bin/env python3
"""Where the world ends, at random: at the world border, under the highest and on the lowest block.

  edges_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. Ann and Bob place,
use, dig, throw, walk and teleport there while the border moves; all that three players are told must be the same. The
batches take turns: one at the border, one at the top, one at the bottom.
"""
import random
import re
import time

import told_fuzz as tf
from javabot import pos_long, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
ITEMS = '''stone stone oak_planks oak_slab oak_stairs oak_door iron_door red_bed sunflower tall_grass torch lever ladder oak_sign oak_hanging_sign oak_trapdoor water_bucket lava_bucket bucket
powder_snow_bucket flint_and_steel bone_meal scaffolding oak_boat minecart armor_stand item_frame painting end_crystal pig_spawn_egg sand anvil piston observer dispenser hopper chest shulker_box
bamboo sugar_cane kelp cactus rail redstone rose_bush pointed_dripstone chorus_flower oak_sapling fire_charge firework_rocket debug_stick lily_pad vine cake skeleton_skull white_banner
decorated_pot beehive big_dripleaf small_dripleaf pale_hanging_moss cocoa_beans glow_lichen snow turtle_egg candle sea_pickle'''.split()
THROWN = 'snowball egg experience_bottle splash_potion wind_charge trident'.split()
STAND = {'border': (0, -60, 0), 'top': (0, 317, 0), 'bottom': (0, -64, 0)}


class Maker:
    def __init__(self, r, scene):
        self.r, self.scene, self.next = r, scene, []

    def of(self, *what):
        return self.r.choice(what)

    def spot(self):
        """A block close to where they stand, some of them past the edge."""
        r = self.r
        x, y, z = STAND[self.scene]
        if self.scene == 'border': return self.of(1, 2, 3, 3, 4, 4, 5), y + self.of(-1, -1, -1, 0, 1), r.randint(-3, 3)
        if self.scene == 'top': return r.randint(-3, 3), y + self.of(-1, 0, 1, 1, 2, 2, 2, 3), r.randint(-3, 3)
        return r.randint(-3, 3), y + self.of(-1, 0, 0, 0, 1, 2), r.randint(-3, 3)

    def step(self):
        r = self.r
        if self.next: return self.next.pop()
        who = 'Ann' if r.random() < 0.7 else 'Bob'
        x, y, z = self.spot()
        kind = r.random()
        if kind < 0.42:
            item = self.of(*ITEMS)
            self.next.append(f'!{who} use {x} {y} {z} {r.randrange(6)}')
            return f'item replace entity {who} weapon.mainhand with {item}'
        if kind < 0.52: return f'!{who} dig {x} {y} {z}'
        if kind < 0.58:
            self.next.append(f'!{who} throw {self.of(-90, 0, 90)} {self.of(-90, -30, 0, 60, 90)}')
            return f'item replace entity {who} weapon.mainhand with {self.of(*THROWN)}'
        if kind < 0.68: return f'!{who} walk {self.of(-1, 1, 1, 1, 0)} {self.of(-1, 0, 0, 1)}'
        if kind < 0.72: return f'tp {who} {x}.5 {y + 1} {z}.5'
        if kind < 0.76: return f'gamemode {self.of("survival", "creative", "creative", "creative", "adventure")} {who}'
        block = self.of('stone', 'water', 'lava', 'sand', 'piston[facing=up]', 'sticky_piston[facing=east]', 'redstone_block', 'redstone_block', 'dispenser[facing=east]{Items:[{Slot:0b,id:"water_bucket",count:1}]}',
                        'observer[facing=east]', 'chest', 'oak_door', 'fire', 'tnt', 'oak_leaves', 'sponge', 'end_gateway', 'grass_block', 'ice', 'air', 'air')
        if kind < 0.88: return f'setblock {x} {y} {z} {block}' + self.of('', '', ' destroy', ' keep', ' strict')
        if self.scene == 'border' and kind < 0.95:
            return 'worldborder ' + self.of('set 9', 'set 7', 'set 8.5', 'set 9 1', 'add 1', 'add -1', 'center 0 0', 'center 0.5 0', 'center 1 0', 'damage amount 0', 'damage buffer 0', 'warning distance 2', 'warning time 3', 'get')
        if kind < 0.97: return f'summon {self.of("armor_stand", "item_frame", "minecart", "end_crystal", "falling_block", "pig", "tnt", "text_display")} {x}.5 {y} {z}.5'
        return self.of(f'fill {x} {y} {z} {x + 2} {y + 2} {z} stone', f'clone {x} {y} {z} {x} {y} {z} {x + 1} {y + 1} {z}', f'place feature oak {x} {y} {z}', f'place block_pile {x} {y} {z}', f'spreadplayers 0 0 1 3 false {who}',
                       f'execute positioned {x} {y} {z} if loaded ~ ~ ~', 'kill @e[type=!player]')


def scene(n):
    return ('border', 'top', 'bottom')[n % 3]


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n), scene(n))
    # (Who comes back to life needs a floor there.)
    return [m.step() for _ in range(LENGTH - 1)] + ['fill -7 -64 -7 7 -61 7 stone']


class Ear(tf.Ear):
    def norm(self, name, d):
        said = super().norm(name, d)
        # (Vanilla tells of the end of air that was dug, and what is above the world: no game digs there.)
        self.notes[:] = [n for n in self.notes if not (n[2] == 'level_event' and n[3].endswith('data 0 0') and n[3].startswith('2001 ') or n[2] == 'block' and re.match(r'\S+ (320|-65), ', n[3]))]
        return said


tf.Ear = Ear


class Side(tf.Side):
    def begin(self):
        s, now = self.server, scene(self.batch)
        x, y, z = STAND[now]
        s.cmd('worldborder center 0 0')
        s.cmd('worldborder set 59999968')
        s.cmd('worldborder warning distance 5')
        s.cmd('worldborder damage amount 0')
        for c in ('gamemode creative Ann', 'gamemode creative Bob', 'gamerule command_block_output true', 'gamerule tnt_explodes false', 'gamerule fall_damage false', 'gamerule spawn_monsters false', 'effect give @a resistance infinite 4 true', f'tp Ann {x}.5 {y} {z}.5', f'tp Bob {x}.5 {y} {z + 2}.5'): s.cmd(c)
        time.sleep(0.3)
        s.cmd('kill @e[type=!player]')
        if now == 'top':
            s.cmd(f'fill -7 {y - 3} -7 7 319 7 air')
            s.cmd(f'fill -5 {y - 1} -5 5 {y - 1} 5 stone')
        elif now == 'bottom':
            s.cmd('fill -7 -64 -7 7 -58 7 air')
            s.cmd('fill -5 -64 -5 5 -64 5 stone')
            for p, at in (('Ann', '0.5 -63 0.5'), ('Bob', '0.5 -63 2.5')): s.cmd(f'tp {p} {at}')
        else:
            s.cmd('fill -7 -60 -7 7 -54 7 air')
            s.cmd('fill -7 -61 -7 7 -61 7 stone')
            s.cmd('worldborder set 9')
        super().begin()

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, what, *more = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        if what == 'use': bot.use_on(*map(int, more))
        elif what == 'throw': bot.use_item(*map(float, more))
        elif what == 'dig':
            bot.dig_seq += 1
            for act in (0, 3): bot.send(41, vi(act) + pos_long(*map(int, more)) + b'\1' + vi(bot.dig_seq))
        elif what == 'walk':
            dx, dz = map(int, more)
            for _ in range(8):
                x, y, z = bot.pos
                bot.move(x + dx * 0.2, y, z + dz * 0.2)
                time.sleep(1 / tf.RATE)
        time.sleep(3 / tf.RATE)
        return ''


if __name__ == '__main__':
    tf.main(Side, steps)
