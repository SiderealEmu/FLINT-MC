#!/usr/bin/env python3
"""Statistics and advancements after the same actions on vanilla and on Flint.

  stats_diff.py VANILLA_WORLD FLINT_WORLD COMMAND...

Runs one of the random tests (use_fuzz.py, hear_fuzz.py, hold_fuzz.py, player_fuzz.py ... with AGAIN=0, so
that both servers see the same number of actions) and compares what each player's statistics grew by, and which
criteria of advancements they met. Both worlds are asked only when the players have left, as servers write the
files then. FRESH=1 first deletes the players' statistics and advancements of both worlds (test worlds!), so
that everything can be met anew. Numbers that differ by less than NEAR (0.03, a share of the larger) count as dice.
"""
import glob
import json
import os
import subprocess
import sys
import time

NEAR = float(os.environ.get('NEAR', 0.03))


def read(world):
    stats, met = {}, {}
    for f in glob.glob(f'{world}/players/stats/*.json'):
        with open(f) as t: d = json.load(t).get('stats', {})
        stats[os.path.basename(f)[:-5]] = {(kind, k): n for kind, all_ in d.items() for k, n in all_.items()}
    for f in glob.glob(f'{world}/players/advancements/*.json'):
        with open(f) as t: d = json.load(t)
        # Of an advancement that is done nobody writes down which other way there would have been.
        met[os.path.basename(f)[:-5]] = {(a, 'done' if v.get('done') else c)
                                         for a, v in d.items() if isinstance(v, dict) for c in v.get('criteria', {})}
    return stats, met


def main():
    worlds = sys.argv[1:3]
    if os.environ.get('FRESH'):
        for w in worlds:
            for f in glob.glob(f'{w}/players/stats/*.json') + glob.glob(f'{w}/players/advancements/*.json'): os.remove(f)
    before = [read(w) for w in worlds]
    subprocess.run(sys.argv[3:], check=False)
    time.sleep(3)
    after = [read(w) for w in worlds]
    names = {}
    for w in worlds:
        for f in (f'{w}/../usercache.json',):
            if os.path.exists(f):
                with open(f) as t: names.update({e['uuid']: e['name'] for e in json.load(t)})
    total, met, has = [{}, {}], [set(), set()], [set(), set()]
    who = {}
    for i in (0, 1):
        for p, s in after[i][0].items():
            old = before[i][0].get(p, {})
            for k, n in s.items():
                if n == old.get(k, 0): continue
                total[i][k] = total[i].get(k, 0) + n - old.get(k, 0)
                who.setdefault(k, [{}, {}])[i][names.get(p, p)] = n - old.get(k, 0)
        for p, s in after[i][1].items():
            met[i] |= {(names.get(p, p), *c) for c in s - before[i][1].get(p, set())}
            has[i] |= {(names.get(p, p), *c) for c in s}
    same = 0
    for k in sorted(set(total[0]) | set(total[1])):
        a, b = (t.get(k, 0) for t in total)
        if abs(a - b) <= NEAR * max(abs(a), abs(b)):
            same += 1
            continue
        most = sorted(set(who[k][0]) | set(who[k][1]), key=lambda n: -abs(who[k][0].get(n, 0) - who[k][1].get(n, 0)))[:3]
        print(f'{k[0].removeprefix("minecraft:")} {k[1].removeprefix("minecraft:")}: vanilla {a}, flint {b}   ' + ', '.join(f'{n} {who[k][0].get(n, 0)}/{who[k][1].get(n, 0)}' for n in most))
    for i, name in enumerate(('vanilla', 'flint')):
        for n, a, c in sorted(met[i] - has[1 - i]): print(f'criterion met only on {name}: {n} {a} {c}')
    print(f'{same} statistics alike, {len(met[0] & met[1])} criteria met on both')


if __name__ == '__main__':
    main()
