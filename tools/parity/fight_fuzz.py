#!/usr/bin/env python3
"""Fights between two players at random: weapons and what is enchanted on them, armour, shields, effects,
attributes, sneaking, sprinting and falling, hits in quick succession, from behind, from too far away, in teams.

  fight_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

Works like hold_fuzz.py (same servers, same data pack that counts the ticks and takes notes), but the second
player of each pair is hit by the first. Both players' notes and all they were told are compared. What needs dice
(Thorns, Unbreaking) is left out. RATE=50 is slow enough for a busy computer. Flint's
flint.toml needs `[tuning]` with `enabled = false`: a slow client gets fewer particles. CASES=3/7,... plays these fights only, SHOW=1 prints everything.
"""
import json
import os
import random
import re
import select
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import hold_fuzz as hold
import javabot
from hold_fuzz import LENGTH, PART, RATE, SHOW, START, alike, place, tidy
from javabot import vi
from machine_fuzz import split

FIELDS = [f for f in hold.FIELDS if f != 'XpTotal'] + ['XpLevel', 'XpP']
ATTACK, PUNCH, COMMAND, MOVE = 1, 46, 42, 31
SWORDS = [f'{m}_sword' for m in 'wooden stone copper golden iron diamond netherite'.split()]
AXES = [f'{m}_axe' for m in 'wooden stone copper golden iron diamond netherite'.split()]
OTHERS = 'air stick stone iron_pickaxe diamond_shovel netherite_hoe golden_hoe trident mace mace mace bow shield apple tnt'.split()
KEEN = {'sharpness': 5, 'smite': 5, 'bane_of_arthropods': 5, 'knockback': 2, 'fire_aspect': 2, 'looting': 3, 'sweeping_edge': 3, 'density': 5, 'breach': 4, 'impaling': 5}
WARD = {'protection': 4, 'fire_protection': 4, 'blast_protection': 4, 'projectile_protection': 4}
ARMOUR = {'head': ['iron_helmet', 'diamond_helmet', 'leather_helmet', 'turtle_helmet', 'carved_pumpkin', 'golden_helmet'],
          'chest': ['iron_chestplate', 'netherite_chestplate', 'leather_chestplate', 'elytra', 'copper_chestplate'],
          'legs': ['iron_leggings', 'chainmail_leggings', 'diamond_leggings'], 'feet': ['iron_boots', 'golden_boots', 'netherite_boots']}
OWN = 'strength strength weakness haste mining_fatigue speed slowness blindness invisibility jump_boost slow_falling levitation luck poison regeneration'.split()
THEIRS = 'resistance resistance absorption absorption health_boost fire_resistance invisibility glowing wither regeneration weakness oozing infested wind_charged weaving'.split()
VALUES = {'attack_damage': [0, 1, 3, 10], 'attack_knockback': [0, 1, 3], 'attack_speed': [1, 4, 100], 'sweeping_damage_ratio': [0, 0.5, 1], 'entity_interaction_range': [1, 3, 6], 'scale': [0.5, 1, 2]}
THEIR_VALUES = {'armor': [0, 10, 30], 'armor_toughness': [0, 12], 'knockback_resistance': [0.3, 1], 'max_health': [2, 40], 'max_absorption': [0, 8], 'scale': [0.3, 1, 2]}
BESIDE = 'cow husk spider armor_stand villager iron_golem pig item_frame wolf'.split()


def enchanted(r, item, some, chance):
    """The item, maybe with one to three of these enchantments."""
    if item in ('air', 'stick', 'stone', 'apple', 'tnt') or r.random() > chance: return item, []
    those = r.sample(sorted(some), min(len(some), r.choice([1, 1, 2, 3])))
    return item, ['enchantments={' + ','.join(f'{e}:{r.randint(1, some[e])}' for e in those) + '}']


def finished(item, extra):
    return item + (f'[{",".join(extra)}]' if extra else '')


class Case:
    def __init__(self, r):
        self.mode = r.choice(['survival'] * 7 + ['creative', 'adventure'])
        self.their_mode = r.choice(['survival'] * 9 + ['creative', 'adventure'])
        self.weapons = []
        for _ in range(2):
            item, extra = enchanted(r, r.choice(r.choice([SWORDS, SWORDS, AXES, OTHERS])), KEEN, 0.5)
            if extra == [] and item in SWORDS + AXES and r.random() < 0.15: extra.append(f'max_damage=30,damage={r.choice([28, 29])}')
            self.weapons.append(finished(item, extra))
        self.off = r.choice(['air'] * 4 + ['shield', 'iron_sword', 'totem_of_undying', 'torch'])
        self.their_hand = r.choice(['air', 'air', 'air', 'shield', 'shield', 'iron_sword', 'iron_axe'])
        self.their_off = r.choice(['air'] * 4 + ['shield', 'totem_of_undying', 'totem_of_undying'])
        if self.their_hand == 'shield' and r.random() < 0.2: self.their_hand = 'shield[damage=330]'
        self.worn, self.their_worn = [], []
        for slot, some in ARMOUR.items():
            for to, chance in ((self.worn, 0.1), (self.their_worn, 0.4)):
                if r.random() < chance:
                    item, extra = enchanted(r, r.choice(some), WARD, 0.4)
                    if r.random() < 0.15 and item not in ('carved_pumpkin',): extra.append('max_damage=30,damage=28')
                    to.append((slot, finished(item, extra)))
        give = lambda some: [f'effect give @s {r.choice(some)} {r.choice([5, 30, 1000])} {r.choice([0, 0, 1, 3])}' for _ in range(r.choice([0, 0, 0, 1, 1, 2]))]
        self.effects, self.their_effects = give(OWN), give(THEIRS)
        some = lambda values: [f'attribute @s {a} base set {r.choice(values[a])}' for a in r.sample(sorted(values), r.choice([0, 0, 0, 0, 1, 2]))]
        self.values, self.their_values = some(VALUES), some(THEIR_VALUES)
        self.wound = r.choice([0, 0, 0, 5, 12, 16])
        # Where they stand and look, and what they do besides.
        self.far = r.choice([0.9, 1.5, 2, 2.5, 2.5, 2.9, 3.2, 3.6, 4.5])
        self.aside = r.choice([0, 0, 0, 0.7, -1.2])
        self.yaw, self.their_yaw = r.choice([0, 0, 0, 0, 25, -40, 170]), r.choice([180, 180, 180, 180, 0, 90, 250])
        self.sneak, self.sprint, self.their_sneak = r.random() < 0.1, r.random() < 0.25, r.random() < 0.1
        self.fall = r.choice([0, 0, 0, 0.3, 1, 1.6, 2.5, 7]) if r.random() < 0.6 else 0
        self.blocks = r.random() < 0.7 and any('shield' in x for x in (self.their_hand, self.their_off))
        self.team = r.choice([None] * 8 + ['friendlyFire true', 'friendlyFire false'])
        self.beside = [(r.choice(BESIDE), round(r.uniform(-1.6, 1.6), 1), round(r.uniform(-1.6, 1.6), 1)) for _ in range(r.choice([0, 0, 1, 2]))]
        self.room = r.choice(['air'] * 6 + ['water', 'cobweb', 'ladder'])
        if self.room == 'ladder': self.values = [v for v in self.values if ' scale ' not in v]  # (Else the head is in the wall.)
        # The blows: [(tick, act)].
        self.acts, t = [], 0
        for _ in range(r.choice([1, 2, 3, 4])):
            self.acts.append((t, r.choice(['hit'] * 8 + ['swing', 'slot'])))
            t += r.choice([1, 2, 4, 9, 10, 11, 13, 17, 21, 26])
        self.back = r.choice([None] * 5 + [3, 12])  # (when the other one hits back)

    def setup(self, k):
        x, y, z = place(k)
        me, you = f'H{k}', f'W{k}'
        do = lambda who, cmds: [f'execute as {who} at @s run {c}' for c in cmds]
        room = [f'kill @e[type=!player,x={x},y={y},z={z},distance=..40]', f'fill {x - 6} {y} {z - 6} {x + 6} {y + 8} {z + 12} air', f'fill {x - 6} {y - 1} {z - 6} {x + 6} {y - 1} {z + 12} barrier',
                f'team leave {me}', f'team leave {you}'] + [f'attribute {w} {a} base reset' for w, v in ((me, VALUES), (you, THEIR_VALUES)) for a in v]
        if self.room == 'water': room.append(f'fill {x - 1} {y} {z - 1} {x + 1} {y} {z + 1} water strict')
        if self.room == 'cobweb': room.append(f'setblock {x} {y} {z} cobweb')
        if self.room == 'ladder': room += [f'fill {x} {y} {z - 1} {x} {y + 6} {z - 1} stone', f'fill {x} {y} {z} {x} {y + 6} {z} ladder[facing=south] strict']
        if self.team: room += [f'team add t{k}', f'team modify t{k} {self.team}', f'team join t{k} {me}', f'team join t{k} {you}']
        room += [f'summon {m} {x + 0.5 + self.aside + a} {y} {z + 0.5 + self.far + b} {{NoAI:1b,Silent:1b,PersistenceRequired:1b,Facing:1b,Fixed:0b}}' for m, a, b in self.beside]
        things = [f'clear {me}', f'clear {you}', f'kill @e[type=item,x={x},y={y},z={z},distance=..40]', f'kill @e[type=experience_orb,x={x},y={y},z={z},distance=..40]', f'experience set {me} 0 levels', f'experience set {you} 0 levels', f'experience set {me} 0 points', f'experience set {you} 0 points', f'gamemode {self.mode} {me}', f'gamemode {self.their_mode} {you}', f'item replace entity {me} hotbar.0 with {self.weapons[0]}', f'item replace entity {me} hotbar.3 with {self.weapons[1]}',
                  f'item replace entity {me} weapon.offhand with {self.off}', f'item replace entity {you} hotbar.0 with {self.their_hand}', f'item replace entity {you} weapon.offhand with {self.their_off}']
        things += [f'item replace entity {who} armor.{s} with {i}' for who, w in ((me, self.worn), (you, self.their_worn)) for s, i in w]
        return [(1, room), (3, do(me, self.values) + do(you, self.their_values)), (40, [f'effect clear {me}', f'effect clear {you}'] + things), (55, do(me, self.effects) + do(you, self.their_effects)),
                (60, [f'damage {you} {self.wound} generic'] if self.wound else [])]

    def stand(self, k, you=False):
        x, y, z = place(k)
        return (x + 0.5 + self.aside, y, z + 0.5 + self.far) if you else (x + 0.5, y, z + 0.5)

    def tick(self, t, k, me, you):
        """What the first player does in tick t after the first blow."""
        x, y, z = self.stand(k)
        go = lambda dy, ground: (me.send(MOVE, struct.pack('>dddffB', x, y + dy, z, self.yaw, 0, ground)), me.send(13))
        if t == -14: go(0, 1)
        if t == -8 and self.sneak: me.sneak(True)
        if t == -4 and self.sprint: me.send(COMMAND, vi(me.id) + vi(1) + vi(0))
        for when, what in self.acts:
            if self.fall and what == 'hit' and t in (when - 2, when - 1): go(self.fall + 0.2 if t == when - 2 else 0.2, 0)
            if self.fall and what == 'hit' and t == when + 1 and not any(w - 2 <= t <= w for w, _ in self.acts): go(0, 1)
            if t != when: continue
            if what == 'hit': me.send(ATTACK, vi(you.id))
            if what in ('hit', 'swing'): me.send(PUNCH)
            if what == 'slot':
                me.held = 3 - me.held
                me.send(54, struct.pack('>h', me.held))
            if self.sprint and what == 'hit': me.send(COMMAND, vi(me.id) + vi(1) + vi(0))
        if t == LENGTH - START:
            if self.sneak: me.sneak(False)
            if self.sprint: me.send(COMMAND, vi(me.id) + vi(2) + vi(0))

    def tock(self, t, k, me, you):
        """And the other one."""
        if t == -14:
            x, y, z = self.stand(k, True)
            you.send(MOVE, struct.pack('>dddffB', x, y, z, self.their_yaw, 0, 1))
            you.send(13)
        if t == -12 and self.their_sneak: you.sneak(True)
        if t == -10 and self.blocks:
            you.dig_seq += 1
            you.send(67, vi(0 if 'shield' in self.their_hand else 1) + vi(you.dig_seq) + struct.pack('>ff', self.their_yaw, 0.0))
        if t == self.back:
            you.send(ATTACK, vi(me.id))
            you.send(PUNCH)
        if t == LENGTH - START and self.their_sneak: you.sneak(False)

    def __str__(self):
        worn = lambda w: 'in ' + ', '.join(i for _, i in w) if w else ''
        first = [self.mode, ' then '.join(self.weapons), f'and {self.off}' if self.off != 'air' else '', worn(self.worn), 'sneaking' if self.sneak else '', 'sprinting' if self.sprint else '',
                 f'falling {self.fall}' if self.fall else '', f'in {self.room}' if self.room != 'air' else '', ', '.join(self.effects + self.values), 'does ' + ', '.join(f'{a} at {t}' for t, a in self.acts), f'looking {self.yaw}']
        other = [self.their_mode, f'{self.their_hand} and {self.their_off}', worn(self.their_worn), 'blocking' if self.blocks else '', 'sneaking' if self.their_sneak else '', ', '.join(self.their_effects + self.their_values),
                 f'wounded {self.wound}' if self.wound else '', f'{self.far} away, {self.aside} aside, looking {self.their_yaw}', f'hits back at {self.back}' if self.back is not None else '']
        return '; '.join(p for p in first if p) + ' -- AGAINST -- ' + '; '.join(p for p in other if p) + (f'; team {self.team}' if self.team else '') + (f'; beside {self.beside}' if self.beside else '')


def ordered(n, x):
    """(Several enchantments come in the order of a Java hash map; what the dead still ate does not matter.)"""
    if n == 'set_health' and x.startswith('00000000'): return 'dead'
    return x[:12] + ''.join(sorted(x[12:])) if n == 'set_equipment' else x


def sort_out(note):
    for f in ('Inventory', 'equipment'):
        if f in note: note[f] = re.sub(r'enchantments": \{([^}]*)\}', lambda m: f'enchantments": {sorted(m.group(1).split(", "))}', note[f])
    return note


RULES = ['natural_health_regeneration true', 'fall_damage true', 'pvp true', 'keep_inventory true', 'immediate_respawn false', 'mob_drops true', 'spawn_mobs false']


class Side(hold.Side):
    def __init__(self, *a):
        super().__init__(*a)
        for rule in RULES: self.rcon.cmd(f'gamerule {rule}')

    def play(self, cases):
        """Notes of every tick, and what was heard, for each fight."""
        r = self.rcon.cmd
        on = [k for k, c in enumerate(cases) if c]
        r('tick rate 20')
        each = []
        for k in on:
            for t, cmds in cases[k].setup(k):
                self.write(f's{k}_{t}', cmds or ['# nothing'])
                if cmds: each.append(f'execute if score t h matches {t} run function h:s{k}_{t}')
            c = cases[k]
            self.write(f'tp{k}', [f'tp {w}{k} {" ".join(map(str, c.stand(k, w == "W")))} {yaw} 0' for w, yaw in (('H', c.yaw), ('W', c.their_yaw))])
            each.append(f'execute if score t h matches 2 run function h:tp{k}')
            for w in 'HW':
                for i, t in enumerate(range(START - 1, START + LENGTH + 1, PART)):
                    self.write(f'note{w}{k}_{i}'.lower(), [f'data modify storage h:{w.lower()}{k} s{i} append value {{}}'] + [f'data modify storage h:{w.lower()}{k} s{i}[-1].{x} set from entity {w}{k} {x}' for x in FIELDS])
                    each.append(f'execute if score t h matches {t}..{min(t + PART - 1, START + LENGTH)} run function h:note{w.lower()}{k}_{i}')
                    r(f'data modify storage h:{w.lower()}{k} s{i} set value []')
        each.append('tellraw @a {"text":"","extra":["t",{"score":{"name":"t","objective":"h"}},"."]}')
        self.write('each', each)
        r('reload')
        self.pump(0.3)
        them = [(k, b, w) for w, bots in (('H', self.bots), ('W', self.ears)) for k, b in enumerate(bots) if k in on]
        for k, b, w in them:
            b.again()
            r(f'gamemode survival {w}{k}')
            for a in {**VALUES, **THEIR_VALUES}: r(f'attribute {w}{k} {a} base reset')
        self.pump(0.2)
        for _, b, _ in them: b.dead = False
        for k, b, w in them: r(f'kill {w}{k}')
        self.until(lambda: all(b.dead for _, b, _ in them), 'somebody would not die')
        for _, b, _ in them: b.again()
        self.until(lambda: all('20.0f' in r(f'data get entity {w}{k} Health') for k, _, w in them), 'nobody came back')
        for _, b, _ in them:
            b.log.clear(); b.at = 0; b.told = []; b.held = 0
            b.send(54, struct.pack('>h', 0))
        r('scoreboard players set t h 0')
        r(f'tick rate {RATE}')
        r('scoreboard players set go h 1')
        end = time.time() + 60
        now = 0
        while now < START + LENGTH + 2:
            if time.time() > end: raise RuntimeError(f'{self.name}: the clock stood still at {now}')
            ready = select.select([b.sock for _, b, _ in them], [], [], 0.01)[0]
            for k, b, w in them:
                if b.sock not in ready: continue
                b.pump(0.000001)
                log, b.log[:] = list(b.log), []
                for _, n, x in log:
                    m = re.search(r'\bt\D{0,40}?(\d+)\D{0,12}\.', x) if n == 'system_chat' else None
                    if not m:
                        b.told.append((b.at, n, x))
                        continue
                    b.at = int(m.group(1))
                    now = max(now, b.at)
                    if w == 'H': cases[k].tick(b.at - START, k, b, self.ears[k])
                    else: cases[k].tock(b.at - START, k, self.bots[k], b)
        r('scoreboard players set go h 0')
        out = {}
        for k in on:
            notes, heard = [], []
            for w, b in (('h', self.bots[k]), ('w', self.ears[k])):
                notes.append([sort_out(tidy(x)) for i in range(-(-(LENGTH + 2) // PART)) for x in split(re.sub(r'^.*?contents: ', '', r(f'data get storage h:{w}{k} s{i}'), flags=re.S))])
                last = {}
                alike([(t, n, x) for t, n, x in b.told if t < START - 1], last)
                also = cases[k].also(b.told) if hasattr(cases[k], 'also') else set()
                heard.append(also | {(n, y) for n, x in alike([(t, n, x) for t, n, x in b.told if t >= START - 1], last) if not re.fullmatch(r'(me|player) 10:00|item 8:.*', x) and (y := ordered(n, x)) is not None})
                if SHOW: print(f'{self.name} {k} {b.name}:', *[f'\n    {t - START} {n} {x[:160]}' for t, n, x in b.told if t >= START - 1])
            # (One list of notes, tick by tick: what is the other one's bears a mark.)
            # (Nor do the dead count: on vanilla their effects, hunger and fire go on.)
            for own in notes:
                dead = next((i for i, q in enumerate(own) if q.get('Health') == '0.0f'), len(own))
                own[dead:] = [{'Health': 'dead'}] * (len(own) - dead)
            if any(own[-1]['Health'] == 'dead' for own in notes): heard = [{(n, x) for n, x in h if n not in ('update_attributes', 'set_experience', 'remove_mob_effect', 'update_mob_effect') and ' 10:' not in x} for h in heard]
            both = [dict(a, **{f'{f} of the other': v for f, v in b.items()}) for a, b in zip(*notes)]
            if SHOW: print(f'{self.name} {k} notes:', *[f'\n    {i - 1} {f}: {str(q.get(f))[:150]}' for i, (p, q) in enumerate(zip([{}] + both, both)) for f in sorted(q) if p.get(f) != q.get(f)])
            out[k] = (both, heard)
        return out


if __name__ == '__main__':
    hold.Side, hold.Case = Side, lambda r, foods: Case(r)
    hold.FIELDS = FIELDS + [f'{f} of the other' for f in FIELDS]
    hold.main()
