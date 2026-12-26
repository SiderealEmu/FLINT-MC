#!/usr/bin/env python3
"""Broken registry files (biomes, enchantments, features, dialogs...): does Flint refuse a start for the ones vanilla does?

    broken_entries.py make <server.jar> <pack.zip> [-n files per registry] [-s seed] [-k kinds] [-r registry,...]
    broken_entries.py compare <pack.zip> <vanilla log> <flint log> [-v]

`make` writes a data pack of vanilla's own files, each under a name of its own (`t:...`) and with one
thing changed in it. Kinds: `v` an id nobody has, `t` a tag nobody has, `x` a value of another type,
`d` a field left out, `n` a number out of the way (default `vtxdn`; vanilla looks for tags only when no
ids are missing, so `v` and `t` go into packs of their own to see all of both).
Start each server on a new world with the pack; both end at once and say in their logs what is wrong.
`compare` then lists the files that only one of the two refused. Or give many such packs to load_packs.py, which
compares every message too, also of what /reload reads (`-r recipe,loot_table,...`: in packs of their own).
"""
import argparse
import copy
import json
import random
import re
import zipfile

RELOADED = {'recipe', 'advancement', 'loot_table', 'predicate', 'item_modifier', 'tags', 'datapacks', 'structure', 'function', 'slot_source'}
# (Vanilla looks through the whole world generation for these; one of each is enough to end a start.)


def leaves(v, path=()):
    """Every value in there: its path and itself."""
    if path:
        yield path, v
    if isinstance(v, dict):
        for k, x in v.items():
            yield from leaves(x, path + (k,))
    elif isinstance(v, list):
        for i, x in enumerate(v):
            yield from leaves(x, path + (i,))


def change(v, path, new):
    v = copy.deepcopy(v)
    at = v
    for k in path[:-1]:
        at = at[k]
    if new is None:
        del at[path[-1]]
    else:
        at[path[-1]] = new
    return v


def mutate(rng, v, kind, name):
    """`v` with one thing wrong, and what was done."""
    all_ = list(leaves(v))
    rng.shuffle(all_)
    for path, x in all_:
        last = path[-1]
        if kind in 'vt':
            if not isinstance(x, str) or not re.fullmatch(r'#?([a-z0-9_.-]+:)?[a-z0-9_./-]+', x):
                continue
            new = ('#' if kind == 't' else '') + 'nope:' + name
        elif kind == 'd':
            if not isinstance(last, str):
                continue
            new = None
        elif kind == 'x':
            new = rng.choice([y for y in ('Bad Id', 7, 0.5, True, [], {}, [{}], {'a': 1}) if type(y) is not type(x)])
        else:
            if isinstance(x, bool) or not isinstance(x, (int, float)):
                continue
            new = rng.choice([-1, 0, x + 0.5, 1000000, -1e9, 99999999999])
        return change(v, path, new), ('.'.join(map(str, path)), x if not isinstance(x, (dict, list)) else '...', new)
    return None, None


def make(a):
    rng = random.Random(a.seed)
    jar = zipfile.ZipFile(a.jar)
    by = {}
    for n in sorted(jar.namelist()):
        m = re.fullmatch(r'data/minecraft/((?:worldgen/)?[a-z_]+)/(.+)\.json', n)
        if m and (m[1] not in RELOADED or a.registries):
            by.setdefault(m[1], []).append(n)
    if a.registries:
        by = {k: v for k, v in by.items() if k in a.registries.split(',')}
    done = {}
    with zipfile.ZipFile(a.pack, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('pack.mcmeta', json.dumps({'pack': {'min_format': a.format, 'max_format': a.format, 'description': 'x'}}))
        for reg, names in by.items():
            seen = set()
            for i in range(a.n * 3):
                if len(seen) >= a.n:
                    break
                src = rng.choice(names)
                kind = rng.choice(a.kinds)
                name = f"{reg.replace('/', '_')}_{i}"
                v, what = mutate(rng, json.loads(jar.read(src)), kind, name)
                if v is None or (src, what[0], str(what[2])[:4]) in seen:
                    continue
                seen.add((src, what[0], str(what[2])[:4]))
                z.writestr(f'data/t/{reg}/{name}.json', json.dumps(v))
                done[f'{reg} t:{name}'] = f"{src.split('/', 2)[2][:-5]}: {what[0]} {json.dumps(what[1])} -> {json.dumps(what[2])}"
        z.writestr('made.json', json.dumps(done))
    print(len(done), 'files')


def refused(log, done):
    """The files the report names: by themselves, or by a name only they have."""
    out, reg = {}, None
    for line in open(log, errors='replace'):
        m = re.match(r'> Errors in registry minecraft:(\S+):', line)
        if m:
            reg = m[1]
        m = re.match(r'>> Errors in element (\S+?):?( .*)?$', line)
        if m and f'{reg} {m[1]}' in done:
            out.setdefault(f'{reg} {m[1]}', (m[2] or '').strip())
        for n in re.findall(r'nope:([a-z_0-9]+)', line) if 'Unbound' in line else []:
            for key in done:
                if key.endswith(' t:' + n):
                    out.setdefault(key, 'unbound')
    return out


def compare(a):
    done = json.loads(zipfile.ZipFile(a.pack).read('made.json'))
    v, f = refused(a.vanilla, done), refused(a.flint, done)
    print(f'{len(done)} files; refused by vanilla {len(v)}, by Flint {len(f)}')
    for key in done:
        if (key in v) != (key in f):
            print('only vanilla' if key in v else 'ONLY FLINT  ', key, '|', done[key][:150], '|', (f.get(key) or '')[:200])
        elif a.v and key in v:
            print('both', key, done[key][:100], '|', f[key][:120])


p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
sub = p.add_subparsers(dest='do', required=True)
m = sub.add_parser('make')
m.add_argument('jar')
m.add_argument('pack')
m.add_argument('-n', type=int, default=15)
m.add_argument('-s', '--seed', type=int, default=1)
m.add_argument('-k', '--kinds', default='vtxdn')
m.add_argument('-r', '--registries')
m.add_argument('-f', '--format', type=int, default=129)
c = sub.add_parser('compare')
c.add_argument('pack')
c.add_argument('vanilla')
c.add_argument('flint')
c.add_argument('-v', action='store_true')
a = p.parse_args()
(make if a.do == 'make' else compare)(a)
