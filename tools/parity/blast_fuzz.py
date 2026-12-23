#!/usr/bin/env python3
"""Explosions next to two players at random: TNT, creepers, crystals, fireballs, skulls, wind charges, fireworks,
with blocks in between, armour, shields, effects and attributes, under water, twice in quick succession, and with
things and mobs lying and standing around.

  blast_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

Works like fight_fuzz.py: both players' notes and all they were told (their push too, which is in the packet of the
explosion) are compared. What breaks in the blast is a throw of dice: what stands in between either cannot break
or the blast spares blocks. CASES=3/7,... plays these only, SHOW=1 prints everything,
MOTION=1 compares how the server thinks the players move, too.
"""
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import fight_fuzz as fight
import hold_fuzz as hold
from fight_fuzz import ARMOUR, MOVE, WARD, enchanted, finished
from hold_fuzz import LENGTH, START, place
from javabot import vi

TOUGH = '''obsidian barrier ender_chest enchanting_table netherite_block respawn_anchor end_portal_frame[eye=true] heavy_core anvil[facing=west] anvil[facing=north] water bedrock crying_obsidian'''.split()
SOFT = '''stone oak_slab[type=bottom] oak_slab[type=top] oak_fence cobblestone_wall oak_stairs[facing=west] oak_stairs[half=top] iron_bars[east=true,west=true] glass_pane chest hopper lectern brewing_stand
cobweb snow[layers=4] white_carpet white_bed oak_leaves scaffolding pointed_dripstone candle[candles=3,lit=true] lantern flower_pot oak_door[open=false] oak_door[half=upper,open=true] oak_trapdoor oak_trapdoor[open=true] iron_trapdoor
oak_fence_gate oak_fence_gate[open=true] lever[face=floor] stone_button[face=floor] oak_button[face=floor] bell bamboo cactus cake turtle_egg honey_block slime_block big_dripleaf decorated_pot chorus_flower conduit skeleton_skull'''.split()
THEIRS = 'resistance resistance absorption fire_resistance regeneration wither slowness slow_falling levitation invisibility wind_charged infested oozing weaving'.split()
VALUES = {'explosion_knockback_resistance': [0.3, 1], 'knockback_resistance': [0.3, 1], 'armor': [5, 20], 'armor_toughness': [12], 'scale': [0.3, 0.7, 1.5, 3], 'max_health': [2, 100]}
BESIDE = '''cow husk armor_stand villager iron_golem bat pig oak_boat minecart item_frame painting experience_orb item end_crystal shulker'''.split()


class Case:
    yaw, their_yaw = 0, 180

    def __init__(self, r):
        self.people = []
        for _ in range(2):
            worn = []
            for slot, some in ARMOUR.items():
                if r.random() < 0.35:
                    item, extra = enchanted(r, r.choice(some), WARD, 0.5)
                    if r.random() < 0.15 and item != 'carved_pumpkin': extra.append('max_damage=30,damage=28')
                    worn.append((slot, finished(item, extra)))
            self.people.append(dict(
                mode=r.choice(['survival'] * 9 + ['creative', 'adventure']), worn=worn, off=r.choice(['air'] * 4 + ['shield', 'totem_of_undying']), sneak=r.random() < 0.15,
                effects=[f'effect give @s {r.choice(THEIRS)} {r.choice([5, 30, 1000])} {r.choice([0, 0, 1, 3])}' for _ in range(r.choice([0, 0, 0, 1, 2]))],
                values=[f'attribute @s {a} base set {r.choice(VALUES[a])}' for a in r.sample(sorted(VALUES), r.choice([0, 0, 0, 1, 2]))]))
        for p in self.people: p['blocks'] = p['off'] == 'shield'
        self.far = r.choice([1, 2.5, 4, 5.5])
        self.water = r.random() < 0.15
        self.blasts = []
        t = START
        for _ in range(r.choice([1, 1, 2])):
            how, spares = self.blast(r)
            self.blasts.append((t, how, spares, [round(r.uniform(*a), 2) for a in ((-2.5, 2.5), (0.1, 2.2) if 'Motion' not in how else (4, 7), (-1, 6))]))
            t += r.choice([1, 3, 9, 11, 25])
        spares = all(b[2] for b in self.blasts)
        some = TOUGH + SOFT * 2 if spares else TOUGH
        self.cover = {(r.randint(-2, 2), r.randint(0, 2), r.randint(1, 5)): r.choice(some) for _ in range(r.choice([0, 1, 3, 6, 12]))}
        # (Nobody stands within a block.)
        self.cover = {k: b for k, b in self.cover.items() if k[0] or k[2] not in (int(self.far), int(self.far) + 1)}
        self.beside = [(r.choice(BESIDE), round(r.uniform(-2.5, 2.5), 1), round(r.uniform(-1, 6), 1)) for _ in range(r.choice([0, 0, 1, 2]))]

    def blast(self, r):
        """How something blows up, and whether it spares blocks (as the rule mob_griefing says no)."""
        what = r.choice(['tnt', 'tnt', 'creeper', 'creeper', 'end_crystal', 'tnt_minecart', 'fireball', 'wither_skull', 'wind_charge', 'wind_charge', 'breeze_wind_charge', 'firework_rocket'])
        if what == 'tnt': return f'summon tnt %s {{fuse:4s,explosion_power:{r.choice([0.5, 1, 2, 4, 4, 9])}f}}', False
        if what == 'creeper':
            more = f',powered:{r.choice([0, 0, 1])}b' + r.choice(['', '', ',active_effects:[{id:speed,duration:200,amplifier:1b},{id:poison,duration:90}]'])
            return f'summon creeper %s {{Fuse:4s,ignited:1b,ExplosionRadius:{r.choice([1, 3, 3, 5])}b,NoGravity:1b{more}}}', True
        if what == 'end_crystal': return 'summon end_crystal %s {Tags:[boom]}', False
        if what == 'tnt_minecart': return f'summon tnt_minecart %s {{fuse:4,explosion_power:{r.choice([1, 4, 4])}f,NoGravity:1b}}', False
        if what == 'fireball': return f'summon fireball %s {{ExplosionPower:{r.choice([1, 1, 3])}b,Motion:[0.0,-3.0,0.0]}}', True
        if what == 'wither_skull': return f'summon wither_skull %s {{dangerous:{r.choice([0, 1])}b,Motion:[0.0,-3.0,0.0]}}', True
        if what == 'firework_rocket':
            n = r.choice([1, 3, 7])
            return f'summon firework_rocket %s {{Life:0,LifeTime:3,FireworksItem:{{id:firework_rocket,components:{{fireworks:{{explosions:[{",".join(["{shape:burst,colors:[I;255]}"] * n)}]}}}}}}}}', True
        return f'summon {what} %s {{Motion:[0.0,-3.0,0.0]}}', True

    def setup(self, k):
        x, y, z = place(k)
        who = (f'H{k}', f'W{k}')
        do = lambda w, cmds: [f'execute as {w} at @s run {c}' for c in cmds]
        near = f'x={x},y={y},z={z},distance=..40'
        room = [f'kill @e[type=!player,{near}]', f'fill {x - 6} {y} {z - 6} {x + 6} {y + 8} {z + 12} air strict', f'fill {x - 6} {y - 1} {z - 6} {x + 6} {y - 1} {z + 12} barrier strict', f'kill @e[type=!player,{near}]']
        room += [f'attribute {w} {a} base reset' for w in who for a in VALUES]
        things = []
        for w, p in zip(who, self.people):
            things += [f'clear {w}', f'experience set {w} 0 points', f'gamemode {p["mode"]} {w}', f'item replace entity {w} weapon.offhand with {p["off"]}', f'effect clear {w}'] + [f'item replace entity {w} armor.{s} with {i}' for s, i in p['worn']]
        out = [(1, room), (3, do(who[0], self.people[0]['values']) + do(who[1], self.people[1]['values'])), (40, things), (55, do(who[0], self.people[0]['effects']) + do(who[1], self.people[1]['effects']))]
        # (What stands in between comes last, and nothing of it is told of what stands beside it.)
        cover = [f'fill {x - 3} {y} {z - 2} {x + 3} {y + 2} {z + 7} water strict'] if self.water else []
        cover += [f'setblock {x + a} {y + b} {z + c} {block} strict' for (a, b, c), block in self.cover.items()]
        cover += [f'summon {m} {x + 0.5 + a} {y} {z + 0.5 + c} {{{"" if m in ("item", "experience_orb") else "NoAI:1b,Silent:1b,PersistenceRequired:1b,Facing:1b,"}{"Item:{id:stick}," if m == "item" else ""}{"Fixed:0b" if m != "experience_orb" else "Value:3s"}}}' for m, a, c in self.beside]
        out.append((66, cover))
        for t, how, _, (a, b, c) in self.blasts:
            out.append((t, [how % f'{x + 0.5 + a:.2f} {y + b:.2f} {z + 0.5 + c:.2f}']))
            if 'end_crystal' in how: out.append((t + 1, [f'damage @e[type=end_crystal,tag=boom,{near},limit=1] 1 generic']))
        joined = {}
        for t, cmds in out: joined.setdefault(t, []).extend(cmds)
        return sorted(joined.items())

    def stand(self, k, you=False):
        x, y, z = place(k)
        return (x + 0.5, y, z + 0.5 + self.far) if you else (x + 0.5, y, z + 0.5)

    def does(self, t, k, i, bot):
        p = self.people[i]
        if t == -14:
            bot.send(MOVE, struct.pack('>dddffB', *self.stand(k, bool(i)), (self.yaw, self.their_yaw)[i], 0, 1))
            bot.send(13)
        if t == -12 and p['sneak']: bot.sneak(True)
        if t == -10 and p['blocks']:
            bot.dig_seq += 1
            bot.send(67, vi(1) + vi(bot.dig_seq) + struct.pack('>ff', (self.yaw, self.their_yaw)[i], 0.0))
        if t == LENGTH - START and p['sneak']: bot.sneak(False)

    def tick(self, t, k, me, you): self.does(t, k, 0, me)

    def tock(self, t, k, me, you): self.does(t, k, 1, you)

    def __str__(self):
        one = lambda p: '; '.join(x for x in (p['mode'], p['off'] if p['off'] != 'air' else '', 'in ' + ', '.join(i for _, i in p['worn']) if p['worn'] else '', 'sneaking' if p['sneak'] else '', ', '.join(p['effects'] + p['values'])) if x)
        return '; '.join(f'{how % "at"} {at} in tick {t - START}' for t, how, _, at in self.blasts) + (' under water' if self.water else '') + f' -- ONE -- {one(self.people[0])} -- OTHER, {self.far} away -- {one(self.people[1])} -- cover {self.cover} beside {self.beside}'


def ordered(n, x, before=fight.ordered):
    # (How many blocks break is a throw of dice.)
    if n == 'explode': return x[:56] + x[64:]
    if n == 'set_entity_data':
        # (The breath of those in water, a tick earlier or later; and a lit creeper's mind changes twice a tick.)
        if re.match(r'\S+ 1=(?!300)\d+ *$', x) or x.startswith('creeper'): return None
    return before(n, x)


if __name__ == '__main__':
    fight.ordered = ordered
    fight.RULES.append('mob_griefing false')
    hold.Side, hold.Case = fight.Side, lambda r, foods: Case(r)
    if 'MOTION' in os.environ: fight.FIELDS.append('Motion')
    hold.FIELDS = fight.FIELDS + [f'{f} of the other' for f in fight.FIELDS]
    hold.main()
