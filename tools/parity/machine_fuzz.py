#!/usr/bin/env python3
"""Random little factories (furnaces, brewing stands, hoppers, crafters, droppers, campfires and
whatever hoppers reach into) on a vanilla server and on Flint: what every block holds is compared
after a few ticks, some more and many.

  machine_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD [rounds] [first seed]

Both servers: a fresh superflat world. A round builds 25 factories with the same commands while
time stands still, then steps on. At the end every factory is broken: the items and the
experience that come out are compared too. A round is the same for the same seed. Things that
roll dice (composting, droppers with a choice) are left out.
"""
import os
import random
import re
import sys
import threading
import time

sys.path[:0] = [os.path.dirname(os.path.abspath(__file__))]
from vanilla_run import Rcon

STEPS = [1, 1, 6, 1, 9, 30, 160, 250]
SIDES = ['north', 'south', 'east', 'west']
WAY = {'north': (0, 0, -1), 'south': (0, 0, 1), 'east': (1, 0, 0), 'west': (-1, 0, 0), 'down': (0, -1, 0), 'up': (0, 1, 0)}
SMELT = ['raw_iron', 'beef', 'sand', 'oak_log', 'iron_sword', 'wet_sponge', 'cactus', 'potato', 'raw_gold', 'cobblestone', 'dirt', 'kelp', 'golden_boots', 'netherrack']
FUEL = ['coal', 'stick', 'lava_bucket', 'bucket', 'oak_planks', 'blaze_rod', 'bamboo', 'dirt', 'wooden_sword', 'white_wool', 'coal_block', 'dried_kelp_block']
POTION = ['potion[potion_contents="minecraft:water"]', 'potion[potion_contents="minecraft:awkward"]', 'splash_potion[potion_contents="minecraft:water"]',
          'potion[potion_contents="minecraft:swiftness"]', 'lingering_potion[potion_contents="minecraft:strength"]', 'glass_bottle', 'potion[potion_contents="minecraft:healing"]']
REAGENT = ['nether_wart', 'redstone', 'glowstone_dust', 'gunpowder', 'dragon_breath', 'fermented_spider_eye', 'sugar', 'blaze_powder', 'dirt', 'breeze_rod', 'stone', 'magma_cream']
THINGS = ['dirt', 'stone', 'stick', 'ender_pearl', 'egg', 'diamond_sword', 'shulker_box', 'music_disc_cat', 'music_disc_13', 'book', 'written_book', 'enchanted_book', 'writable_book', 'cake', 'pumpkin_pie',
          'dirt[max_stack_size=3]', 'stick[custom_name="Rod"]', 'oak_log', 'oak_planks', 'iron_ingot', 'bucket', 'water_bucket', 'bundle', 'honey_bottle', 'potion', 'bone_meal']
CRAFT = [['oak_log'], ['oak_planks', None, None, 'oak_planks'], ['honeycomb_block'], ['iron_ingot', None, 'iron_ingot', None, 'iron_ingot'], ['honey_bottle'] * 2 + [None] + ['honey_bottle'] * 2,
         ['dirt'], ['milk_bucket'] * 3 + ['sugar', 'egg', 'sugar'] + ['wheat'] * 3, ['white_wool', 'red_dye'], ['book', 'ink_sac', 'feather'], ['gunpowder', 'paper'], ['iron_sword[damage=100]', 'iron_sword[damage=200]']]
FOOD = ['beef', 'potato', 'kelp', 'chicken', 'cod']
HOLDERS = ['chest', 'barrel', 'trapped_chest', 'shulker_box', 'dropper', 'dispenser', 'crafter', 'decorated_pot', 'jukebox', 'chiseled_bookshelf', 'furnace', 'smoker', 'blast_furnace', 'brewing_stand', 'hopper',
           'copper_chest', 'oak_shelf', 'composter', 'ender_chest', 'lectern', 'campfire', 'red_shulker_box']
SLOTS = {'chest': 27, 'barrel': 27, 'trapped_chest': 27, 'shulker_box': 27, 'red_shulker_box': 27, 'copper_chest': 27, 'dropper': 9, 'dispenser': 9, 'crafter': 9, 'hopper': 5, 'chiseled_bookshelf': 6, 'oak_shelf': 3,
         'furnace': 3, 'smoker': 3, 'blast_furnace': 3, 'brewing_stand': 5}


def nbt(item, count):
    """`name[a=b]` as an item in a block's data."""
    name, _, comps = item.partition('[')
    s = '{id:"minecraft:%s",count:%d' % (name, count)
    if comps:
        s += ',components:{' + re.sub(r'(^|,)([a-z_]+)=', r'\1"minecraft:\2":', comps[:-1]) + '}'
    return s


def listed(slots):
    return 'Items:[' + ','.join('%s,Slot:%db}' % (nbt(i, n), s) for s, (i, n) in sorted(slots.items())) + ']'


def some(r, n, pool, most=64, full=0.4):
    """Some of `n` slots filled from a pool."""
    out = {}
    for s in range(n):
        if r.random() < full:
            i = r.choice(pool)
            one = re.match('.*(sword|shulker|disc|bucket|bundle|potion|boots|enchanted|writable|cake|bottle)', i)
            cap = 3 if 'max_stack_size=3' in i else 1 if one else 16 if i in ('ender_pearl', 'egg', 'written_book') else 64
            out[s] = (i, min(cap, most, r.choice([1, 1, 2, 3, 7, cap - 1 or 1, cap])))
    return out


class Factory:
    def __init__(self, r):
        self.r, self.blocks, self.after = r, [], []
        self.used = {}
        getattr(self, r.choice(['furnace', 'furnace', 'brewer', 'chain', 'chain', 'chain', 'campfire', 'crafter', 'dropper']))()
        # A dropper with a choice throws dice.
        if any('dropper' in b or 'dispenser' in b for _, b, _ in self.blocks) and not self.after[-1:]:
            self.blocks = [b for b in self.blocks if b[1] != 'redstone_block']

    def put(self, at, block, data='', holds=True):
        if at in self.used or at[1] < 0:
            return False
        self.used[at] = holds
        self.blocks.append((at, block, data))
        return True

    def hopper(self, at, to, pool, full=0.4, most=64):
        r = self.r
        cool = r.choice([0, 0, 0, 1, 5, 8])
        self.put(at, f'hopper[facing={to}]', listed(some(r, 5, pool, most, full)) + (f',TransferCooldown:{cool}' if cool else ''))

    def comparator(self, at):
        """One beside the block, reading it."""
        side = self.r.choice(SIDES)
        d = WAY[side]
        c = (at[0] + d[0], at[1], at[2] + d[2])
        if at[1] == 0:
            back = {'north': 'south', 'south': 'north', 'east': 'west', 'west': 'east'}[side]
            self.put(c, f'comparator[facing={back}]')

    def furnace(self):
        r = self.r
        kind = r.choice(['furnace', 'smoker', 'blast_furnace'])
        slots = {}
        if r.random() < 0.8: slots[0] = (r.choice(SMELT), r.choice([1, 2, 3]))
        if r.random() < 0.7: slots[1] = (r.choice(FUEL), 1)
        if r.random() < 0.3: slots[2] = (r.choice(['iron_ingot', 'glass', 'charcoal', 'dirt', 'cooked_beef']), r.choice([1, 63, 64]))
        data = listed(slots)
        if r.random() < 0.4:
            data += ',lit_time_remaining:%ds,lit_total_time:%ds' % (r.choice([1, 5, 60, 300]), r.choice([100, 300, 1600]))
        if r.random() < 0.4:
            data += ',cooking_time_spent:%ds,cooking_total_time:%ds' % (r.choice([1, 95, 99, 150, 199]), r.choice([100, 200, 200]))
        if r.random() < 0.3:
            data += ',RecipesUsed:{"minecraft:iron_ingot_from_smelting_raw_iron":%d}' % r.choice([1, 10])
        at = (3, 1, 3)
        self.put(at, f'{kind}[facing={r.choice(SIDES)}]', data)
        if r.random() < 0.5: self.hopper((3, 2, 3), 'down', SMELT, most=3)
        if r.random() < 0.7: self.hopper((3, 0, 3), r.choice(['down'] + SIDES), ['dirt'], 0.1)
        if r.random() < 0.5:
            s = r.choice(SIDES)
            self.hopper((3 - WAY[s][0], 1, 3 - WAY[s][2]), s, FUEL, most=2)

    def brewer(self):
        r = self.r
        slots = {s: (r.choice(POTION), 1) for s in range(3) if r.random() < 0.6}
        if r.random() < 0.7: slots[3] = (r.choice(REAGENT), r.choice([1, 2]))
        if r.random() < 0.5: slots[4] = ('blaze_powder', r.choice([1, 2]))
        data = listed(slots) + ',Fuel:%db' % r.choice([0, 0, 1, 20])
        if r.random() < 0.4: data += ',BrewTime:%ds' % r.choice([1, 2, 40, 399])
        self.put((3, 1, 3), 'brewing_stand', data)
        if r.random() < 0.6: self.hopper((3, 2, 3), 'down', REAGENT, most=2)
        if r.random() < 0.6: self.hopper((3, 0, 3), r.choice(['down'] + SIDES), ['dirt'], 0.1)
        if r.random() < 0.6:
            s = r.choice(SIDES)
            self.hopper((3 - WAY[s][0], 1, 3 - WAY[s][2]), s, POTION + ['blaze_powder'], most=2)

    def holder(self, at, full=0.4, dice=True):
        r = self.r
        kind = r.choice(HOLDERS)
        if not dice and kind in ('dropper', 'dispenser'):
            kind = 'barrel'
        n = SLOTS.get(kind, 0)
        if kind == 'hopper':
            return self.hopper(at, r.choice(['down'] + SIDES), THINGS, full)
        state, data = '', ''
        if n:
            pool = [t for t in THINGS if 'book' in t and 'bundle' not in t] if kind == 'chiseled_bookshelf' else SMELT + FUEL if n == 3 and kind != 'oak_shelf' else POTION if kind == 'brewing_stand' else THINGS
            slots = some(r, n, pool, 1 if kind == 'chiseled_bookshelf' else 64, r.choice([0, 0.1, full, 1]))
            data = listed(slots)
            if kind == 'crafter' and r.random() < 0.5:
                off = [s for s in range(9) if s not in slots and r.random() < 0.5]
                data += ',disabled_slots:[I;%s]' % ','.join(map(str, off))
            if kind == 'chiseled_bookshelf':
                state = '[' + ','.join(f'slot_{s}_occupied={"true" if s in slots else "false"}' for s in range(6)) + ']'
        elif kind == 'decorated_pot' and r.random() < 0.6:
            data = 'item:%s}' % nbt(r.choice(['dirt', 'stick', 'stone']), r.choice([1, 63, 64]))
        elif kind == 'jukebox' and r.random() < 0.5:
            kind, state, data = 'jukebox', '[has_record=true]', 'RecordItem:%s}' % nbt('music_disc_cat', 1)
        elif kind == 'composter':
            # Only the first layer is certain; a full one gives its bone meal.
            state = '[level=%d]' % r.choice([0, 8])
        self.put(at, kind + state, data)
        if r.random() < 0.4: self.comparator(at)

    def chain(self):
        r = self.r
        at = (r.choice([2, 3, 4]), r.choice([1, 2, 3]), r.choice([2, 3, 4]))
        if r.random() < 0.6:
            self.holder((at[0], at[1] + 1, at[2]))
        elif r.random() < 0.6:
            for _ in range(r.choice([1, 2])):
                i = r.choice(['dirt', 'stone', 'stick', 'egg', 'diamond_sword', 'music_disc_cat'])
                n = 1 if 'sword' in i or 'disc' in i else r.choice([1, 2, 16])
                self.after.append((at, 'summon item %s {Item:' + nbt(i, n) + '},PickupDelay:%d}' % r.choice([0, 10, 32767])))
        for _ in range(r.choice([1, 2, 3, 4])):
            to = r.choice(['down', 'down'] + SIDES)
            self.hopper(at, to, THINGS, r.choice([0, 0.2, 0.6, 1]))
            if r.random() < 0.12:
                s = WAY[r.choice(SIDES)]
                self.put((at[0] + s[0], at[1], at[2] + s[2]), 'redstone_block', holds=False)
            if r.random() < 0.2: self.comparator(at)
            d = WAY[to]
            at = (at[0] + d[0], at[1] + d[1], at[2] + d[2])
            if at in self.used or at[1] < 0:
                return
        self.holder(at)

    def campfire(self):
        r = self.r
        slots = {s: (r.choice(FOOD), 1) for s in range(4) if r.random() < 0.6}
        spent = [r.choice([0, 1, 400, 595, 599]) for _ in range(4)]
        data = listed(slots) + ',CookingTimes:[I;%s],CookingTotalTimes:[I;600,600,600,600]' % ','.join(map(str, spent))
        self.put((3, 1, 3), r.choice(['campfire', 'soul_campfire', 'campfire[lit=false]']), data)

    def spout(self, kind, data):
        """A crafter or a dropper with something in front, set off later."""
        r = self.r
        to = r.choice(['down', 'up'] + SIDES)
        side = f'{to}_{r.choice(SIDES)}' if to in ('down', 'up') else f'{to}_up'
        self.put((3, 2, 3), f'crafter[orientation={side}]' if kind == 'crafter' else f'dropper[facing={to}]', data)
        d = WAY[to]
        if r.random() < 0.7: self.holder((3 + d[0], 2 + d[1], 3 + d[2]), dice=False)
        free = [s for s in WAY if (3 + WAY[s][0], 2 + WAY[s][1], 3 + WAY[s][2]) not in self.used and s != to]
        s = WAY[r.choice(free)]
        self.after.append(((3 + s[0], 2 + s[1], 3 + s[2]), 'setblock %s redstone_block'))

    def crafter(self):
        r = self.r
        slots = {s: (i, 1 if 'sword' in i or 'bucket' in i else r.choice([1, 2, 3])) for s, i in enumerate(r.choice(CRAFT)) if i}
        data = listed(slots)
        if r.random() < 0.4:
            data += ',disabled_slots:[I;%s]' % ','.join(str(s) for s in range(9) if s not in slots and r.random() < 0.5)
        self.spout('crafter', data)

    def dropper(self):
        r = self.r
        i = r.choice(THINGS)
        self.spout('dropper', listed({r.randrange(9): list(some(r, 1, [i], 64, 1).values())[0]}))


def tidy(text):
    """An answer to `data get` without where, its fields in order (`RecipesUsed` too: vanilla
    keeps that one in an order of its own)."""
    text = re.sub(r'^-?\d+, -?\d+, -?\d+ has the following block data: ', '', text)
    if not text.startswith('{'):
        return text
    fields = [f for f in split(text) if not re.match('[xyz]: ', f)]
    return ', '.join(sorted('RecipesUsed: ' + ', '.join(sorted(split(f[13:]))) if f.startswith('RecipesUsed: ') else f for f in fields))


def split(text):
    """The fields of a compound."""
    out, depth, start, quoted = [], 0, 1, False
    for i, ch in enumerate(text):
        if ch == '"': quoted = not quoted
        if quoted: continue
        if ch in '{[': depth += 1
        if ch in '}]': depth -= 1
        if (ch == ',' and depth == 1) or depth == 0:
            out.append(text[start:i].strip())
            start = i + 1
    return [f for f in out if f]


class Side:
    def __init__(self, port, password):
        self.rcon, self.said = Rcon(port, password), []
        c = self.rcon.cmd
        for x in ('tick freeze', 'tick rate 1000', 'gamerule random_tick_speed 0', 'gamerule advance_weather false', 'gamerule spawn_mobs false', 'forceload add 0 0 63 63'):
            c(x)

    def time(self):
        return int(re.search(r'\d+', self.rcon.cmd('time query gametime')).group())

    def step(self, n):
        end = self.time() + n
        self.rcon.cmd(f'tick step {n}')
        while self.time() < end:
            time.sleep(0.01)

    def play(self, plans):
        """Everything seen, as (step, factory, block, words)."""
        c, out = self.rcon.cmd, []
        c('kill @e[type=!player]')
        for y in (-60, -59, -58, -57, -56):
            c(f'fill 0 {y} 0 63 {y} 63 air strict')
        c('kill @e[type=!player]')
        where = lambda k, at: '%d %d %d' % (k % 5 * 12 + at[0], -60 + at[1], k // 5 * 12 + at[2])
        for k, f in enumerate(plans):
            for at, block, data in f.blocks:
                a = c(f'setblock {where(k, at)} {block}{"{" + data + "}" if data else ""}')
                if not a.startswith('Changed'): out.append((-1, k, block, a))
        for k, f in enumerate(plans):
            for at, cmd in f.after:
                p = where(k, at)
                if cmd.startswith('summon'): p = ' '.join(str(int(v) + e) for v, e in zip(p.split(), (0.5, 1, 0.5)))
                a = c(cmd % p)
                if a.startswith('Could') or '<--' in a: out.append((-1, k, cmd, a))
        for n, steps in enumerate(STEPS):
            self.step(steps)
            for k, f in enumerate(plans):
                for at, block, _ in f.blocks:
                    if f.used[at]: out.append((n, k, block, tidy(c(f'data get block {where(k, at)}'))))
        kinds = sorted({b.split('[')[0] for f in plans for _, b, _ in f.blocks})
        for k, f in enumerate(plans):
            for at, block, _ in f.blocks:
                name = block.split('[')[0]
                for state in {'furnace': ['lit=true'], 'smoker': ['lit=true'], 'blast_furnace': ['lit=true'], 'brewing_stand': ['has_bottle_0=true', 'has_bottle_1=true', 'has_bottle_2=true'], 'comparator': ['powered=true'],
                              'hopper': ['enabled=true'], 'jukebox': ['has_record=true'], 'composter': [f'level={v}' for v in range(9)], 'crafter': ['triggered=true', 'crafting=true'],
                              'chiseled_bookshelf': [f'slot_{v}_occupied=true' for v in range(6)]}.get(name, []):
                    out.append((90, k, block, state + ' ' + c(f'execute if block {where(k, at)} {name}[{state}]')))
        def lying(n):
            # (Of all factories together: some things are thrown far.)
            total = {}
            for i in c('execute as @e[type=item] run data get entity @s Item').split(' has the following entity data: ')[1:]:
                i = i[:i.rindex('}') + 1]
                kind = re.sub(r'count: \d+(, )?', '', i)
                total[kind] = total.get(kind, 0) + int(re.search(r'count: (\d+)', i).group(1))
            out.extend((n, -1, 'on the ground: ' + k, str(v)) for k, v in sorted(total.items()))
            for k in range(len(plans)):
                box = f'x={k % 5 * 12 - 3},y=-62,z={k // 5 * 12 - 3},dx=11,dy=20,dz=11'
                orbs, counts = (re.findall(r'data: (\d+)', c(f'execute as @e[type=experience_orb,{box}] run data get entity @s {what}')) for what in ('Value', 'Count'))
                out.append((n, k, 'experience', str(sum(int(a) * int(b) for a, b in zip(orbs, counts)))))
        lying(91)
        for k, f in enumerate(plans):
            for at, block, _ in f.blocks:
                c(f'setblock {where(k, at)} air destroy')
        lying(92)
        return out


def main():
    a = sys.argv
    sides = [Side(int(p), a[3]) for p in a[1:3]]
    rounds, first = int(a[4]) if len(a) > 4 else 1, int(a[5]) if len(a) > 5 else 1
    bad = seen = 0
    t0 = time.time()
    for seed in range(first, first + rounds):
        r = random.Random(seed)
        plans = [Factory(r) for _ in range(25)]
        got = [None, None]
        def go(i):
            got[i] = sides[i].play(plans)
        ts = [threading.Thread(target=go, args=(i,)) for i in (0, 1)]
        for t in ts: t.start()
        for t in ts: t.join()
        told = set()
        seen += len(got[0])
        def keyed(answers):
            out, turn = {}, {}
            for n, k, block, said in answers:
                i = turn[n, k, block] = turn.get((n, k, block), -1) + 1
                out[n, k, i, block] = said
            return out
        van, fl = map(keyed, got)
        for key in list(van) + [k for k in fl if k not in van]:
            n, k, _, block = key
            v, f = van.get(key, 'nothing'), fl.get(key, 'nothing')
            # What is left of a fraction of experience is a throw of dice.
            if block == 'experience' and abs(int(v) - int(f)) <= 2: continue
            if v != f and (k < 0 or k not in told):
                told.add(k)
                bad += 1
                built = f'\n   built {plans[k].blocks} {plans[k].after}' if k >= 0 else ''
                print(f'seed {seed} factory {k} step {n} {block}:\n   vanilla {v}\n   flint   {f}{built}')
    for s in sides: s.rcon.cmd('tick rate 20')
    print(f'{rounds} rounds, {rounds * 25} factories, {seen} answers in {time.time() - t0:.0f} s: {bad} factories differ')


if __name__ == '__main__':
    main()
