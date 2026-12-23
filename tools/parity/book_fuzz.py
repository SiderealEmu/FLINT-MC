#!/usr/bin/env python3
"""Clicks at random in the recipe book, the same on a vanilla server and on Flint: what lands in
the grid or the furnace, what stays in the inventory, what is thrown out and which recipes are only
shown as a hint, after every single step.

  book_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS DATA [rounds] [first seed] [screen ...]

DATA: the vanilla data pack (`data/minecraft`), for what goes into a recipe. A round fills the
inventory with things for one to three recipes, some of them damaged, named or too few, then clicks
recipes (once or for as many as there are) between ordinary clicks. SHOW=1 prints what a round does.
"""
import glob
import json
import os
import random
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import click_fuzz
import javabot
from click_fuzz import SCREENS, Clicker, Side, count_for, stacks
from java_diff import Bot
from javabot import rvi, vi

BOOKS = {'inventory': 'craft', 'crafting table': 'craft', 'furnace': 'smelting', 'blast furnace': 'blasting', 'smoker': 'smoking'}
PARTS = ('key', 'ingredients', 'ingredient', 'input', 'material', 'target', 'dye', 'source')
# What makes a thing too good (or too worn) to be taken by the book.
ODD = ['[custom_name="Mine"]', '[enchantments={"minecraft:unbreaking":1}]', '[lore=["old"]]', '[max_stack_size=16]', '[damage=1,max_damage=9,max_stack_size=1]']


class Shown(list):
    """Hints do not count as answers to clicks."""

    def __len__(self): return sum(not x.startswith('ghost') for x in self)


class Reader(Clicker):
    ids = None
    shown = property(lambda self: self._shown, lambda self, l: setattr(self, '_shown', Shown(l)))

    def on_packet(self, pid, data):
        if self.state == 'play':
            name = Bot.names.get(pid)
            if name == 'place_ghost_recipe': self.shown.append('ghost ' + data[rvi(data, 0)[1]:].hex())
            if name == 'recipe_book_add' and self.ids is not None: self.ids.append(data)
        super().on_packet(pid, data)


def move(side, m, plain=Side.move):
    if m[0] != 'recipe': return plain(side, m)
    side.bot.send(SENDS['place_recipe'], vi(side.bot.window) + vi(m[1]) + bytes([m[2]]))
    # (A click that does nothing is answered with the whole screen.)
    return plain(side, ('click', -999, 2, 3))


def things(data):
    """The recipes by what they are made in: name -> (kind, list of alternatives for each part)."""
    tags = {}

    def tag(n):
        if n not in tags:
            tags[n] = [x for v in json.load(open(f'{data}/tags/item/{n}.json'))['values'] for x in one(v if isinstance(v, str) else v['id'])]
        return tags[n]

    def one(v):
        if isinstance(v, list): return [x for y in v for x in one(y)]
        if isinstance(v, dict): return one(v.get('id') or v.get('item') or '#' + v['tag'])
        return tag(v[1:].removeprefix('minecraft:')) if v.startswith('#') else [v.removeprefix('minecraft:')]
    out = {}
    for f in sorted(glob.glob(f'{data}/recipe/*.json')):
        r = json.load(open(f))
        kind = r['type'].removeprefix('minecraft:')
        parts = []
        for k in PARTS:
            v = r.get(k)
            if v is None: continue
            if k == 'key':
                rows = ''.join(r['pattern'])
                parts += [one(x) for c, x in v.items() for _ in range(rows.count(c))]
            elif k == 'ingredients': parts += [one(x) for x in v]
            else: parts.append(one(v))
        kind = 'craft' if kind.startswith('crafting') else kind
        if parts: out[os.path.basename(f)[:-5]] = (kind, parts)
    return out


def learn(side, names):
    """Which numbers the book has for each recipe: they are learnt one by one."""
    out, b = {}, side.bot
    side.rc.cmd('tick unfreeze')
    side.rc.cmd('recipe take Actor *')
    b.pump(0.3)
    for n in names:
        b.ids = []
        side.rc.cmd(f'recipe give Actor {n}')
        end = time.time() + 0.3
        while not b.ids and time.time() < end: b.pump(0.002)
        for d in b.ids: out.setdefault(n, []).append(rvi(d, rvi(d, 0)[1])[0])
    b.ids = None
    return out


def plan(seed, wanted, recipes, ids):
    rnd = random.Random(seed)
    screen = rnd.choice(wanted)
    mine = [n for n, r in recipes.items() if r[0] == BOOKS[screen]]
    # (Vanilla's server throws out who asks for a furnace's recipe at a crafting table.)
    others = [n for n, r in recipes.items() if (r[0] == 'craft') == (BOOKS[screen] == 'craft') and r[0] in BOOKS.values()]
    chosen = rnd.sample(mine, rnd.randint(1, 3)) + (rnd.sample(others, 1) if rnd.random() < 0.15 else [])
    pool = []
    for n in chosen:
        parts = recipes[n][1]
        pick = [rnd.choice(p) for p in parts]
        # The same for all, or a mix.
        if rnd.random() < 0.5: pick = [p[0] for p in parts]
        pool += pick
    cmds = ['clear Actor', f'gamemode {rnd.choice(["survival"] * 3 + ["creative"])} Actor', 'setblock 2 -60 2 air', 'kill @e[type=!player]', 'kill @e[type=item]']
    full, slots = rnd.random() < 0.2, list(range(36))
    rnd.shuffle(slots)
    for slot in slots if full else slots[:rnd.randint(1, 24)]:
        i = rnd.choice(pool) if rnd.random() < 0.85 else rnd.choice(['dirt', 'coal', 'stick', 'lava_bucket'])
        if rnd.random() < 0.12 and '[' not in i: i += rnd.choice(ODD)
        cmds.append(f'item replace entity Actor container.{slot} with {i} {count_for(rnd, i)}')
    if rnd.random() < 0.2: cmds.append(f'item replace entity Actor weapon.offhand with {rnd.choice(pool)} 1')
    what, own, inside, _ = SCREENS[screen]
    if what: cmds.append(f'setblock 2 -60 2 {what}')
    for slot in range(inside):
        if rnd.random() < 0.4:
            i = rnd.choice(pool + ['coal', 'iron_ingot'])
            cmds.append(f'item replace block 2 -60 2 container.{slot} with {i} {count_for(rnd, i)}')
    total = own + 36 if screen != 'inventory' else 46
    moves = []
    for _ in range(rnd.randint(4, 14)):
        r = rnd.random()
        known = [i for n in chosen for i in ids.get(n, ())]
        if r < 0.55 and known: moves.append(('recipe', rnd.choice(known), rnd.random() < 0.45))
        elif r < 0.75: moves.append(('click', rnd.randrange(own), rnd.choice((0, 0, 1)), 0))
        elif r < 0.85: moves.append(('click', rnd.randrange(own), 0, 1))
        else: moves.append(('click', rnd.randrange(total), rnd.choice((0, 1)), rnd.choice((0, 1))))
    return screen, cmds, moves


def main():
    global SENDS
    vanilla, flint, password, reports, data, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 100, int(rest[1]) if len(rest) > 1 else 1
    wanted = rest[2:] or list(BOOKS)
    packets = json.load(open(f'{reports}/packets.json'))['play']
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    SENDS = {k.removeprefix('minecraft:'): v['protocol_id'] for k, v in packets['serverbound'].items()}
    for r, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    items = Bot.kinds['item']
    click_fuzz.MOST = {n: json.load(open(f'{reports}/minecraft/components/item/{n[10:]}.json'))['components'].get('minecraft:max_stack_size', 1) for n in items.values()}
    click_fuzz.ALL_MOBS = set()
    click_fuzz.Clicker, Side.move = Reader, move
    javabot.HOST = '127.0.0.1'
    sides = [Side(vanilla, password), Side(flint, password)]
    recipes = things(data)
    numbers = '/tmp/book_fuzz.json'
    if not os.path.exists(numbers): json.dump(learn(sides[0], recipes), open(numbers, 'w'))
    ids = json.load(open(numbers))
    for s in sides:
        for c in ('recipe give Actor *', 'tick freeze'): s.rc.cmd(c)
        s.bot.pump(0.5)
    bad, steps, began = 0, 0, time.time()
    for seed in range(first, first + rounds):
        screen, cmds, moves = r = plan(seed, wanted, recipes, ids)
        got = [None, None]

        def run(i): got[i] = sides[i].play(r)
        ts = [threading.Thread(target=run, args=(i,)) for i in (0, 1)]
        for t in ts: t.start()
        for t in ts: t.join()
        if None in got: sys.exit(f'seed {seed} {screen}: a client was thrown out')
        (ov, sv, cv, tv, rv, _), (of, sf, cf, tf, rf, _) = got
        steps += len(moves)
        # What each step was answered: hints, then the screen.
        a, b = list(sv), list(sf)
        said = None
        if 'SHOW' in os.environ:
            print(screen, *cmds, *moves, sep='\n   ')
            for l in (a, b): print(*('   ' + (x if x.startswith('ghost') else ' '.join(stacks(x, items)))[:400] for x in l), sep='\n')
        if ov != of: said = f'opened: vanilla {ov}, flint {of}'
        elif a != b:
            i = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            step = sum(not x.startswith('ghost') for x in a[:i])
            ways = [x[i] if i < len(x) else 'nothing' for x in (a, b)]
            if any(w.startswith(('ghost', 'nothing')) for w in ways): said = f'step {step} {moves[min(step, len(moves) - 1)]}: vanilla {ways[0][:120]}, flint {ways[1][:120]}'
            else: said = f'step {step} {moves[step]}: {click_fuzz.differ(*ways, items)[:1200]}'
        elif cv != cf: said = f'closed: {click_fuzz.differ(cv, cf, items)[:1200]}'
        elif tv != tf: said = f'thrown: {tv} / {tf}'[:1200]
        elif rv != rf: said = f'left: {rv} / {rf}'[:1200]
        if said:
            bad += 1
            print(f'== seed {seed} {screen} {cmds[1]}: {said}', flush=True)
    print(f'{rounds} rounds, {steps} steps in {time.time() - began:.0f} s: {bad} rounds differ')


if __name__ == '__main__': main()
