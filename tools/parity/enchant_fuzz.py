#!/usr/bin/env python3
"""Enchanting tables on vanilla and on Flint: the same seed, books around and items, the same offers and results?

  enchant_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

What a table offers goes by a number each player has (`XpSeed`). A round writes the same number into the saved
player on both servers, joins, puts 34 items of all kinds (some worn, enchanted, stacked or made enchantable) into a
table among 0 to 15 bookshelves, reads the costs and the hints, and takes one offer at the end. 2 s a round.
"""
import gzip
import hashlib
import json
import os
import random
import struct
import sys
import threading
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import click_fuzz
import javabot
from click_fuzz import differ, stacks
from forge_fuzz import dressed, like, Things
from java_diff import Bot
from vanilla_run import Rcon

KEY = b'\x03\x00\x06XpSeed'
SHELVES = [(x, y, z) for y in (-60, -59) for x in range(0, 5) for z in range(0, 5) if x in (0, 4) or z in (0, 4)]


def saved(world):
    """The file of the player (named by the id an offline server gives)."""
    d = bytearray(hashlib.md5(b'OfflinePlayer:Magician').digest())
    d[6], d[8] = d[6] & 15 | 0x30, d[8] & 63 | 0x80
    return f'{world}/players/data/{uuid.UUID(bytes=bytes(d))}.dat'


def written(f): return os.stat(f).st_mtime_ns if os.path.exists(f) else 0


def seeded(world, seed):
    """Writes the number into the saved player."""
    f = saved(world)
    if not os.path.exists(f): return False
    with gzip.open(f) as g: d = g.read()
    i = d.index(KEY) + len(KEY)
    with gzip.open(f, 'wb') as g: g.write(d[:i] + struct.pack('>i', seed) + d[i + 4:])
    return True


class Side:
    def __init__(self, ports, password, world):
        self.port, rcon = map(int, ports.split(':'))
        self.rc, self.world, self.bot = Rcon(rcon, password), world, None

    def join(self):
        javabot.PORT = self.port
        self.bot = click_fuzz.Clicker('Magician')
        while not (self.bot.pos and self.bot.id): self.bot.pump(0.05)
        self.bot.send(44)
        self.bot.sock.settimeout(0.002)

    def leave(self):
        f = saved(self.world)
        before, until = written(f), time.time() + 5
        self.bot.sock.close()
        while 'Magician' in self.rc.cmd('list'): time.sleep(0.02)
        # (Flint writes the file beside the game, a moment after they are gone.)
        while written(f) == before and time.time() < until: time.sleep(0.02)
        time.sleep(float(os.environ.get("REST", 0.05)))

    def play(self, seed, shelves, items, offer):
        """The answers to each item, then what an offer made of the last."""
        self.leave()
        if not seeded(self.world, seed): raise RuntimeError('no saved player')
        with javabot_lock: self.join()
        b, c = self.bot, self.rc.cmd
        for x in ['clear Magician', 'gamemode creative Magician', 'xp set Magician 100 levels', 'tp Magician 2.5 -60 1.5', 'fill 0 -60 0 4 -58 4 air', 'setblock 2 -60 2 enchanting_table'] + \
                [f'setblock {x} {y} {z} bookshelf' for x, y, z in shelves] + [f'item replace entity Magician container.{i} with {it} {n}' for i, (it, n) in enumerate(items)]: c(x)
        c('item replace entity Magician container.35 with lapis_lazuli 64')
        b.pump(0.15)
        b.shown.clear()
        b.extra.clear()
        b.use_on(2, -60, 2)
        for _ in range(60):
            b.pump(0.025)
            if b.window and b.shown and len(b.extra) > 9: break
        out = []

        def click(slot, button, mode):
            n = len(b.shown)
            b.send(18, javabot.vi(b.window) + javabot.vi(click_fuzz.WRONG) + struct.pack('>h', slot) + bytes([button]) + javabot.vi(mode) + javabot.vi(0) + b'\0')
            for _ in range(80):
                b.pump(0.005)
                if len(b.shown) > n: break
        where = lambda s: 2 + (27 + s if s < 9 else s - 9)
        click(where(35), 0, 1)
        for i in range(len(items)):
            click(where(i), 0, 0)
            click(0, 0, 0)
            b.pump(0.012)
            out.append((dict(b.extra), b.shown[-1]))
            if i + 1 < len(items):
                click(0, 0, 0)
                click(where(i), 0, 0)
        b.send(17, javabot.vi(b.window) + javabot.vi(offer))
        b.pump(0.1)
        click(-999, 2, 6)
        out.append(({}, b.shown[-1]))
        b.send(19, javabot.vi(b.window))
        b.window = 0
        return out


javabot_lock = threading.Lock()


def main():
    vanilla, flint, password, reports, vworld, fworld, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 20, int(rest[1]) if len(rest) > 1 else 1
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in json.load(open(f'{reports}/packets.json'))['play']['clientbound'].items()}
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    names = Bot.kinds['item']
    t = Things(reports, names.values())
    click_fuzz.ALL_MOBS = set()
    javabot.HOST = '127.0.0.1'
    sides = [Side(vanilla, password, vworld), Side(flint, password, fworld)]
    for s in sides:
        s.join()
        for c in ('op Magician', 'gamerule send_command_feedback false', 'gamerule spawn_mobs false', 'kill @e[type=!player]', 'tick unfreeze', 'tick rate 200'): s.rc.cmd(c)
        s.bot.pump(0.3)
    bad = tried = offers = 0
    began = time.time()
    for seed in range(first, first + rounds):
        r = random.Random(seed)
        n = r.choice([0, 1, 5, 10, 14, 15, 15, 15, 32])
        items = [dressed(r, t, r.choice(t.fit if r.random() < 0.85 else ['book', 'book', r.choice(t.all)])) for _ in range(34)]
        # Mostly things that a table takes: nothing on them yet.
        items = [(i.split('[')[0], n) if r.random() < 0.7 else (i, n) for i, n in items]
        what = r.getrandbits(32) - (1 << 31), r.sample(SHELVES, min(n, len(SHELVES))), items, r.randrange(3)
        got = [None, None]

        def run(i): got[i] = sides[i].play(*what)
        ts = [threading.Thread(target=run, args=(i,)) for i in (0, 1)]
        for x in ts: x.start()
        for x in ts: x.join()
        if None in got: sys.exit('a player was thrown out')
        for i, (v, f) in enumerate(zip(*got)):
            tried += i < len(items)
            offers += any(v[0].get(k) for k in range(3))
            if v[0] == f[0] and like(v[1], f[1]): continue
            bad += 1
            print(f'== {seed}: seed {what[0]}, {len(what[1])} shelves, {"offer " + str(what[3]) + " of " if i == len(items) else ""}{items[min(i, len(items) - 1)]}: {v[0]} / {f[0]}' + ('' if like(v[1], f[1]) else '\n      ' + differ(v[1], f[1], names)[:600]), flush=True)
            break
    for s in sides: s.rc.cmd('tick rate 20')
    print(f'{rounds} rounds, {tried} items, {offers} with offers, in {time.time() - began:.0f} s: {bad} rounds differ')


if __name__ == '__main__':
    main()
