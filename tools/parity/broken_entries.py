#!/usr/bin/env python3
"""Broken registry files (biomes, enchantments, features, dialogs...): does Flint refuse a start for the ones vanilla does?

    broken_entries.py make <server.jar> <pack.zip> [-n files per registry] [-s seed] [-k kinds] [-r registry,...]
    broken_entries.py compare <pack.zip> <vanilla log> <flint log> [-v]
    broken_entries.py learn <vanilla log>... <needs.json>

`make` writes a data pack of vanilla's own files, each under a name of its own (`t:...`) and with one
thing changed in it. Kinds: `v` an id nobody has, `t` a tag nobody has, `x` a value of another type,
`d` a field left out, `n` a number out of the way (default `vtxdn`; vanilla looks for tags only when no
ids are missing, so `v` and `t` go into packs of their own to see all of both), `k` another kind of the same thing
in one's place (`"type"` and the like), also such as none of vanilla's files has: what does that one need? (With
`-R <reports/registries.json>` of vanilla's data generator.) `K` is the same with everything the other kind needs put
in: `learn` writes down what that is from what vanilla said about packs of kind `k`, `-N <needs.json>` hands it
over, and the values are such as vanilla's files have under that name anywhere.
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


KINDS = {}
"""Every id that is a kind of something: with all the others of its registry."""


def read_kinds(path):
    for reg, of in json.load(open(path)).items():
        ids = sorted(of['entries'])
        if len(ids) < 400 and not re.search('block$|item$|entity_type|sound|potion|effect|attribute$|stat|particle', reg):
            for i in ids:
                # (Nothing can be said about this one, so it is there but once, and vanilla has it.)
                KINDS.setdefault(i, []).append([k for k in ids if k not in (i, 'minecraft:crafting_special_repairitem')])


NEEDS = {}
"""What a kind of something cannot do without (`learn`)."""
VALUES = {}
"""All that stands under a name in vanilla's files."""
IS_KIND = re.compile('type$|^function$|^condition$|^trigger$')


def learn(a):
    for log in a.logs:
        for m in re.finditer(r'No key (\S+) in MapLike\[(?=\{)', open(log, errors='replace').read()):
            try:
                of, _ = json.JSONDecoder().raw_decode(m.string, m.end())
            except ValueError:
                continue
            for k, v in of.items():
                if IS_KIND.search(k) and isinstance(v, str):
                    NEEDS.setdefault(v, set()).add(m[1])
    json.dump({k: sorted(v) for k, v in sorted(NEEDS.items())}, open(a.needs, 'w'), indent=1)
    print(len(NEEDS), 'kinds')


def read_values(jar):
    for n in jar.namelist():
        if n.startswith('data/minecraft/') and n.endswith('.json'):
            for path, x in leaves(json.loads(jar.read(n))):
                if isinstance(path[-1], str):
                    of = VALUES.setdefault(path[-1], {})
                    if len(of) < 300:
                        of[json.dumps(x)] = x


def filled(rng, v, path):
    """`v` with what the kind that `path` names needs."""
    v = copy.deepcopy(v)
    at = v
    for k in path[:-1]:
        at = at[k]
    for k in NEEDS.get(at[path[-1]], []):
        if k not in at:
            some = list(VALUES.get(k, {}).values()) or [1, 0.5, 7, 'minecraft:stone', '#minecraft:planks', True, [], {}, [1, 2]]
            at[k] = rng.choice(some)
    return v


def mutate(rng, v, kind, name):
    """`v` with one thing wrong, and what was done."""
    all_ = list(leaves(v))
    rng.shuffle(all_)
    for path, x in all_:
        last = path[-1]
        if kind in 'kK':
            of = isinstance(x, str) and IS_KIND.search(str(last)) and KINDS.get(x if ':' in x else 'minecraft:' + x)
            others = of and rng.choice(of)
            if not others:
                continue
            new = rng.choice(others)
        elif kind in 'vt':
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
        v = change(v, path, new)
        return filled(rng, v, path) if kind == 'K' else v, ('.'.join(map(str, path)), x if not isinstance(x, (dict, list)) else '...', new)
    return None, None


def make(a):
    rng = random.Random(a.seed)
    if a.reports:
        read_kinds(a.reports)
    if a.needs:
        NEEDS.update(json.load(open(a.needs)))
        read_values(zipfile.ZipFile(a.jar))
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
                # (Some kinds have nothing in them, and vanilla takes one of those only once: "Adding duplicate value".)
                key = v and ((reg, what[2]) if kind in 'kK' and '.' not in what[0].lstrip('0123456789.') else (src, what[0], str(what[2])[:4]))
                if v is None or key in seen:
                    continue
                seen.add(key)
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
m.add_argument('-R', '--reports')
m.add_argument('-N', '--needs')
m.add_argument('-f', '--format', type=int, default=129)
c = sub.add_parser('compare')
c.add_argument('pack')
c.add_argument('vanilla')
c.add_argument('flint')
c.add_argument('-v', action='store_true')
l = sub.add_parser('learn')
l.add_argument('logs', nargs='+')
l.add_argument('needs')
a = p.parse_args()
{'make': make, 'compare': compare, 'learn': learn}[a.do](a)
