#!/usr/bin/env python3
"""Anvils, grindstones and smithing tables with random things put in, on vanilla and on Flint.

  forge_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed] [anvil|grindstone|smithing ...]

Any item of the game with random enchantments (also too high or unfit ones), damage, earlier repairs, names,
stack sizes and repair materials of its own, with another beside it that may fit: the same thing, what repairs it, an enchanted
book, a template. What comes out, what it costs and what is left after it is taken are compared after every
click. A round tries 18 pairs (12 threes in a smithing table) in about a second. Same servers as click_fuzz.py;
SHOW=1 prints every pair of the rounds.
"""
import json
import os
import random
import re
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import click_fuzz
import javabot
from click_fuzz import differ, Side, stacks
from java_diff import Bot

LEVELS = {'aqua_affinity': 1, 'infinity': 1, 'binding_curse': 1, 'multishot': 1, 'looting': 3, 'feather_falling': 4, 'impaling': 5, 'fortune': 3, 'frost_walker': 2, 'flame': 1, 'density': 5, 'vanishing_curse': 1,
          'loyalty': 3, 'quick_charge': 3, 'sweeping_edge': 3, 'fire_protection': 4, 'power': 5, 'wind_burst': 3, 'soul_speed': 3, 'depth_strider': 3, 'piercing': 4, 'knockback': 2, 'punch': 2, 'channeling': 1,
          'fire_aspect': 2, 'blast_protection': 4, 'projectile_protection': 4, 'riptide': 3, 'efficiency': 5, 'luck_of_the_sea': 3, 'lure': 3, 'protection': 4, 'lunge': 3, 'bane_of_arthropods': 5, 'swift_sneak': 3,
          'mending': 1, 'thorns': 3, 'unbreaking': 3, 'breach': 4, 'smite': 5, 'silk_touch': 1, 'sharpness': 5, 'respiration': 3}
# Which of two that bar each other a book gives goes by a hash map in vanilla: never two of a set on one thing.
SETS = [set(x.split()) for x in ('sharpness smite bane_of_arthropods impaling density breach', 'protection fire_protection blast_protection projectile_protection', 'frost_walker depth_strider', 'multishot piercing',
                                 'riptide loyalty channeling', 'silk_touch fortune', 'infinity mending')]
REPAIRS = {'wooden': 'oak_planks', 'stone': 'cobblestone', 'iron': 'iron_ingot', 'chainmail': 'iron_ingot', 'golden': 'gold_ingot', 'diamond': 'diamond', 'netherite': 'netherite_ingot', 'leather': 'leather', 'copper': 'copper_ingot',
           'turtle': 'turtle_scute', 'elytra': 'phantom_membrane', 'shield': 'spruce_planks', 'mace': 'breeze_rod', 'wolf': 'armadillo_scute'}
SCREENS = {'anvil': ('anvil', 2), 'grindstone': ('grindstone[face=floor]', 2), 'smithing': ('smithing_table', 3)}


def like(x, y):
    """Whether two screens hold the same: the order of components and enchantments is that of vanilla's hash maps."""
    return x == y or sorted(bytes.fromhex(x)) == sorted(bytes.fromhex(y))


def short(item):
    return item.removeprefix('minecraft:')


class Things:
    """Every item and what it has from the start."""
    def __init__(self, reports, items):
        self.of = {}
        for n in items:
            with open(f'{reports}/minecraft/components/item/{short(n)}.json') as f: self.of[short(n)] = json.load(f)['components']
        self.all = sorted(self.of)
        self.worn = [n for n in self.all if 'minecraft:max_damage' in self.of[n]]
        self.fit = [n for n in self.all if 'minecraft:enchantable' in self.of[n]]
        self.templates = [n for n in self.all if n.endswith('smithing_template')]
        self.trims = [n for n in self.all if 'minecraft:provides_trim_material' in self.of[n]] or ['redstone', 'diamond', 'netherite_ingot', 'quartz', 'emerald']


def enchants(r, most):
    out = {}
    for e in r.sample(sorted(LEVELS), r.randint(1, most)):
        if not any(e in s and s & set(out) for s in SETS): out[e] = r.choice([1, r.randint(1, LEVELS[e]), LEVELS[e], LEVELS[e], LEVELS[e] + 1 if r.random() < 0.2 else 1])
    return '{' + ','.join(f'"minecraft:{e}":{n}' for e, n in out.items()) + '}'


def dressed(r, t, item):
    """An item with random data, as a command writes it, and how many."""
    has, c = t.of[item], []
    book = item == 'enchanted_book'
    if book and r.random() < 0.95: c.append('stored_enchantments=' + enchants(r, 4))
    if not book and r.random() < (0.55 if item in t.fit else 0.06): c.append('enchantments=' + enchants(r, 5))
    if 'minecraft:max_damage' in has:
        most = has['minecraft:max_damage']
        if r.random() < 0.06:
            most = r.choice([1, 3, 40, 5000])
            c.append(f'max_damage={most}')
        if r.random() < 0.7: c.append(f'damage={r.choice([0, 1, most // 2, most - 1, most, r.randint(0, most)])}')
        if r.random() < 0.04: c.append('unbreakable={}')
    if r.random() < 0.3: c.append(f'repair_cost={r.choice([0, 1, 1, 3, 7, 15, 31, 38, 39, 40, 63, 2147483647])}')
    if r.random() < 0.15: c.append(r.choice(['custom_name="Abc"', 'custom_name="Dust"', 'custom_name=""', 'item_name="Thing"']))
    if r.random() < 0.05: c.append(f'repairable={{items:"{r.choice(["dirt", "iron_ingot", "#planks"])}"}}')
    if r.random() < 0.03: c.append('!repairable')
    if r.random() < 0.03: c.append('enchantable={value:9}')
    if r.random() < 0.05 and 'minecraft:equippable' in has: c.append('trim={material:"redstone",pattern:"coast"}')
    if r.random() < 0.04: c.append('lore=["old"]')
    stack = has.get('minecraft:max_stack_size', 1)
    if r.random() < 0.05 and not any(x.startswith(('damage', 'max_damage')) for x in c) and 'minecraft:max_damage' not in has:
        stack = r.choice([1, 7, 99])
        c.append(f'max_stack_size={stack}')
    return item + (f'[{",".join(c)}]' if c else ''), r.choice([1, 1, 2, stack, r.randint(1, stack)]) if stack > 1 else 1


def pair(r, t):
    a = r.choice(t.worn if r.random() < 0.55 else t.fit if r.random() < 0.6 else ['enchanted_book'] if r.random() < 0.6 else t.all)
    x = r.random()
    if x < 0.35: b = a
    elif x < 0.62: b = 'enchanted_book'
    elif x < 0.85: b = REPAIRS.get(a.split('_')[0], 'iron_ingot')
    else: b = r.choice(t.all)
    return [dressed(r, t, a), None if r.random() < 0.08 else dressed(r, t, b)]


def three(r, t):
    a = r.choice(t.templates if r.random() < 0.95 else t.all)
    armour = [n for n in t.worn if n.endswith(('helmet', 'chestplate', 'leggings', 'boots'))]
    b = r.choice([n for n in t.all if n.startswith('diamond_')] if 'netherite' in a and r.random() < 0.8 else armour if r.random() < 0.85 else t.all)
    c = 'netherite_ingot' if 'netherite' in a and r.random() < 0.8 else r.choice(t.trims if r.random() < 0.9 else t.all)
    return [dressed(r, t, a), dressed(r, t, b), dressed(r, t, c)]


def plan(seed, wanted, t):
    """(screen, commands before it, clicks, which pair each click is about)."""
    r = random.Random(seed)
    name = wanted[seed % len(wanted)]
    block, n = SCREENS[name]
    mode = r.choice(['creative', 'survival'])
    air = 'item replace entity Actor '
    cmds = ['clear Actor', f'gamemode {mode} Actor', 'setblock 2 -60 2 air', 'kill @e[type=item]', 'kill @e[type=experience_orb]', f'xp set Actor {r.choice([0, 5, 30, 1000])} levels', f'setblock 2 -60 2 {block}']
    groups = [three(r, t) if name == 'smithing' else pair(r, t) for _ in range(36 // n)]
    moves, about = [], []
    for k, g in enumerate(groups):
        for i, thing in enumerate(g):
            if thing: cmds.append(f'{air}container.{k * n + i} with {thing[0]} {thing[1]}')
    where = lambda s: n + 1 + (27 + s if s < 9 else s - 9)   # The slot of the screen a slot of the player is.
    for k, g in enumerate(groups):
        now = []
        for i, thing in enumerate(g):
            if thing: now += [('click', where(k * n + i), 0, 0), ('click', i, 0, 0)]
        if name == 'anvil' and r.random() < 0.4: now += [('name', r.choice(['', 'Abc', 'Dust', 'x' * 50, 'y' * 51, '  ', 'a b']))]
        now.append(('click', -999, 2, 6))
        # An anvil in survival may break.
        if name != 'anvil' or mode == 'creative': now.append(('click', n, 0, r.choice([0, 1])))
        # What is left goes back.
        now += [('click', where(k * n + n - 1), 0, 0)] + [('click', i, 0, 1) for i in range(n)]
        moves += now
        about += [k] * sum(m[0] == 'click' for m in now)
    return name, cmds, moves, about, groups, mode


def main():
    vanilla, flint, password, reports, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 40, int(rest[1]) if len(rest) > 1 else 1
    wanted = rest[2:] or list(SCREENS)
    packets = json.load(open(f'{reports}/packets.json'))
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    items = Bot.kinds['item']
    t = Things(reports, items.values())
    click_fuzz.SCREENS.update({k: (v[0], v[1] + 1, 0, None) for k, v in SCREENS.items()})
    click_fuzz.ALL_MOBS = set()

    # The numbers of a screen (what it costs) follow its items: kept beside those of the click before.
    class Clicker(click_fuzz.Clicker):
        def on_packet(self, pid, data):
            if self.state == 'play' and pid == 19: self.costs.append(dict(self.extra))
            super().on_packet(pid, data)
    Clicker.costs = []
    click_fuzz.Clicker = Clicker
    javabot.HOST = '127.0.0.1'
    sides = [Side(vanilla, password), Side(flint, password)]
    bad = pairs = made = 0
    began = time.time()
    for seed in range(first, first + rounds):
        name, cmds, moves, about, groups, mode = plan(seed, wanted, t)
        got = [None, None]

        def run(i):
            sides[i].bot.costs = []
            got[i] = sides[i].play((name, cmds, moves)), sides[i].bot.costs[-len(about) - 1:]
        ts = [threading.Thread(target=run, args=(i,)) for i in (0, 1)]
        for x in ts: x.start()
        for x in ts: x.join()
        if None in got:
            print(f'seed {seed} {name}: a client was thrown out')
            return
        (v, vc), (f, fc) = got
        pairs += len(groups)
        clicks = [m for m in moves if m[0] == 'click']
        if len(v[1]) != len(about) or len(f[1]) != len(about):
            print(f'== seed {seed} {name}: {len(about)} clicks, answers {len(v[1])} / {len(f[1])}')
            bad += 1
            continue
        for i, (x, y) in enumerate(zip(v[1], f[1])):
            if os.environ.get('SHOW') and clicks[i] == ('click', -999, 2, 6): print(name, groups[about[i]], stacks(x, items)[:4], vc[i + 1:i + 2])
            costs = vc[i + 1:i + 2], fc[i + 1:i + 2]
            if like(x, y) and (costs[0] == costs[1] or name != 'anvil'): continue
            bad += 1
            print(f'== seed {seed} {name} {mode} {cmds[5][13:]}, click {clicks[i]} of {groups[about[i]]}\n      {moves[max(0, moves.index(clicks[i]) - 1)] if moves.count(clicks[i]) == 1 else ""}'
                  f'{differ(x, y, items)[:1200] if not like(x, y) else ""} costs {costs[0]} / {costs[1]}', flush=True)
            break
        else:
            if v[3] != f[3]:
                bad += 1
                print(f'== seed {seed} {name}: thrown {v[3]} / {f[3]}'[:1500])
    print(f'{rounds} rounds, {pairs} pairs in {time.time() - began:.0f} s: {bad} rounds differ')


if __name__ == '__main__':
    main()
