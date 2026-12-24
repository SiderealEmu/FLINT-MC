#!/usr/bin/env python3
"""Animals, monsters and villagers of all kinds with anything written into them, and players who meddle with them.

  herd_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. Six mobs at a time stand
around Ann and Bob, young, tame, saddled, sheared, armoured, named or painted; the two feed, shear, milk, dye, saddle, mount,
leash, name and hit them, in any order, while commands change their data, gear, effects and seats. All that three players are
told, and what the mobs then have saved, must be the same. `KIND=wolf,cat` picks kinds.
"""
import os
import random
import struct
import time

import made_fuzz
import told_fuzz as tf
from decor_fuzz import lp_vec3
from javabot import vi

SEED, LENGTH = tf.SEED, tf.LENGTH
tf.NEAR = True
# (Steps, voices, trades heard by chance, the breath of fish on land, and the tick a camel sat down in.)
os.environ.setdefault('SKIP', r'\.step|ambient|\.trade |update_attributes [a-z_]+ minecraft:[a-z_]+=[-0-9.]+$|combat_end|camel(_husk)? 20=|fish 1=|salmon 1=|tadpole 1=|dolphin 1=|purr|idle_air|\.sleep |\.idle ')
# What may be written into each kind, besides what may be written into all of them; and what it is given.
LIKES = {
    'allay': (('Items:[]',), 'amethyst_shard cookie stick jukebox'), 'armadillo': (('state:"rolling"', 'state:"scared"', 'state:"idle"'), 'spider_eye brush brush'),
    'axolotl': (('variant:"blue"', 'variant:"gold"', 'FromBucket:1b'), 'tropical_fish_bucket water_bucket water_bucket'), 'bee': (('HasNectar:1b', 'HasStung:1b', 'anger_end_time:100L'), 'poppy dandelion wither_rose'),
    'bogged': (('sheared:1b',), 'shears bow'), 'camel': (('LastPoseTick:-100L',), 'cactus saddle'), 'camel_husk': ((), 'rabbit_foot saddle'), 'cat': (('variant:"tabby"', 'variant:"jellie"', 'CollarColor:3b', 'Sitting:1b'), 'cod salmon blue_dye red_dye'),
    'chicken': (('variant:"cold"', 'IsChickenJockey:1b', 'EggLayTime:100000'), 'wheat_seeds melon_seeds egg'), 'copper_golem': (('weather_state:"oxidized"', 'weather_state:"weathered"', 'next_weather_age:-2L'), 'honeycomb iron_axe shears poppy copper_ingot'),
    'cow': (('variant:"warm"', 'variant:"cold"'), 'wheat bucket bucket'), 'creeper': (('powered:1b', 'Fuse:100s'), 'gunpowder music_disc_cat'), 'dolphin': (('GotFish:1b',), 'cod salmon'), 'donkey': (('ChestedHorse:1b', 'Bred:1b'), 'chest wheat apple saddle golden_carrot'),
    'enderman': (('carriedBlockState:{Name:"tnt"}',), 'stick'), 'fox': (('Type:"snow"', 'Sleeping:1b', 'Sitting:1b', 'Crouching:1b'), 'sweet_berries glow_berries'), 'frog': (('variant:"cold"', 'variant:"warm"'), 'slime_ball'),
    'goat': (('HasLeftHorn:0b', 'HasRightHorn:0b', 'IsScreamingGoat:1b'), 'wheat bucket'), 'happy_ghast': ((), 'snowball white_harness blue_harness shears'), 'hoglin': (('IsImmuneToZombification:1b', 'CannotBeHunted:1b'), 'crimson_fungus'),
    'horse': (('Variant:1', 'Variant:1028', 'Temper:100', 'EatingHaystack:1b'), 'golden_apple hay_block sugar apple saddle iron_horse_armor leather_horse_armor diamond_horse_armor'), 'iron_golem': (('PlayerCreated:1b', 'Health:20f', 'Health:60f'), 'iron_ingot iron_ingot poppy'),
    'llama': (('Variant:2', 'Strength:4', 'ChestedHorse:1b'), 'wheat hay_block chest red_carpet white_carpet'), 'mooshroom': (('Type:"brown"', 'Type:"red"'), 'bowl bucket shears poppy oxeye_daisy wheat'), 'mule': (('ChestedHorse:1b',), 'chest wheat saddle'),
    'nautilus': ((), 'pufferfish pufferfish_bucket saddle iron_nautilus_armor'), 'ocelot': (('Trusting:1b',), 'cod salmon'), 'panda': (('MainGene:"lazy"', 'MainGene:"aggressive",HiddenGene:"aggressive"'), 'bamboo'),
    'parrot': (('Variant:2', 'Sitting:1b'), 'wheat_seeds cookie pumpkin_seeds'), 'pig': (('variant:"cold"', 'variant:"warm"'), 'carrot potato saddle carrot_on_a_stick'), 'piglin': (('IsImmuneToZombification:1b', 'CannotHunt:1b'), 'gold_ingot'),
    'polar_bear': ((), 'cod'), 'pufferfish': (('PuffState:2', 'PuffState:1', 'FromBucket:1b'), 'water_bucket'), 'rabbit': (('RabbitType:3', 'RabbitType:99'), 'carrot dandelion golden_carrot'), 'salmon': (('type:"large"', 'type:"small"'), 'water_bucket'),
    'sheep': (('Color:3b', 'Color:14b', 'Sheared:1b', 'Color:6b,Sheared:1b'), 'shears shears red_dye blue_dye white_dye wheat'), 'shulker': (('Color:3b', 'Peek:100b', 'AttachFace:1b'), 'shulker_shell'), 'skeleton_horse': ((), 'saddle apple'),
    'slime': (('Size:0', 'Size:1', 'Size:3'), 'slime_ball'), 'sniffer': ((), 'torchflower_seeds'), 'snow_golem': (('Pumpkin:0b',), 'shears carved_pumpkin'), 'strider': ((), 'warped_fungus saddle warped_fungus_on_a_stick'), 'sulfur_cube': ((), 'sulfur shears stone'),
    'tadpole': (('Age:-100', 'FromBucket:1b'), 'slime_ball water_bucket'), 'trader_llama': (('DespawnDelay:1000', 'Variant:1'), 'wheat hay_block chest green_carpet'), 'tropical_fish': (('Variant:65536', 'FromBucket:1b'), 'water_bucket'), 'turtle': (('has_egg:1b',), 'seagrass'),
    'villager': (('VillagerData:{profession:"farmer",level:2,type:"plains"}', 'VillagerData:{profession:"nitwit",level:1,type:"snow"}', 'VillagerData:{profession:"cleric",level:5,type:"desert"}'), 'bread emerald'), 'wandering_trader': (('DespawnDelay:1000',), 'emerald'),
    'wolf': (('variant:"ashen"', 'variant:"snowy"', 'CollarColor:5b', 'Sitting:1b', 'anger_end_time:100L'), 'bone beef cooked_beef wolf_armor armadillo_scute shears lime_dye'), 'zombie': (('IsBaby:1b', 'DrownedConversionTime:400'), 'rotten_flesh iron_sword'),
    'zombie_horse': ((), 'red_mushroom saddle'), 'zombie_nautilus': ((), 'pufferfish saddle'), 'zombie_villager': (('ConversionTime:2000',), 'golden_apple'), 'zombified_piglin': (('IsBaby:1b', 'anger_end_time:100L'), 'gold_ingot'),
    'wither_skeleton': ((), 'coal'), 'strider ': ((), 'saddle'),
}
LIKES = {k: v for k, v in LIKES.items() if k == k.strip()}
KINDS = sorted(LIKES)
SOME = [k for k in os.environ.get('KIND', '').split(',') if k] or KINDS
PLACES = ['-1.5 -60 1.5', '0.5 -60 2.5', '2.5 -60 0.5', '-0.5 -60 -1.5', '-2.5 -60 0.5', '2.5 -60 -1.5']
ANY = '''air air lead lead shears shears saddle name_tag[custom_name="Tag"] name_tag bucket water_bucket milk_bucket golden_apple golden_dandelion flint_and_steel stick bone_meal apple bone brush chest honeycomb iron_axe
iron_chestplate carved_pumpkin red_dye golden_carrot diamond_sword trident spyglass goat_horn'''.split()
# (Growth, love and the like count on by ticks: only what stands still is asked for.)
DATA = '''Tame Owner Sitting CollarColor Sheared Color variant Variant equipment drop_chances ChestedHorse Items Temper CustomName leash PersistenceRequired FromBucket powered weather_state HasNectar Size Strength Type state
Health InLoveTime active_effects Passengers ForcedAge PlayerCreated Pumpkin CanPickUpLoot sheared Trusting HasLeftHorn'''.split()
GEAR = 'armor.head armor.chest armor.feet armor.body saddle weapon.mainhand weapon.offhand horse.chest horse.0 container.0'.split()
WORN = 'air iron_helmet saddle wolf_armor iron_horse_armor red_carpet white_harness iron_sword chest carved_pumpkin'.split()


class Maker:
    def __init__(self, r):
        self.r, self.next, self.kinds = r, [], []

    def data(self, kind):
        """A few fields of a mob of this kind."""
        r = self.r
        own = LIKES[kind][0]
        out = [r.choice(own)] if own and r.random() < 0.6 else []
        for chance, field in ((0.2, 'Age:-20000'), (0.35, 'Tame:1b,Owner:ANN'), (0.05, 'Tame:1b,Owner:BOB'), (0.2, 'equipment:{saddle:{id:"saddle"}}'), (0.12, 'CustomName:"Kim"'), (0.06, 'CustomName:"jeb_",CustomNameVisible:1b'), (0.05, 'Glowing:1b'),
                              (0.05, 'Invulnerable:1b'), (0.05, 'InLove:600'), (0.05, 'Fire:200s'), (0.05, 'CanPickUpLoot:1b'), (0.05, 'NoGravity:1b')):
            if r.random() < chance and field.split(':')[0] not in ','.join(out): out.append(field)
        return ','.join(out)

    def summon(self, i):
        kind = self.r.choice(SOME)
        self.kinds[i:i + 1] = [kind]
        more = self.data(kind)
        if kind == 'zombie_villager': more += (',' if more else '') + 'VillagerData:{profession:"farmer",level:2,type:"plains"}'
        return (f'summon {kind} {PLACES[i]} {{Tags:[m{i}],NoAI:1b,Silent:0b,PersistenceRequired:1b,{"" if "Health:" in more else "Health:40f,"}attributes:[{{id:max_health,base:40}},{{id:knockback_resistance,base:1}},'
                f'{{id:explosion_knockback_resistance,base:1}}]{"," if more else ""}{more}}}')

    def step(self):
        if self.next: return self.next.pop(0)
        r = self.r
        of = lambda *a: r.choice(a)
        i = r.randrange(6)
        kind, mob = self.kinds[i], f'@e[tag=m{i},limit=1]'
        w = of('Ann', 'Ann', 'Ann', 'Bob')
        item = of(*LIKES[kind][1].split(), *LIKES[kind][1].split(), *LIKES[kind][1].split(), *ANY[:12], of(*ANY))
        item += of('', '', ' 3') if item.split('[')[0] not in ('air',) else ''
        side = of(0, 0, 0, 0, 1)
        touch = lambda: f'!{w} touch {i} {side} {of(0, 0, 0, 0, 1)}'
        chains = [
            *[[f'item replace entity {w} weapon.{"offhand" if side else "mainhand"} with {item}', touch(), touch()]] * 7, [touch()], [touch(), touch()], [f'!{w} hit {i}'],
            [f'data get entity {mob} {of(*DATA)}'], [f'data get entity {mob} {of(*DATA)}'], [f'data merge entity {mob} {{{self.data(kind) or "Glowing:0b"}}}'], [f'data merge entity {mob} {{{self.data(kind) or "Glowing:0b"}}}'],
            [f'item replace entity {mob} {of(*GEAR)} with {of(*WORN)}'], [f'damage {mob} {of(1, 6, 100)} {of("generic", "lightning_bolt", "on_fire", "freeze", "magic")}'], [f'damage {mob} {of(1, 5)} player_attack by {w}'],
            [f'effect give {mob} {of("speed", "invisibility", "glowing", "regeneration", "weakness", "levitation", "jump_boost")} {of(5, "infinite")}'], [f'effect clear {mob}'], [f'ride {w} mount {mob}', f'!{w} wait 5'], [f'!{w} input 32', f'!{w} wait 4', f'!{w} input 0'],
            [f'ride {w} dismount', f'tp {w} {of("0.5 -60 0.5", "1.5 -60 1.5")}', f'!{w} wait 4'], [f'!{w} wait {of(5, 25)}'], [f'kill {mob}', f'!{w} wait 22', self.summon], [f'attribute {mob} {of("scale", "max_health", "movement_speed", "armor", "step_height")} base set {of(0.5, 1, 2, 20)}'],
            [f'ride @e[tag=m{r.randrange(6)},limit=1] mount {mob}', f'!{w} wait 3'], [f'ride @e[tag=m{r.randrange(6)},limit=1] dismount'], [f'tp {mob} {PLACES[i]}'], [f'gamemode {of("survival", "survival", "survival", "creative", "adventure", "spectator")} {w}'],
            [f'!{w} drop {of(4, 5)}'], [f'!{w} swap'], [f'!{w} close'], [f'team {of("join pals", "leave")} {mob}'], [f'tag {mob} add x'], [f'execute as {mob} at @s run playsound entity.pig.ambient master @a'],
        ]
        self.next = [v(i) if callable(v) else v for v in r.choice(chains)]
        return self.next.pop(0)


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.summon(i) for i in range(6)] + [m.step() for _ in range(LENGTH - 6)]


class Side(made_fuzz.Side):
    def begin(self):
        s = self.server
        super().begin()
        for _ in range(2): s.cmd('kill @e[type=!player]')
        for c in ('effect clear @a', 'time set midnight', 'gamerule spawn_mobs false', 'team add pals', 'team modify pals color aqua', 'gamerule mob_griefing true', 'gamerule entity_drops true', 'fill -8 -60 -8 8 -52 8 air', 'gamemode survival @a',
                  'tick rate 20'): s.cmd(c)
        tf.Side.begin(self)

    def cmd(self, c):
        if not c.startswith('!'):
            for w in ('Ann', 'Bob'):
                if f'Owner:{w.upper()}' in c: c = c.replace(f'Owner:{w.upper()}', 'Owner:' + self.server.cmd(f'data get entity {w} UUID').split(': ')[-1])
            return tf.Side.cmd(self, c)
        who, what, *n = c[1:].split(' ')
        if what not in ('hit', 'touch'): return super().cmd(c)
        bot = next(b for b in self.bots if b.name == who)
        # (By where it was put: whatever a client calls it.)
        x, _, z = map(float, PLACES[int(n[0])].split())
        near = [(abs(s.at[0] / 4096 - x) + abs(s.at[2] / 4096 - z), i) for i, s in list(bot.stands.items()) if bot.ent(i) in KINDS]
        if near and min(near)[0] < 0.8:
            e = min(near)[1]
            if what == 'hit': bot.send(1, vi(e))
            else:
                bot.send(43, bytes([0x20 * int(n[2])]))
                bot.send(26, vi(e) + vi(int(n[1])) + lp_vec3(0.0, 0.5, 0.0) + bytes([int(n[2])]))
                bot.send(43, b'\0')
        time.sleep(3 / tf.RATE)
        return ''


if __name__ == '__main__':
    tf.main(Side, steps)
