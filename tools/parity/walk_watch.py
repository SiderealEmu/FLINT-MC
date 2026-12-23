#!/usr/bin/env python3
"""Players who walk, turn, crouch, glide, ride and get hurt at random, and what others beside them are told, tick by tick.

  walk_watch.py WORK_DIR VANILLA_DIR FLINT_BINARY [SEED] [COUNT] REPORTS

Every lane has a player who does something each time the server marks a tick (at five ticks a second, so that the answer is
there before the next one), and commands do things to them. One watcher hangs between four lanes, as in course_watch.py. A
second vanilla runs beside: lanes in which those two disagree are left out. LANE, SHOW, LINES and BUT as in course_watch.py.
SPEEDS=1 also compares the motion that the server itself gives each player at the start of a tick.
PAIRS=1 puts a second player into every lane: they walk about each other, get in each other's way and hit each other.
"""
import collections
import json
import os
import random
import re
import shutil
import struct
import sys
import threading
import time

import course_fuzz as cf
import world_swap as ws
import course_watch as cw
import java_diff
import javabot
from javabot import rvi, vi

TICKS = 130
SPEEDS, PAIRS = os.environ.get('SPEEDS'), os.environ.get('PAIRS')
WHO = 'WV' if PAIRS else 'W'
START = 14  # (By then everybody has arrived.)
ORDERS = ['tp {w} {at}', 'tp {w} {at} {yaw} {pitch}', 'tp {w} ~ ~ ~ {yaw} {pitch}', 'rotate {w} {yaw} {pitch}', 'damage {w} {hurt} player_attack at ~-2 ~ ~1', 'damage {w} {hurt} player_attack at ~3 ~1 ~2', 'damage {w} {hurt} fall at ~ ~ ~5', 'effect give {w} {effect} {n} {amp}',
          'effect clear {w}', 'attribute {w} scale base set {scale}', 'attribute {w} movement_speed base set 0.2', 'item replace entity {w} {slot} with {item}', 'ride {w} mount @e[tag=r{lane},limit=1]', 'ride {w} dismount',
          'execute as {w} at @s run tp @s ~{d} ~ ~', 'gamemode {mode} {w}', 'execute as {w} at @s run summon wind_charge ~ ~0.2 ~ {{Motion:[0d,-1d,0d]}}', 'tp @e[tag=r{lane},limit=1] {at}', 'kill {w}', 'item replace entity {w} armor.chest with elytra',
          'execute as {w} at @s run summon snowball ~0.1 ~3 ~0.05 {{Motion:[0d,-1d,0d]}}', 'effect give {w} levitation 1 {amp}']
EFFECTS = 'speed slowness invisibility glowing levitation slow_falling absorption jump_boost'.split()
SLOTS = 'armor.head armor.chest armor.legs armor.feet weapon.mainhand weapon.offhand'.split()


def life(n, who='W'):
    """What a player of a lane does, {tick: things}, and the commands to them."""
    r = random.Random(cf.SEED * 7919 + n + 'WV'.index(who) * 500009)
    name = f'{who}{n}'
    does, orders, mode = {}, {}, r.choice(('creative', 'survival', 'survival'))
    calm = r.random() < 0.4
    way, down = [0.0, 0.0], False
    # (Where they stand once they are there is told first.)
    does[START - 4] = [('move', None, None, False)]
    for t in range(START, TICKS):
        does[t] = acts = []
        if r.random() < 0.15: way = [r.uniform(-0.4, 0.4), r.uniform(-0.4, 0.4)] if r.random() < 0.75 else [0.0, 0.0]
        k = r.random()
        if k < 0.04:
            down = not down
            acts.append(('input', 0x20 if down else 0))
        elif k < 0.08: acts.append(('command', r.choice((1, 2, 1, 2, 6))))
        elif k < 0.11: acts.append(('swing',))
        elif k < 0.13: acts.append(('hold', r.randrange(9)))
        elif PAIRS and k < 0.23: acts.append(('hit',))
        k = r.random()
        turn = r.uniform(-60, 60), r.uniform(-20, 20)
        up = r.choice((0, 0, 0, 0.42, 0.2, -0.1, -0.4, -0.7))
        step = (*way[:1], up, way[1]) if r.random() < 0.9 else tuple(r.uniform(-1.5, 1.5) for _ in range(3))
        ground = r.random() < 0.5
        if k < 0.45: acts.append(('move', step, None, ground))
        elif k < 0.7: acts.append(('move', step, turn, ground))
        elif k < 0.8: acts.append(('move', None, turn, ground))
        elif k < 0.85: acts.append(('move', None, None, ground))
    for t in range(START, TICKS - 6, 9 if calm else 4):
        x, y, z = cw.corner(n)
        some = lambda k: round(r.uniform(-k, k), 3)
        orders[t] = [f'execute at {name} run ' + r.choice(ORDERS).format(w=name, lane=n, at=f'{x + r.randrange(3, cf.W - 3)}.5 {y + r.randrange(1, 5)} {z + r.randrange(3, cf.W - 3)}.5', yaw=some(180), pitch=some(80), hurt=r.choice((0.5, 1, 3)),
                     effect=r.choice(EFFECTS), n=r.choice((1, 2, 30)), amp=r.randrange(4), scale=r.choice((0.5, 1, 1.5)), slot=r.choice(SLOTS), item=r.choice(('stone', 'iron_helmet', 'elytra', 'iron_sword', 'air')), d=some(3), mode=r.choice(('creative', 'survival', 'spectator', 'survival')))]
    return does, orders, mode, r.choice(('pig', 'oak_boat', 'minecart', 'horse', 'armor_stand'))


class Walker(java_diff.Bot):
    """Does what is due when the server says that a tick has begun."""

    def __init__(self, name, lane):
        self.tick, self.does, self.dead = 0, {}, 0
        self.box = [(c + 1.0, c + top) for c, top in zip(cw.corner(lane), (cf.W - 1.0, cf.H - 2.5, cf.W - 1.0))]
        self.due, self.late, self.other = [], 0.06 if name[0] == 'W' else 0.09, None
        super().__init__(name)

    def pump(self, secs):
        super().pump(secs)
        # (Once that tick is surely over.)
        while self.due and time.time() >= self.due[0][0]:
            t = self.due.pop(0)[1]
            for a in self.does.get(t, ()):
                if t > self.dead: self.act(a)
            self.send(13)

    def norm(self, name, d):
        if name == 'system_chat' and b'a tick' in d:
            self.tick += 1
            self.due.append((time.time() + self.late, self.tick))
        elif name == 'player_combat_kill':
            # (They do nothing until they surely are back.)
            self.dead = self.tick + 1
            self.send(12, vi(0))
        return []

    def act(self, a):
        if a[0] == 'input': self.send(43, bytes([a[1]]))
        elif a[0] == 'command': self.send(42, vi(self.id) + vi(a[1]) + vi(0))
        elif a[0] == 'swing': self.send(46)
        elif a[0] == 'hit':
            if self.tick > self.other.dead: self.send(1, vi(self.other.id))
        elif a[0] == 'hold': self.send(54, struct.pack('>h', a[1]))
        elif self.pos:
            _, step, turn, ground = a
            # (Never through a wall of the lane.)
            if step: self.pos = [min(max(p + s, lo), hi) if lo - 1 <= p <= hi + 1 else p for p, s, (lo, hi) in zip(self.pos, step, self.box)]
            if turn: self.rot = [self.rot[0] + turn[0], min(max(self.rot[1] + turn[1], -90.0), 90.0)]
            at, rot, g = struct.pack('>ddd', *self.pos), struct.pack('>ff', *self.rot), bytes([ground])
            if step and turn: self.send(31, at + rot + g)
            elif step: self.send(30, at + g)
            elif turn: self.send(32, rot + g)
            else: self.send(33, g)


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    pack = f'{folder}/world/datapacks/s'
    os.makedirs(f'{pack}/data/s/function')
    open(f'{pack}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 1, "max_format": 999}}')
    lanes = [n for n in range(cf.COUNT) if not cw.LANE or n == int(cw.LANE)]
    build, clock, lives = [], {}, {(w, n): life(n, w) for n in lanes for w in WHO}
    groups = sorted({(n % 8 // 2, n // 8 // 2) for n in lanes})
    for n in lanes:
        x, y, z = cw.corner(n)
        ride = lives['W', n][3]
        build += [f'fill {x - 1} {y - 1} {z - 1} {x + cf.W} {y + cf.H} {z + cf.W} barrier', f'fill {x} {y} {z} {x + cf.W - 1} {y + cf.H - 1} {z + cf.W - 1} air']
        # They come from elsewhere: what is told of them starts to count then.
        clock.setdefault(1, []).append(f'summon {ride} {x + 4}.5 {y} {z + 4}.5 {{Tags:[r{n}],UUID:[I;{n},1,0,7],NoAI:1b,Silent:1b}}')
        for w in WHO:
            _, orders, mode, _ = lives[w, n]
            clock[1].extend([f'gamemode {mode} {w}{n}', f'execute in overworld run tp {w}{n} {x + 7}.5 {y} {z + 7}.5 0 0'])
            for t, c in orders.items(): clock.setdefault(t, []).extend(c)
            if SPEEDS:
                ask = json.dumps([f'speed {w}{n} ', {'nbt': 'Motion', 'entity': f'{w}{n}'}, ' ground ', {'nbt': 'OnGround', 'entity': f'{w}{n}'}])
                for t in range(START, TICKS): clock.setdefault(t, []).insert(0, f'tellraw @a[name=P{groups.index((n % 8 // 2, n // 8 // 2))}] {ask}')
    start = [f'schedule function s:at{t} {t + 1}t append' for t in range(1, TICKS + 2)]
    files = [('build', build), ('start', start)] + [(f'at{t}', ['tellraw @a "a tick"'] + clock.get(t, [])) for t in range(1, TICKS + 2)]
    for name, lines in files: open(f'{pack}/data/s/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
    s = ws.Server(kind, folder, where, 'flat', 'false')
    for c in ('spawn_mobs false', 'random_tick_speed 0', 'advance_time false', 'max_block_modifications 100000', 'natural_health_regeneration false', 'keep_inventory true', 'show_death_messages false', 'immediate_respawn true', 'show_advancement_messages false'): s.cmd(f'gamerule {c}')
    s.cmd('tick unfreeze')
    rows = (cf.COUNT + 7) // 8
    for row in range(rows): s.cmd(f'forceload add 0 {row * cf.APART} 255 {row * cf.APART + 31}')
    s.cmd('execute in the_nether run forceload add 0 0 15 15')
    s.cmd('execute in the_nether run fill 2 99 2 13 102 13 barrier')
    s.cmd('execute in the_nether run fill 3 100 3 12 101 12 air')
    s.cmd('function s:build')
    bots, walkers = [], {}

    def pump(secs):
        end = time.time() + secs
        while time.time() < end:
            for b in bots: b.pump(0.0005)

    def join(bot):
        with ws.JOIN:
            javabot.HOST, javabot.PORT = '127.0.0.1', ws.PORTS[kind][0]
            bots.append(b := bot())
        b.sock.settimeout(0.0005)
        while not b.pos: pump(0.1)
        return b
    eyes = []
    for i, (a, b) in enumerate(groups):
        eyes.append(join(lambda: cw.Watcher(f'P{i}')))
        s.cmd(f'gamemode spectator P{i}')
        s.cmd(f'tp P{i} {(a * 2 + 1) * cf.APART - 0.5} {cf.BASE + 3} {(b * 2 + 1) * cf.APART - 0.5}')
    for n in lanes:
        x, y, z = cw.corner(n)
        for w in WHO:
            walkers[w, n] = b = join(lambda: Walker(f'{w}{n}', n))
            b.does = lives[w, n][0]
            s.cmd(f'execute in the_nether run tp {w}{n} {n % 8 + 4} 100 {n // 8 % 8 + 4}')
            s.cmd(f'spawnpoint {w}{n} {x + 7} {y} {z + 7}')
            for e in eyes: e.lane_of[b.id], e.ents[b.id], e.usual[b.id] = n, f'{w}{n}', 2
        if PAIRS: walkers['W', n].other, walkers['V', n].other = walkers['V', n], walkers['W', n]
    pump(5)
    s.cmd('tick rate 5')
    if 'Failed to load function' in open(f'{folder}/server.log').read(): sys.exit(f'a function is wrong: {folder}/server.log')
    s.cmd('function s:start')
    while eyes[0].tick <= TICKS: pump(0.1)
    for (a, b), bot in zip(groups, eyes):
        mine = {b * 16 + a * 2, b * 16 + a * 2 + 1, b * 16 + 8 + a * 2, b * 16 + 9 + a * 2}
        for t, lane, who, name, said in bot.notes:
            said = re.sub(r'<(\d+)>', lambda m: bot.ents.get(int(m[1]), '?'), said)
            if name == 'add_entity' and who[0] in WHO: said = said[:-4]  # (Their heads start anywhere.)
            if name == 'explode': said = said[:48]  # (How many blocks it reached is a throw of dice.)
            if lane in mine and START <= t <= TICKS and not (cw.BUT and re.search(cw.BUT, f'{who} {name} {said}')): out[lane].append((t, who, name, said))
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    cw.read_reports(sys.argv[6])
    Walker.names, Walker.kinds = cw.Watcher.names, cw.Watcher.kinds
    said = [collections.defaultdict(list) for _ in range(3)]
    jobs = [threading.Thread(target=run, args=j) for j in ((k, f'{work}/{k}', w, o) for k, w, o in zip(('vanilla', 'twin', 'flint'), (vanilla, vanilla, flint), said))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    cw.compare(said, lambda n: life(n)[2], lambda n, who: '')


if __name__ == '__main__':
    main()
