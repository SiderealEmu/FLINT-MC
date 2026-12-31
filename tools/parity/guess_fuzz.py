#!/usr/bin/env python3
"""Clicks at random in every screen that holds items, by players whose game works out what comes of each click, as the real one does.

  guess_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED ROUNDS REPORTS [screen ...]

The rounds are click_fuzz.py's; in many of them a second player clicks about in the same chest. A first vanilla server
plays a round and shows in full what comes of every click. That is what the players on a second vanilla and on Flint then
say with their clicks (hashed by HashItems.java): mostly the truth, now and then with something wrong, left out or out of
date. Told is what those two servers answer differently: who guessed right must hear nothing, who guessed wrong the truth.
HASTE=0.3: how often the next move does not wait for
the answer. SHOW=1 prints the moves of each round. ONLY=17: only this round.
"""
import collections
import gzip
import json
import os
import random
import shutil
import struct
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import click_fuzz as cf
import course_fuzz  # noqa: F401 (the second vanilla's ports)
import java_diff
import javabot
import world_swap as ws
from javabot import rvi, st, vi
from registry_diff import nbt

RATE, WAIT, LONG = 60, float(os.environ.get('FAST', 2.5)), int(os.environ.get('LONG', 80))  # LONG: no new round after so many seconds.
MARK = b'the mark'
HASTE = float(os.environ.get('HASTE', 0.3))
PROBE = ('click', -999, 2, 3)  # (Nothing comes of it.)
NAMES = ('Actor', 'Other')
SHARED = [n for n, (what, own, inside, _) in cf.SCREENS.items() if inside and n not in ('donkey', 'llama')]
RESULT = ('inventory', 'crafting table')
BOOK = {}


class Hasher:
    def __init__(self, work, vanilla):
        jars = ':'.join(os.path.join(d, f) for top in ('libraries', 'versions') for d, _, fs in os.walk(f'{vanilla}/{top}', followlinks=True) for f in fs if f.endswith('.jar'))
        os.makedirs(f'{work}/java', exist_ok=True)
        subprocess.run([os.path.join(os.path.dirname(ws.JAVA), 'javac') if '/' in ws.JAVA else 'javac', '-cp', jars, '-d', f'{work}/java', f'{HERE}/HashItems.java'], check=True, stderr=subprocess.DEVNULL)
        self.run = subprocess.Popen([ws.JAVA, '-Xmx700M', '-cp', f'{jars}:{work}/java', 'HashItems'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, cwd=f'{work}/java')
        while self.run.stdout.readline().strip() != 'READY': pass
        self.known = {}

    def all(self, content):
        """The hashed stacks of a container_set_content without its head: every slot, then the cursor."""
        if content not in self.known:
            _, j = rvi(content, 0)
            self.run.stdin.write(f'wire {content[j:].hex()}\n')
            self.run.stdin.flush()
            said = self.run.stdout.readline().strip()
            while said.startswith('['): said = self.run.stdout.readline().strip()  # (A line of its log.)
            if said.startswith('ERROR'): sys.exit(said)
            self.known[content] = said.split(' ')
        return self.known[content]


class Ear(java_diff.Bot):
    def __init__(self, name):
        self.marks, self.heard, self.states, self.contents, self.extra = 0, [], collections.Counter(), [], {}
        super().__init__(name)

    def on_packet(self, pid, d):
        name = self.names.get(pid) if self.state == 'play' else None
        if name == 'system_chat' and MARK in d: self.marks += 1
        elif name in ('container_set_content', 'container_set_slot'):
            win, j = rvi(d, 0)
            self.states[win], j = rvi(d, j)
            where = 'open' if win else 'own'
            if name == 'container_set_content':
                self.contents.append(d[j:])
                self.heard.append((where, 'all', cf.in_order(d[j:])))
            else: self.heard.append((where, struct.unpack_from('>h', d, j)[0], cf.in_order(d[j + 2:])))
            return
        elif name == 'set_cursor_item': self.heard.append(('cursor', '', cf.in_order(d)))
        elif name == 'set_player_inventory': self.heard.append(('inventory', rvi(d, 0)[0], cf.in_order(d[rvi(d, 0)[1]:])))
        elif name == 'container_set_data': self.heard.append(('number', *struct.unpack_from('>hh', d, rvi(d, 0)[1])))
        elif name in ('open_screen', 'mount_screen_open'): self.window = rvi(d, 0)[0]
        elif name == 'container_close': self.heard.append(('closed', '', ''))
        if name not in ('open_screen', 'container_set_data'): super().on_packet(pid, d)

    def norm(self, name, d):
        return [super().norm(name, d)] if name == 'add_entity' else []


class Side:
    def __init__(self, kind, folder, where):
        shutil.rmtree(folder, ignore_errors=True)
        os.makedirs(f'{folder}/world')
        self.server = ws.Server(kind, folder, where, 'flat', 'false')
        self.cmd, self.bots, self.over = self.server.cmd, {}, False
        self.cmd(f'tick rate {RATE}')
        for name in NAMES:
            with ws.JOIN:
                javabot.HOST, javabot.PORT = '127.0.0.1', ws.PORTS[kind][0]
                bot = Ear(name)
            bot.sock.settimeout(0.005)
            while not bot.pos: bot.pump(0.05)
            bot.send(44)
            self.bots[name] = bot
        for c in ('gamerule advance_time false', 'gamerule send_command_feedback false', 'gamerule spawn_mobs false', 'gamerule fall_damage false', 'time set 6000', 'fill -4 -60 -4 8 -56 8 air', 'tp Actor 0.5 -60 0.5 0 0',
                  'tp Other 3.5 -60 0.5 0 0', 'give Actor filled_map', 'experience set @a 30 levels', 'recipe give @a *'): self.cmd(c)
        self.settle(0.2)
        for b in self.bots.values(): b.send(30, struct.pack('>dddB', *b.pos, 1))

    def settle(self, secs=WAIT / RATE):
        """Until both have heard all that came of what they did."""
        self.pump(secs)
        want = {b: b.marks + 1 for b in self.bots.values()}
        self.cmd('tellraw @a "the mark"')
        for _ in range(200):
            self.pump(0.004)
            if all(b.marks >= n for b, n in want.items()): return
        sys.exit('no mark is heard')

    def pump(self, secs):
        end = time.time() + secs
        while True:
            for b in self.bots.values(): b.pump(0.001)
            if time.time() >= end: return

    def play(self, name, cmds, moves, guesses, hasty=()):
        """Without guesses: what the screens hold after every move. With them: what is told after every move. After a hasty one the next follows before any answer."""
        for b in self.bots.values():
            if b.window: b.send(19, vi(b.window))
            b.window = 0
        self.settle()
        for b in self.bots.values(): b.heard = []
        for c in cmds: self.cmd(c)
        self.settle()
        both = any(who == 'Other' for who, _ in moves)
        for who in NAMES[:1 + both]:
            b = self.bots[who]
            if name != 'inventory':
                if any(c.startswith('summon') for c in cmds):
                    mob = [i for i, n in b.ents.items() if n in cf.ALL_MOBS][-1]
                    b.send(26, vi(mob) + vi(0) + b'\0\1')
                    b.send(43, bytes([0]))
                else: b.use_on(*cf.AT)
                self.settle()
                if not b.window: return None, None
            b.contents.clear()
            self.click(b, PROBE[1:], b'\0' + b'\0', cf.WRONG)
        self.settle()
        numbers = {who: [x for x in b.heard if x[0] == 'number'] for who, b in self.bots.items()}
        out = [{who: list(b.contents) for who, b in self.bots.items()}]
        for i, (who, m) in enumerate(moves):
            b = self.bots[who]
            if i - 1 not in hasty:
                for x in self.bots.values(): x.heard, x.contents = [], []
            if m[0] == 'click':
                slots, cursor, late = guesses[i] if guesses else ({}, '00', False)
                state = cf.WRONG if not guesses else b.states[b.window] - late & 0x7fff
                self.click(b, m[1:], vi(len(slots)) + b''.join(struct.pack('>h', k) + bytes.fromhex(v) for k, v in slots.items()) + bytes.fromhex(cursor), state)
            elif m[0] == 'button': b.send(17, vi(b.window) + vi(m[1]))
            elif m[0] == 'name': b.send(49, st(m[1]))
            elif m[0] == 'toggle': b.send(20, vi(m[1]) + vi(b.window) + bytes([m[2]]))
            elif m[0] == 'trade': b.send(52, vi(m[1]))
            elif m[0] == 'raw': b.send(m[1], bytes.fromhex(m[2]))
            elif m[0] == 'recipe': b.send(39, vi(b.window) + vi(m[1]) + bytes([m[2]]))
            if i not in hasty: self.settle()
            out.append({who: [] if i in hasty else list(b.heard if guesses else b.contents) for who, b in self.bots.items()})
        return out, numbers

    @staticmethod
    def click(b, m, guess, state):
        slot, button, mode = m
        b.send(18, vi(b.window) + vi(state) + struct.pack('>h', slot) + bytes([button]) + vi(mode) + guess)


def book():
    """The recipes of the book by the screen they are for. (A recipe for another one vanilla fails at.)"""
    all_, _ = nbt(gzip.open(f'{HERE}/../../src/assets/recipes.nbt.gz').read()[3:], 0, 10)
    kinds, out = {r['id']: r['recipe']['type'].removeprefix('minecraft:') for r in all_['recipes']}, collections.defaultdict(list)
    for i, d in enumerate(all_['displays']):
        kind = kinds[d['recipe']]
        for name in {'smelting': ['furnace'], 'smoking': ['smoker'], 'blasting': ['blast furnace']}.get(kind, ['inventory', 'crafting table'] if kind.startswith('crafting') else []): out[name].append(i)
    return out


def beside(r, name, creative):
    """What else a game sends while a screen is open: which thing in a bundle comes next, a recipe from the book, and, for what the server takes for the own inventory, keys and the creative screen."""
    own = cf.SCREENS[name][1]
    slots = 46 if name == 'inventory' else own + 36
    ways = [lambda: ('raw', 3, (vi(r.randrange(slots)) + vi(r.choice((-1, 0, 0, 1, 2, 5)))).hex(), 'choose in a bundle')]
    if name in BOOK: ways.append(lambda: ('recipe', r.choice(BOOK[name]), r.random() < 0.4))
    if name == 'inventory':
        ways += [lambda: ('raw', 54, struct.pack('>h', r.randrange(9)).hex(), 'hold'), lambda: ('raw', 41, (vi(r.choice((4, 5, 5, 8, 8))) + bytes(8) + b'\0' + vi(0)).hex(), 'drop, drop all or swap hands')]
        if creative:
            ids = {n[10:]: i for i, n in java_diff.Bot.kinds['item'].items()}

            def item():
                if r.random() < 0.2: return b'\0'
                many = r.choice((1, 1, 5, 64, 99, 100))
                return vi(many) + vi(ids[r.choice(('stone', 'diamond_sword', 'egg', 'iron_helmet', 'bundle', 'shulker_box'))]) + r.choice((b'\0\0', b'\0\0', b'\1\0\3\1\5'))
            ways += [lambda: ('raw', 57, (struct.pack('>h', r.choice((-1, 0, 1, 5, 8, 9, 36, 44, 45, 46, r.randrange(46)))) + item()).hex(), 'creative')] * 4
    return r.choice(ways)()


def plan(seed, wanted):
    name, cmds, moves = cf.plan(seed, wanted)
    r = random.Random(seed * 7 + 1)
    creative = 'gamemode creative Actor' in cmds
    out = []
    for i, m in enumerate(moves):
        if r.random() < 0.15 and (m[0] != 'click' or m[3] != 5):
            out += [('Actor', beside(r, name, creative)), ('Actor', PROBE)]
        out.append(('Actor', m))
        # (What a button or a name did is seen with the next click.)
        if m[0] != 'click': out.append(('Actor', PROBE))
    cmds = ['clear Other'] + [c.replace('Actor', '@a') if c.startswith(('gamemode', 'kill @e[type=item]')) else c for c in cmds]
    if name in SHARED and r.random() < 0.6:
        things = [c.split(' with ')[1] for c in cmds if ' with ' in c]
        for slot in range(0, 36, 3): cmds.append(f'item replace entity Other container.{slot} with {r.choice(things)}')
        own = cf.SCREENS[name][1]
        near = lambda: r.randrange(own) if r.random() < 0.7 else r.randrange(own + 36)
        both = []
        for x in out:
            while r.random() < 0.35:
                k = r.random()
                both.append(('Other', ('click', near(), r.choice((0, 0, 1)), 0) if k < 0.6 else ('click', near(), 0, 1) if k < 0.8 else ('click', near(), r.randrange(9), 2) if k < 0.9 else ('click', near(), 0, 6)))
            both.append(x)
        out = both
    return name, cmds, out, r


def guess(r, moves, seen, hasher):
    """What the players say of each move, from what the first server showed."""
    now, out = {who: hasher.all(l[-1]) for who, l in seen[0].items() if l}, []
    for (who, m), after in zip(moves, seen[1:]):
        if m[0] != 'click' or not after[who]:
            out.append(({}, '00', False))
            continue
        was, now[who] = now[who], hasher.all(after[who][-1])
        slots, cursor, late, is_ = {i: x for i, (x, y) in enumerate(zip(now[who], was)) if x != y and i < len(was) - 1}, now[who][-1], False, now[who]
        k = r.random()
        if k < 0.06 and slots: del slots[r.choice(list(slots))]
        elif k < 0.12: slots[r.randrange(len(was) - 1)] = r.choice(is_)
        elif k < 0.15: cursor = r.choice(is_)
        elif k < 0.18: slots, cursor = {}, '00'
        elif k < 0.21: late = True
        out.append((slots, cursor, late))
    return out


def last(heard, name):
    """What counts of the things told after a move: the last word on each slot."""
    out = {}
    for where, slot, what in heard:
        if where == 'number' and name == 'enchanting table': continue  # (The offers are chance.)
        if slot == 'all': out = {k: v for k, v in out.items() if k[0] == 'number'}
        out[where, slot] = what
    return out


def main():
    work, vanilla, flint, seed, rounds, reports, *wanted = sys.argv[1:]
    packets = json.load(open(f'{reports}/packets.json'))
    java_diff.Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for r, v in json.load(open(f'{reports}/registries.json')).items():
        java_diff.Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    cf.MOST = {n: json.load(open(f'{reports}/minecraft/components/item/{n[10:]}.json'))['components'].get('minecraft:max_stack_size', 1) for n in java_diff.Bot.kinds['item'].values()}
    cf.ALL_MOBS = {s[0][1:] for s in cf.SCREENS.values() if s[0] and s[0][0] == '@'}
    items, sides, made = java_diff.Bot.kinds['item'], {}, []

    def each(kinds, f):
        failed, got = [], {}

        def one(k):
            try: got[k] = f(k)
            except BaseException as e:  # noqa: BLE001
                failed.append(f'{k}: {e!r}')
        jobs = [threading.Thread(target=one, args=(k,)) for k in kinds]
        for j in jobs: j.start()
        for j in jobs: j.join()
        if failed: sys.exit('; '.join(failed))
        return got
    BOOK.update(book())
    os.makedirs(work, exist_ok=True)
    each(('vanilla', 'twin', 'flint', 'hasher'), lambda k: made.append(Hasher(work, vanilla)) if k == 'hasher' else sides.__setitem__(k, Side(k, f'{work}/{k}', flint if k == 'flint' else vanilla)))
    hasher, bad, clicks, silent, began = made[0], 0, 0, 0, time.time()
    only = os.environ.get('ONLY')
    todo = [int(only)] if only else list(range(int(rounds)))
    ahead, done = None, 0
    # (While two servers answer a round, the first plays the next.)
    for n, following in zip([None, *todo], [*todo, None]):
        if time.time() - began > LONG: break
        jobs = {}
        if following is not None:
            after = plan(int(seed) * 10000 + following, wanted or list(cf.SCREENS))
            jobs['vanilla'] = lambda after=after: sides['vanilla'].play(*after[:3], None)
        if ahead:
            (name, cmds, moves, r), seen = ahead
            guesses = guess(r, moves, seen, hasher)
            hasty = {i for i, (x, y) in enumerate(zip(moves, moves[1:])) if x[0] == y[0] and r.random() < HASTE}
            for k in ('twin', 'flint'): jobs[k] = lambda k=k: sides[k].play(name, cmds, moves, guesses, hasty)
        got = each(jobs, lambda k: jobs[k]())
        played, ahead = ahead, None
        if following is not None:
            if got['vanilla'][0] is None: print(f'round {following} {after[0]}: does not open')
            else: ahead = after, got['vanilla'][0]
        if not played: continue
        done += 1
        if (got['twin'][0] is None) != (got['flint'][0] is None):
            print(f'round {n} {name}: opens on one server only')
            continue
        numbers = {who: last(got['twin'][1][who], name) for who in NAMES}
        for i, (v, f) in enumerate(zip(got['twin'][0], got['flint'][0])):
            if not i: v, f = ({who: [('open', 'all', cf.in_order(l[-1]))] + n[who] if l else [] for who, l in x.items()} for x, n in ((v, got['twin'][1]), (f, got['flint'][1])))
            else: clicks += 1
            silent += i > 0 and not any(v.values())
            said = []
            for who in NAMES:
                a, b = last(v[who], name), last(f[who], name)
                # (The result of a craft is told again by vanilla whenever something changes in the grid.)
                if name in RESULT and (k := next((k for k in a if k[1] == 0), None)) and k not in b and i and guesses[i - 1][0].get(0) in (None, seen and hasher.all(seen[i][who][-1])[0] if seen[i][who] else None): del a[k]
                # (With all slots vanilla repeats the numbers too.)
                for x, y in ((a, b), (b, a)):
                    for k in [k for k, v in x.items() if k[0] == 'number' and k not in y and i and numbers[who].get(k) == v]: del x[k]
                numbers[who].update({k: v for k, v in a.items() if k[0] == 'number'})
                for k in a.keys() | b.keys():
                    if k[1] == 'all' and k in a and k in b and a[k] != b[k]:
                        at = next(j for j in range(0, len(a[k]) + 2, 2) if a[k][j:j + 2] != b[k][j:j + 2])
                        said.append(f'      {who} {k[0]} all, from byte {at // 2}: vanilla {a[k][max(0, at - 40):at + 60]}, flint {b[k][max(0, at - 40):at + 60]}')
                    elif a.get(k) != b.get(k): said.append(f'      {who} {k[0]} {k[1]}: vanilla {words(a.get(k), k, items)}, flint {words(b.get(k), k, items)}')
            if os.environ.get('SHOW') and i: print(f'  {i} {moves[i - 1]} guess {guesses[i - 1]}'[:300], {w: [x[:2] for x in v[w]] for w in v if v[w]})
            if said:
                bad += 1
                print(f'--- round {n} {name}, move {i} of {len(moves)}: {moves[i - 1] if i else "opening"}, before it {[m for _, m in moves[max(0, i - 4):max(0, i - 1)]]}, guess {guesses[i - 1] if i else ""}'[:600])
                print('\n'.join(sorted(said)[:8]))
                break
        sys.stdout.flush()
    for s in sides.values(): s.server.stop()
    hasher.run.kill()
    print(f'seed {seed}: {done} rounds, {clicks} moves in {time.time() - began:.0f} s, vanilla silent after {silent}, {bad} rounds differ')


def words(v, k, items):
    if not isinstance(v, str): return v
    if k[1] == 'all': return ' '.join(cf.stacks(v, items))[:400]
    d = bytes.fromhex(v)
    if not d or not d[0]: return 'empty'
    count, j = rvi(d, 0)
    item, j = rvi(d, j)
    return f'{count} {items[item][10:]} {d[j:].hex()[:60]}'


if __name__ == '__main__':
    main()
