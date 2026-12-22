#!/usr/bin/env python3
"""Do villagers offer the same trades on two servers? Summons villagers of every biome type
at every level of the professions named, lets a zombie turn them (it keeps their offers, which
a villager nobody has traded with does not have yet), reads the offers and compares what can
come up, how often, and the price ranges. For worlds made with or without `trade_rebalance`.
usage: trades.py <RCON port A> <RCON port B> <password> <professions, comma> <villagers of each kind>"""
import collections, os, re, sys, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vanilla_run import Rcon

TYPES = ['desert', 'jungle', 'plains', 'savanna', 'snow', 'swamp', 'taiga']


def snbt(s):
    tok = re.compile(r'\s*("(?:[^"\\]|\\.)*"|\'(?:[^\'\\]|\\.)*\'|[{}\[\],:;]|[^\s{}\[\],:;"\']+)').findall(s)
    pos = 0

    def val():
        nonlocal pos
        t = tok[pos]; pos += 1
        if t == '{':
            out = {}
            while tok[pos] != '}':
                k = tok[pos].strip('"\''); pos += 2
                out[k] = val()
                if tok[pos] == ',': pos += 1
            pos += 1
            return out
        if t == '[':
            out = []
            if tok[pos + 1:pos + 2] == [';']: pos += 2
            while tok[pos] != ']':
                out.append(val())
                if tok[pos] == ',': pos += 1
            pos += 1
            return out
        if t[0] in '"\'': return t[1:-1]
        return t
    return val()


def num(s):
    return float(re.sub('[a-zA-Z]+$', '', s))


def offers(con, prof, ty, level, n):
    """Counts of each kind of offer, and the prices seen for it."""
    seen, price = collections.Counter(), collections.defaultdict(list)
    for _ in range(n):
        con.cmd('summon villager 0 200 0 {NoAI:1b,NoGravity:1b,Tags:["tr"],VillagerData:{profession:"minecraft:%s",type:"minecraft:%s",level:%d}}' % (prof, ty, level))
        con.cmd('damage @e[tag=tr,limit=1] 1000 minecraft:mob_attack by @e[tag=turner,limit=1]')
        r = con.cmd('data get entity @e[type=zombie_villager,limit=1] Offers')
        con.cmd('kill @e[type=zombie_villager]')
        if 'has the following entity data' not in r:
            seen['nothing'] += 1
            continue
        for o in snbt(r.split('entity data: ', 1)[1])['Recipes']:
            sell = o['sell']; comp = sell.get('components', {})
            ench = {**comp.get('minecraft:enchantments', {}), **comp.get('minecraft:stored_enchantments', {})}
            other = sorted(k for k in comp if 'enchantments' not in k)
            kind = (o['buy']['id'], o.get('buyB', {}).get('id'), sell['id'], sell.get('count'), ' '.join(sorted(ench)) if len(ench) < 2 else 'several', tuple(other), o.get('maxUses'), o.get('xp'), o.get('priceMultiplier'), o.get('rewardExp'))
            seen[kind] += 1
            price[(kind, tuple(sorted(ench.items())) if len(ench) < 2 else '')].append((num(o['buy'].get('count', '1')), num(o.get('buyB', {}).get('count', '0'))))
    return seen, price


a, b, pw, profs, n = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4].split(','), int(sys.argv[5])
out = [{}, {}]


def side(i, port):
    con = Rcon(port, pw)
    con.cmd('forceload add 0 0')
    for c in ('gamerule spawn_mobs false', 'difficulty hard', 'gamerule advance_time false', 'time set midnight', 'gamerule mob_drops false'): con.cmd(c)
    time.sleep(1)
    con.cmd('kill @e[type=!player]')
    con.cmd('summon zombie 0 200 4 {NoAI:1b,NoGravity:1b,Tags:["turner"],PersistenceRequired:1b}')
    for p in profs:
        for t in TYPES:
            for l in range(1, 6): out[i][p, t, l] = offers(con, p, t, l, n)


ts = [threading.Thread(target=side, args=x) for x in ((0, a), (1, b))]
[t.start() for t in ts]; [t.join() for t in ts]
bad = kinds = 0
for k in out[0]:
    (sa, pa), (sb, pb) = out[0][k], out[1][k]
    kinds += len(sa)
    for o in sorted(set(sa) | set(sb), key=str):
        x, y = sa[o], sb[o]
        # A kind neither server is short of by chance: five standard deviations.
        if abs(x - y) > 5 * max(1, x + y) ** 0.5 or (min(x, y) == 0 and max(x, y) > 12):
            print(*k, o, 'A', x, 'B', y); bad += 1
rare = [(k, o, out[0][k][0][o], out[1][k][0][o]) for k in out[0] for o in set(out[0][k][0]) ^ set(out[1][k][0])]
for r in rare[:20]: print('only on one side:', *r)
fixed = 0
allp = [collections.defaultdict(list), collections.defaultdict(list)]
for i in (0, 1):
    for k in out[i]:
        for o, l in out[i][k][1].items(): allp[i][(k[0], k[2]) + o].extend(l)
for o in set(allp[0]) & set(allp[1]):
    x, y = allp[0][o], allp[1][o]
    ra, rb = (min(x), max(x)), (min(y), max(y))
    if len(set(x)) == 1 and len(x) > 5 and set(x) != set(y) or (len(x) > 200 and len(y) > 200 and (abs(min(x)[0] - min(y)[0]) > 2 or abs(max(x)[0] - max(y)[0]) > 2)):
        print('price', o, ra, rb); bad += 1
print('%d combinations, %d kinds of offers on A, %d differences, %d seen on one side only' % (len(out[0]), kinds, bad, len(rare)))
