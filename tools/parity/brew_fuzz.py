#!/usr/bin/env python3
"""Effects, potions and food at random: what players and mobs under them go through, and what is told of it.

  brew_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. Ann, Bob and five mobs are given
effects of every kind, long, short, strong and hidden ones over others; splash and lingering potions break over them, tipped
arrows hit them, they drink, eat and drink milk, are hurt, healed, set on fire, cured, killed under oozing, weaving or infestation,
hold totems, and change modes. All that three players are told must be the same, and so must their health and effects.
"""
import json
import os
import random

import told_fuzz as tf
from made_fuzz import Side as Made

SEED, LENGTH = tf.SEED, tf.LENGTH
tf.NEAR = True  # (Poison and the like strike every so many ticks.)
with open(os.path.join(tf.sys.argv[6], 'registries.json') if len(tf.sys.argv) > 6 and os.path.isdir(tf.sys.argv[6]) else '/dev/null') as f:
    KNOWN = json.loads(f.read() or '{}')
names = lambda kind, *other: [k.removeprefix('minecraft:') for k in KNOWN.get(f'minecraft:{kind}', {}).get('entries', other)]
# (Infested ones let silverfish out by chance, oozing ones slimes, which then run about and bite.)
EFFECTS, POTIONS = [e for e in names('mob_effect', 'speed', 'poison') if e not in ('infested', 'oozing')], [p for p in names('potion', 'swiftness', 'poison') if p not in ('infested', 'oozing')]
# (Two of them stand up to an effect or two.)
MOBS = {'cow': 'cow', 'dead': 'zombie', 'legs': 'spider', 'old': 'wither_skeleton', 'wet': 'bogged'}
PLACES = ['-1.5 -60 1.5', '0.5 -60 2.5', '2.5 -60 0.5', '-0.5 -60 -1.5', '-2.5 -60 0.5']
FOOD = '''golden_apple enchanted_golden_apple honey_bottle milk_bucket milk_bucket bread pufferfish dried_kelp glow_berries ominous_bottle ominous_bottle[ominous_bottle_amplifier=3]
suspicious_stew[suspicious_stew_effects=[{id:"poison",duration:60},{id:"night_vision"}]] suspicious_stew[suspicious_stew_effects=[{id:"saturation",duration:7}]] cooked_beef sweet_berries'''.split()
HURT = 'generic magic wither in_fire on_fire drown fall starve freeze indirect_magic lightning_bolt out_of_world dragon_breath thorns cactus'.split()


class Maker:
    def __init__(self, r):
        self.r, self.next = r, []

    def effect(self):
        """One effect as data packs write it, now and then with a weaker, longer one under it."""
        r = self.r
        one = f'id:"{r.choice(EFFECTS)}",duration:{r.choice([1, 5, 40, 40, 100, 100, 600, -1])},amplifier:{r.choice([0, 0, 0, 1, 1, 2, 4, 9])}'
        if r.random() < 0.3: one += f',{r.choice(["ambient:1b", "show_particles:0b", "show_icon:0b"])}'
        return '{' + one + '}'

    def brew(self):
        r = self.r
        if r.random() < 0.6: return f'{{potion:"{r.choice(POTIONS)}"}}'
        color = f',custom_color:{r.randrange(1 << 24)}' if r.random() < 0.3 else ''
        base = f',potion:"{r.choice(POTIONS)}"' if r.random() < 0.3 else ''
        return f'{{custom_effects:[{",".join(self.effect() for _ in range(r.choice([1, 1, 2, 3])))}]{base}{color}}}'

    def summon(self, tag):
        return (f'summon {MOBS[tag]} {PLACES[list(MOBS).index(tag)]} {{Tags:[{tag}],NoAI:1b,Silent:1b,PersistenceRequired:1b,Health:60f,'
                f'attributes:[{{id:max_health,base:60}},{{id:knockback_resistance,base:1}}]}}')

    def step(self):
        if self.next: return self.next.pop(0)
        r = self.r
        of = lambda *a: r.choice(a)
        w = of('Ann', 'Ann', 'Ann', 'Bob')
        mob = f'@e[tag={of(*MOBS)},limit=1]'
        who = of(w, w, w, mob)
        spot = of(*PLACES, '0.5 -60 0.5', '0.5 -60 0.5', '1.5 -60 1.5', '1 -60 1').split()
        over = f'{spot[0]} -57.5 {spot[2]}'
        e, take = of(*EFFECTS), f'!{w} throw 0 0 0'
        thing = lambda kind: f'{{Item:{{id:"{kind}",components:{{potion_contents:{self.brew()}}}}},Motion:[0d,-0.5d,0d]{of("", "", ",HasBeenShot:1b")}}}'
        chains = [
            [f'effect give {who} {e} {of(1, 2, 5, 5, 30, "infinite")} {of(0, 0, 0, 1, 2, 4, 20)}{of("", "", "", " true")}'], [f'effect give {who} {e} {of(2, 5, 30)} {of(1, 2, 3)}', f'effect give {who} {e} {of(1, 10, 60)} {of(0, 1, 4)}'],
            [f'effect give {w} {of("wither", "poison", "regeneration", "hunger", "saturation", "levitation", "absorption", "health_boost", "freezing")} {of(2, 6)} {of(0, 1, 3)}', f'!{w} wait {of(10, 30, 45)}'],
            [f'effect clear {who} {of(e, "", "", *EFFECTS[:4])}'.strip()], [f'summon splash_potion {over} {thing("splash_potion")}', 'execute if entity Ann'], [f'summon splash_potion {over} {thing("splash_potion")}', 'execute if entity Ann'],
            [f'summon lingering_potion {over} {thing("lingering_potion")}', f'!{w} wait {of(12, 30)}', f'tp {w} {spot[0]} -60 {spot[2]}', f'!{w} wait {of(5, 25)}'],
            [f'summon arrow {over} {{Motion:[0d,-1d,0d],damage:0.1d,item:{{id:"tipped_arrow",components:{{potion_contents:{self.brew()}}}}},pickup:0b}}', f'data get entity {w} Health'],
            [f'summon area_effect_cloud {" ".join(spot)} {{Radius:{of(0.6, 1.5, 3)}f,RadiusPerTick:{of("-0.01", "0", "0.02")}f,RadiusOnUse:{of("0", "-0.2")}f,Duration:{of(20, 60, 200)},WaitTime:{of(0, 10)},ReapplicationDelay:{of(0, 5, 20)},potion_contents:{self.brew()}}}', f'!{w} wait {of(8, 25)}'],
            [f'item replace entity {w} weapon.mainhand with potion[potion_contents={self.brew()}]', take, f'!{w} wait {of(34, 34, 10)}', f'data get entity {w} active_effects'],
            [f'item replace entity {w} weapon.mainhand with {of(*FOOD)}', take, f'!{w} wait {of(34, 34, 42)}', f'data get entity {w} active_effects'],
            [f'data get entity {w} {of("active_effects", "active_effects", "Health", "AbsorptionAmount", "foodLevel", "attributes", "Air", "TicksFrozen")}'], [f'data get entity {mob} {of("active_effects", "active_effects", "Health")}'],
            [f'damage {who} {of(1, 3, 3, 8, 40)} {of(*HURT)}'], [f'damage {who} {of(1, 4)} {of("mob_attack", "player_attack", "arrow")} by {of(mob, "Ann", "Bob")}'], [f'!{w} hit {of(*range(6))}', f'!{w} hit {of(*range(6))}'],
            [f'item replace entity {w} weapon.offhand with totem_of_undying', f'damage {w} 100 {of(*HURT)}', f'data get entity {w} active_effects'], [f'gamemode {of("survival", "survival", "survival", "creative", "spectator", "adventure")} {w}'],
            [f'attribute {who} {of("max_health", "movement_speed", "attack_damage", "attack_speed", "armor", "luck", "jump_strength", "safe_fall_distance", "scale", "max_absorption")} get'], [f'effect give {w} instant_health 1 4', f'effect give {w} saturation 1 9'],
            [f'data merge entity {who if who != w else mob} {{active_effects:[{self.effect()},{self.effect()}]}}', f'!{w} wait 5'], [f'effect give {mob} {of("weaving", "wind_charged")} 5', f'kill {mob}', f'!{w} wait 25'],
            [f'effect give {w} {of("invisibility", "glowing", "invisibility")} 30', f'item replace entity {w} {of("armor.chest", "armor.head", "weapon.mainhand")} with {of("iron_chestplate", "carved_pumpkin", "arrow", "air")}'],
            [f'setblock {" ".join(spot).replace(".5", "")} {of("water", "fire", "powder_snow", "cobweb", "air", "air", "air")}'.replace('-0 ', '-1 '), f'!{w} wait {of(3, 20)}'], [f'tp {w} {of("0.5 -60 0.5", "0.5 -60 0.5", "1.5 -60 1.5", "0.5 -52 0.5")}', f'!{w} wait 10'], [f'kill {w}'],
            [self.summon(of(*MOBS))],
        ]
        self.next = r.choice(chains)
        return self.next.pop(0)


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.step() for _ in range(LENGTH)]


class Side(Made):
    def begin(self):
        super().begin()
        s = self.server
        for _ in range(2): s.cmd('kill @e[type=!player]')
        for tag in MOBS: s.cmd(Maker(None).summon(tag))
        for c in ('effect clear @a', 'time set midnight', 'gamerule spawn_mobs false', 'gamerule spawn_phantoms false', 'weather clear'): s.cmd(c)
        tf.Side.begin(self)


if __name__ == '__main__':
    tf.main(Side, steps)
