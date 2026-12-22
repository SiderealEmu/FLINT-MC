#!/usr/bin/env python3
"""Does the same world seed give the same loot on two servers? Rolls every loot table a few
times in a row on both (each table draws from its own random sequence) and compares the items:
blocks as mined with a Fortune III pickaxe, mobs as killed, the rest as chest loot; then the
trades of every kind of villager (which zombies turn, as those keep their offers). Before, the numbers `/random` gives from sequences and the messages of `/random reset`.
Both worlds need the same seed (`level-seed`); no player needs to be online.
usage: loot_sequences.py <RCON port A> <RCON port B> <password> <vanilla loot_table folder> [rolls=6] [only=part of a name]"""
import os, re, sys, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vanilla_run import Rcon

a, b, pw, folder = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4]
rolls = int(sys.argv[5]) if len(sys.argv) > 5 else 6
only = sys.argv[6] if len(sys.argv) > 6 else ''
tables = sorted(os.path.relpath(os.path.join(d, f), folder)[:-5].replace(os.sep, '/') for d, _, fs in os.walk(folder) for f in fs if f.endswith('.json'))
tables = [t for t in tables if only in t]
AT = '0 100 0'


class Con(Rcon):
    """Reads answers that come in several packets (a full one is 4096 bytes)."""

    def _read(self, n):
        self.n = n
        return super()._read(n)

    def cmd(self, text, kind=2):
        out = super().cmd(text, kind)
        while self.n >= 4096 + 10:
            out += self._read(int.from_bytes(self._read(4), 'little'))[8:-2].decode(errors='replace')
        return out


def play(port, out):
    con = Con(port, pw)
    con.cmd('forceload add 0 0')
    con.cmd('setblock %s chest' % AT)
    out.append(('reset', con.cmd('random reset * 7') and con.cmd('random reset *')))
    for salt in ('', ' 5', ' 5 false', ' 5 false false'):
        out.append(('reset one' + salt, con.cmd('random reset t:dice' + salt)))
        for r in ('1..6', '-100..100', '0..1000000', '3..4'):
            out.append(('random %s%s' % (r, salt), [con.cmd('random value %s t:dice' % r) for _ in range(8)]))
    for r in ('5..5', '0..2147483647', '0..2147483646', '..5', '1..2'):
        out.append(('range ' + r, con.cmd('random value %s t:range' % r)))
    for t in tables:
        kind, name = t.split('/', 1)
        source = 'loot minecraft:' + t
        if kind == 'blocks':
            con.cmd('setblock 4 100 4 ' + name)
            source = 'mine 4 100 4 diamond_pickaxe[enchantments={fortune:3}]'
        elif kind == 'entities':
            con.cmd('summon %s 8 100 8 {NoAI:1b,NoGravity:1b,Tags:["t"]}' % name.split('/')[0])
            source = 'kill @e[tag=t,limit=1]'
        got = []
        for _ in range(rolls):
            said = con.cmd('loot replace block %s container.0 27 %s' % (AT, source))
            got.append(said + ' ' + con.cmd('data get block %s Items' % AT).split('block data: ', 1)[-1])
        out.append((t, got))
        if kind == 'blocks':
            con.cmd('setblock 4 100 4 air')
        elif kind == 'entities':
            con.cmd('tp @e[tag=t] 8 -500 8')
            con.cmd('kill @e[tag=t]')
    if only in 'trades':
        trades(con, out)
    out.append(('sequences', con.cmd('random reset *')))


def trades(con, out):
    for c in ('difficulty hard', 'kill @e[type=!player]', 'summon zombie 0 205 0 {NoAI:1b,NoGravity:1b,Invulnerable:1b,PersistenceRequired:1b,Tags:["turner"]}'):
        con.cmd(c)
    while 'data' not in con.cmd('data get entity @e[tag=turner,limit=1] Health'):
        time.sleep(0.2)
    for prof in 'armorer butcher cartographer cleric farmer fisherman fletcher leatherworker librarian mason shepherd toolsmith weaponsmith'.split():
        for level in range(1, 6):
            for ty in ('plains', 'swamp'):
                con.cmd('summon villager 0 200 0 {NoAI:1b,NoGravity:1b,Tags:["tr"],VillagerData:{profession:"minecraft:%s",type:"minecraft:%s",level:%d}}' % (prof, ty, level))
                con.cmd('damage @e[tag=tr,limit=1] 1000 minecraft:mob_attack by @e[tag=turner,limit=1]')
                out.append(('trades %s %d %s' % (prof, level, ty), con.cmd('data get entity @e[type=zombie_villager,limit=1] Offers')))
                con.cmd('kill @e[type=zombie_villager]')
                con.cmd('kill @e[type=item]')


def same(x, y):
    """Vanilla lists an item's enchantments in no fixed order, and a block with nothing to
    hold it up may be gone by the time it is mined."""
    if isinstance(x, list):
        return all(same(i, j) for i, j in zip(x, y))
    if any(gone in i for gone in ('Block Air has no', 'Block Water has no') for i in (x, y)):
        return True
    order = lambda t: re.sub(r'enchantments": \{([^{}]*)\}', lambda m: 'enchantments": ' + str(sorted(m[1].split(', '))), t)
    return order(x) == order(y)


la, lb = [], []
ts = [threading.Thread(target=play, args=x) for x in ((a, la), (b, lb))]
[t.start() for t in ts]; [t.join() for t in ts]
bad = 0
for (n, x), (_, y) in zip(la, lb):
    if not same(x, y):
        bad += 1
        if bad <= 40:
            i = next((i for i in range(len(x)) if not same(x[i], y[i])), 0) if isinstance(x, list) else None
            print('DIFF %s%s\n  A %s\n  B %s' % (n, '' if i is None else ' (time %d)' % (i + 1), (x if i is None else x[i])[:600], (y if i is None else y[i])[:600]))
print('%d of %d the same' % (len(la) - bad, len(la)))
sys.exit(bad > 0 or len(la) != len(lb))
