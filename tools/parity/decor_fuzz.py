#!/usr/bin/env python3
"""Things that hang and stand, at random: item frames, paintings, armor stands, leads, end crystals, boats and carts.

  decor_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. Ann and Bob put them up,
click and hit them with all sorts of things in their hands, take their walls away, shoot at them, push them with pistons and
let water run over them; all that three players are told, and what the things then have saved, must be the same.
"""
import random
import struct
import time

import told_fuzz as tf
from javabot import pos_long, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
KINDS = '''item_frame glow_item_frame painting armor_stand leash_knot end_crystal oak_boat oak_chest_boat bamboo_raft minecart chest_minecart furnace_minecart tnt_minecart hopper_minecart interaction
item_display block_display text_display pig cow mannequin'''.split()
PLACED = '''item_frame item_frame glow_item_frame glow_item_frame painting[painting/variant="minecraft:kebab"] painting[painting/variant="minecraft:wanderer"] painting[painting/variant="minecraft:sea"]
painting[painting/variant="minecraft:pointer"] armor_stand armor_stand end_crystal lead oak_boat oak_chest_boat minecart chest_minecart furnace_minecart tnt_minecart hopper_minecart stone oak_fence rail torch
item_frame[custom_name="Named"] item_frame[entity_data={id:"minecraft:item_frame",Invisible:1b}] armor_stand[entity_data={id:"minecraft:armor_stand",ShowArms:1b,Small:1b}] water_bucket bone_meal'''.split()
HELD = '''air air air stone diamond_sword iron_helmet diamond_chestplate iron_leggings leather_boots shield carved_pumpkin player_head name_tag[custom_name="Tag"] name_tag lead lead shears clock compass
written_book elytra bow bundle saddle flint_and_steel water_bucket coal chest potion stick stone[count~64] honeycomb wooden_axe bone_meal'''.replace('stone[count~64]', 'cobblestone').split()
DATA = 'Item ItemRotation Facing equipment Pose leash CustomName Invisible Fixed Small ShowArms DisabledSlots variant facing Health Fire Pos block_pos attack interaction Items Fuel fuse Type Passengers[0].id ShowBottom beam_target'.split()
HURT = 'arrow generic player_attack explosion on_fire lava in_wall fall out_of_world magic cactus mob_attack trident'.split()


def lp_vec3(x, y, z):
    """`LpVec3`: a small vector in six bytes."""
    most = max(map(abs, (x, y, z)))
    if most < 3.051944088384301e-05: return b'\0'
    scale = -int(-most // 1)
    pack = lambda v: round((v / scale * 0.5 + 0.5) * 32766)
    more = scale & 3 != scale
    n = (scale & 3 | 4 if more else scale) | pack(x) << 3 | pack(y) << 18 | pack(z) << 33
    return bytes([n & 255, n >> 8 & 255]) + struct.pack('>I', n >> 16) + (vi(scale >> 2) if more else b'')


class Maker:
    def __init__(self, r):
        self.r, self.next = r, []

    def of(self, *what):
        return self.r.choice(what)

    def wall(self):
        """A block of the wall or the ceiling, the floor or a post, and the side to click."""
        r = self.r
        k = r.random()
        if k < 0.5: return r.randint(-3, 3), r.randint(-60, -58), -3, 3
        if k < 0.6: return r.randint(-3, 3), -57, r.randint(-2, 1), 0
        if k < 0.68: return self.of(-3, 0, 3), -60, 3, r.randrange(6)
        if k < 0.76: return r.randint(-2, 2), -61, 1, 1
        if k < 0.84: return self.of(-2, 2), -61, -1, 1
        return r.randint(-3, 3), -61, r.randint(-2, 3), 1

    def summon(self):
        r = self.r
        x, z = self.of(-2.5, -1.5, 0.5, 1.5, 2.5), self.of(-0.5, 0.5, 1.5)
        item = self.of('{id:"stone"}', '{id:"diamond_sword",components:{"minecraft:damage":5}}', '{id:"clock"}', '{id:"filled_map"}')
        b = lambda: r.randrange(2)
        what = self.of(
            lambda: f'item_frame {r.randint(-3, 3)} {r.randint(-60, -58)} -2 {{Facing:3b,Item:{item},ItemRotation:{r.randrange(9)}b,Fixed:{b()}b,Invisible:{b()}b,ItemDropChance:{self.of("0f", "1f", "2f")}}}',
            lambda: f'painting {r.randint(-3, 3)} {r.randint(-60, -58)} -2 {{facing:0b,variant:"{self.of("alban", "aztec2", "skeleton", "none", "creebet")}"}}',
            lambda: f'armor_stand {x} -60 {z} {{Small:{b()}b,ShowArms:{b()}b,NoBasePlate:{b()}b,Marker:{b()}b,Invisible:{b()}b,Invulnerable:{b()}b,DisabledSlots:{self.of(0, 0, 1, 256, 4144959)},equipment:{{head:{item},mainhand:{item},feet:{{id:"iron_boots"}}}}}}',
            lambda: f'armor_stand {x} -60 {z}', lambda: f'end_crystal {x} -60 {z} {{ShowBottom:{b()}b,beam_target:[I;1,-58,1]}}',
            lambda: f'interaction {x} -60 {z} {{width:{self.of("1f", "0.5f")},height:1f,response:{b()}b}}', lambda: f'item_display {x} -59 {z} {{item:{item}}}',
            lambda: f'pig {x} -60 {z} {{NoAI:1b}}', lambda: f'cow {x} -60 {z} {{NoAI:1b}}', lambda: f'mannequin {x} -60 {z}',
            lambda: f'{self.of("oak_boat", "oak_chest_boat", "bamboo_raft")} {x} -60 {z}', lambda: f'{self.of("minecart", "chest_minecart", "furnace_minecart", "tnt_minecart", "hopper_minecart")} {x} -60 {z}',
            lambda: 'leash_knot 0 -60 3')
        return f'summon {what()}'

    def shot(self):
        r = self.r
        x, y = r.randint(-3, 3) + 0.5, r.randint(-60, -58) + 0.5
        kind = self.of('arrow', 'arrow', 'snowball', 'egg', 'wind_charge', 'trident', 'small_fireball', 'firework_rocket', 'spectral_arrow')
        return f'summon {kind} {x} {y} {self.of(-0.5, 1.5)} {{Motion:[0d,0d,{self.of(-1.5, -0.6, 1.0)}d]{",pickup:1b" if "arrow" in kind or kind == "trident" else ""}}}'

    def step(self):
        r = self.r
        if self.next: return self.next.pop()
        who = 'Ann' if r.random() < 0.7 else 'Bob'
        k = r.random()
        if k < 0.24:
            x, y, z, face = self.wall()
            self.next.append(f'!{who} use {x} {y} {z} {face}')
            return f'item replace entity {who} weapon.mainhand with {self.of(*PLACED)}'
        if k < 0.52:
            n, at = r.randrange(60), f'{self.of(0, 0.2)} {self.of(0.1, 0.3, 0.8, 1.2, 1.7)} {self.of(0, 0.2)}'
            self.next += [f'!{who} click {n} {hand} {at} {sneak}' for hand, sneak in [(self.of(0, 0, 0, 1), self.of(0, 0, 0, 1))] * self.of(1, 1, 2)]
            return f'item replace entity {who} {self.of("weapon.mainhand", "weapon.mainhand", "weapon.mainhand", "weapon.offhand")} with {self.of(*HELD)}{self.of("", " 5") if r.random() < 0.3 else ""}'.replace('air 5', 'stone 5')
        if k < 0.64: return f'!{who} hit {r.randrange(60)}'
        if k < 0.72: return self.summon()
        if k < 0.77: return self.shot()
        if k < 0.80:
            mode = self.of('survival', 'creative', 'creative', 'adventure', 'adventure', 'spectator')
            if mode in ('adventure', 'spectator'):
                self.next += [f'gamemode {self.of("survival", "creative")} {who}'] + [self.of(f'!{who} hit {r.randrange(60)}', f'!{who} click {r.randrange(60)} 0 0 0.5 0 0') for _ in range(3)]
            return f'gamemode {mode} {who}'
        if k < 0.86: return f'execute as @e[type=!player,distance=..12,sort=nearest] run data get entity @s {self.of(*DATA)}'
        if k < 0.89: return f'damage @e[type={self.of(*KINDS[:12])},limit=1,sort=nearest] {self.of(1, 5, 40)} {self.of(*HURT)}'
        if k < 0.90: return f'item replace entity @e[type={self.of("item_frame", "glow_item_frame", "armor_stand")},limit=1,sort=nearest] {self.of("contents", "armor.head", "weapon.mainhand")} with {self.of(*HELD)}'
        if k < 0.92: return f'data modify entity @e[type={self.of("item_frame", "glow_item_frame", "armor_stand")},limit=1,sort=nearest] ' + self.of('ItemRotation set value 3b', 'Fixed set value 1b', 'Invisible set value 1b', 'Marker set value 1b', 'Item set value {id:"dirt"}', 'Facing set value 4b',
                                                                                                                                                                                                 'Pose set value {Head:[10f,20f,30f]}', 'Small set value 1b')
        x, y, z, _ = self.wall()
        block = self.of('air', 'air', 'stone', 'water', 'lava', 'sand', 'piston[facing=south]', 'sticky_piston[facing=down]', 'redstone_block', 'redstone_block', 'oak_fence', 'fire', 'slab', 'chest', 'glass', 'oak_trapdoor').replace('slab', 'stone_slab')
        z += self.of(0, 0, 0, 1) if z == -3 else 0
        return f'setblock {x} {y} {z} {block}{self.of("", "", " destroy")}'


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.summon() for _ in range(6)] + [m.step() for _ in range(LENGTH - 6)]


class Side(tf.Side):
    def begin(self):
        s = self.server
        for c in ('gamemode survival Ann', 'gamemode creative Bob', 'gamerule block_drops true', 'gamerule entity_drops true', 'gamerule tnt_explodes false', 'gamerule fall_damage false', 'gamerule spawn_monsters false', 'gamerule mob_griefing false',
                  'gamerule fire_spread_radius_around_player 0', 'effect give @a resistance infinite 4 true', 'clear @a', 'tp Ann 0.5 -60 0.5 180 0', 'tp Bob 1.5 -60 1.5 180 0'): s.cmd(c)
        time.sleep(0.3)
        for _ in range(2): s.cmd('kill @e[type=!player]')
        for c in ('fill -8 -60 -8 8 -54 8 air', 'fill -8 -61 -8 8 -61 8 stone', 'fill -4 -60 -4 4 -57 -3 oak_planks', 'fill -4 -57 -2 4 -57 1 oak_planks', 'fill -2 -61 -1 2 -61 -1 obsidian', 'fill -2 -60 1 2 -60 1 rail',
                  'setblock 0 -60 3 oak_fence', 'setblock 3 -60 3 oak_fence', 'setblock -3 -60 3 cobblestone_wall'): s.cmd(c)
        super().begin()

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, what, *more = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        if what == 'use': bot.use_on(*map(int, more))
        else:
            # (The same thing on every server: by kind and by where it is.)
            near = sorted((KINDS.index(bot.ent(i)), *(round(v / 4096, 1) for v in s.at), i) for i, s in list(bot.stands.items()) if bot.ent(i) in KINDS)
            if near:
                e = near[int(more[0]) % len(near)][-1]
                if what == 'hit': bot.send(1, vi(e))
                else:
                    hand, sneak, at = int(more[1]), int(more[5]), tuple(map(float, more[2:5]))
                    bot.send(43, bytes([0x20 * sneak]))
                    bot.send(26, vi(e) + vi(hand) + lp_vec3(*at) + bytes([sneak]))
                    bot.send(43, b'\0')
        time.sleep(3 / tf.RATE)
        return ''


if __name__ == '__main__':
    tf.main(Side, steps)
