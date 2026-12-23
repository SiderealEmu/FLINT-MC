#!/usr/bin/env python3
"""Digging at random: any block with any tool, enchanted or not, tired or in haste, under water, off the ground,
let go too early, given up, with another tool halfway or at two blocks in turn.

  dig_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

Works like fight_fuzz.py, but the second player only watches: compared is how fast the cracks grow, what breaks and
when, what it costs, and all that both are told. CASES=3/7,... plays these only, SHOW=1 prints everything.
"""
import json
import os
import random
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import fight_fuzz as fight
import hold_fuzz as hold
from fight_fuzz import MOVE, PUNCH, enchanted, finished
from hold_fuzz import LENGTH, START, place
from javabot import pos_long, vi

METALS = 'wooden stone copper golden iron diamond netherite'.split()
TOOLS = [f'{m}_{t}' for m in METALS for t in ('pickaxe', 'pickaxe', 'axe', 'shovel', 'hoe', 'sword')] + ['shears'] * 6 + ['air'] * 5 + 'stick trident mace bow shield brush bamboo'.split()
FAST = {'efficiency': 5, 'silk_touch': 1}
VALUES = {'block_break_speed': [0, 0.5, 2, 5], 'mining_efficiency': [0, 3, 20], 'submerged_mining_speed': [0.2, 1, 3], 'block_interaction_range': [1, 4.5, 6]}
# (What falls, runs, grows, throws dice when broken or is broken by what stands around it is for block_fuzz.py.)
NOT = 'air water lava bubble portal fire piston_head moving command structure jigsaw test_ sand gravel concrete_powder anvil dragon_egg infested bed_ spawner vault coral ice door light'.split()


class Case:
    blocks = []
    their_yaw = 180

    def __init__(self, r):
        self.block, self.other = r.choice(self.blocks), r.choice(self.blocks)
        self.mode = r.choice(['survival'] * 9 + ['creative', 'adventure'])
        self.tools = []
        for _ in range(2):
            item, extra = enchanted(r, r.choice(TOOLS), FAST, 0.35)
            if not extra and item[:2] in ('ir', 'di', 'sh') and r.random() < 0.15: extra.append('max_damage=30,damage=29')
            if self.mode == 'adventure' and item != 'air' and r.random() < 0.7: extra.append(f'can_break={{blocks:"{self.block.split("[")[0]}"}}')
            self.tools.append(finished(item, extra))
        self.water, self.air = r.random() < 0.2, r.random() < 0.15
        self.helmet = r.choice(['air'] * 5 + ['iron_helmet', 'iron_helmet[enchantments={aqua_affinity:1}]'])
        self.effects = [f'effect give @s {r.choice(["haste", "haste", "mining_fatigue", "conduit_power", "speed", "strength"])} {r.choice([5, 30, 1000])} {r.choice([0, 0, 1, 2, 4])}' for _ in range(r.choice([0, 0, 0, 1, 2]))]
        self.values = [f'attribute @s {a} base set {r.choice(VALUES[a])}' for a in r.sample(sorted(VALUES), r.choice([0, 0, 0, 1, 2]))]
        # What the player does: [(tick, act, which block)].
        hold_on = r.choice([1, 2, 4, 7, 12, 20, 33, 60, 90, 120])
        self.acts = [(0, 'start', 0), (hold_on, r.choice(['stop'] * 6 + ['give up', 'nothing']), 0)]
        if r.random() < 0.2: self.acts.append((r.choice([1, 5, 15]), 'slot', 0))
        if r.random() < 0.3:
            t = hold_on + r.choice([1, 2, 6, 10])
            self.acts += [(t, 'start', 1), (t + r.choice([3, 20, 50]), 'stop', 1)]
        self.acts.sort(key=lambda a: a[0])

    def setup(self, k):
        x, y, z = place(k)
        self.own = [pos_long(*self.at(k, i)).hex() for i in (0, 1)]
        me, you = f'H{k}', f'W{k}'
        do = lambda who, cmds: [f'execute as {who} at @s run {c}' for c in cmds]
        room = [f'fill {x - 6} {y} {z - 6} {x + 6} {y + 8} {z + 12} air strict', f'fill {x - 6} {y - 1} {z - 6} {x + 6} {y - 1} {z + 12} barrier strict', f'kill @e[type=!player,x={x},y={y},z={z},distance=..40]']
        room += [f'attribute {me} {a} base reset' for a in VALUES]
        if self.water: room += [f'fill {x - 1} {y} {z - 1} {x + 1} {y + 2} {z + 1} barrier strict', f'fill {x} {y} {z} {x} {y + 1} {z} water strict']
        room += [f'setblock {" ".join(map(str, self.at(k, i)))} {b} strict' for i, b in enumerate((self.block, self.other))]
        things = [f'clear {me}', f'gamemode {self.mode} {me}', f'gamemode adventure {you}', f'item replace entity {me} hotbar.0 with {self.tools[0]}', f'item replace entity {me} hotbar.3 with {self.tools[1]}', f'item replace entity {me} armor.head with {self.helmet}']
        return [(1, room), (3, do(me, self.values)), (40, [f'effect clear {me}', f'effect clear {you}'] + things), (55, do(me, self.effects))]

    def at(self, k, which):
        x, y, z = place(k)
        return (x + which, y + 1, z + 2)

    def stand(self, k, you=False):
        x, y, z = place(k)
        return (x + 0.5, y, z + 6.5) if you else (x + 0.5, y, z + 0.5)

    yaw = 0

    def tick(self, t, k, me, you):
        x, y, z = self.stand(k)
        if t == -14 or t == 1 and self.air:
            me.send(MOVE, struct.pack('>dddffB', x, y, z, 0, 0, 0 if self.air else 1))
            me.send(13)
        for when, what, which in self.acts:
            if t != when: continue
            if what == 'slot':
                me.held = 3 - me.held
                me.send(54, struct.pack('>h', me.held))
            elif what != 'nothing':
                me.dig_seq += 1
                me.send(41, vi({'start': 0, 'give up': 2, 'stop': 3}[what]) + pos_long(*self.at(k, which)) + bytes([2]) + vi(me.dig_seq))
                if what == 'start': me.send(PUNCH)

    def tock(self, t, k, me, you): pass

    def also(self, told):
        """How the cracks grew: every step, and after how many ticks the next one came."""
        steps, last = [], None
        for t, n, x in told:
            if n != 'block_destruction' or t < START - 1: continue
            which = next((i for i, p in enumerate(self.own) if p in x), None)
            if which is None: continue  # (another pair's)
            steps.append(f'{"" if last is None else t - last}:{which}{x[-2:]}')
            last = t
        if hold.SHOW: print('cracks', *steps)
        return {('cracks', ' '.join(steps))} if steps else set()

    def __str__(self):
        return '; '.join(p for p in (self.mode, self.block, f'then {self.other}' if any(w for _, _, w in self.acts) else '', ' or '.join(self.tools), 'under water' if self.water else '', 'off the ground' if self.air else '',
                                     f'in {self.helmet}' if self.helmet != 'air' else '', ', '.join(self.effects + self.values), ', '.join(f'{a} at {t}' for t, a, _ in self.acts)) if p)


if __name__ == '__main__':
    with open(f'{sys.argv[4]}/blocks.json') as f: every = json.load(f)
    Case.blocks = [b.removeprefix('minecraft:') for b in sorted(every) if not any(n in b for n in NOT)]
    hold.Side, hold.Case = fight.Side, lambda r, foods: Case(r)
    hold.FIELDS = fight.FIELDS + [f'{f} of the other' for f in fight.FIELDS]
    hold.main()
