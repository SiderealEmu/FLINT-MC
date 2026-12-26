#!/usr/bin/env python3
"""Vanilla's features with random changes, each in a dimension of its own: is the land the same on vanilla and on Flint?

usage: land_fuzz.py <work dir> <vanilla server dir> <flint binary> <seed> [dimensions (60)]
  FLINT_SERVER_JAR, JAVA: as for world_packs.py. XMX: vanilla's memory. PER: features in a dimension (3). CHANGES: at most this
  many changes to a feature (4). KEEP=1 compares again what the last run left. ONLY=d3,d7: just these dimensions (of the same
  pack), VV=1: with a second vanilla server in Flint's place.

The changes are such as a data pack could have: other numbers, blocks and parts taken from other features. What vanilla refuses
(LoadPacks.java tells) is left out before. Then both servers make 4 by 4 chunks of each dimension: normal land with one biome,
which has only these features. For each dimension that differs a third run, of vanilla again, tells how much of it comes from the
order in which chunks are decorated, which is another each time.
"""
import collections, copy, glob, json, os, random, re, subprocess, sys, threading, time, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import world_packs as W

NETHER = 'nether_wastes soul_sand_valley crimson_forest warped_forest basalt_deltas'.split()
END = 'the_end end_highlands end_midlands small_end_islands end_barrens'.split()
short = lambda s: s.split(':', 1)[-1]


def places(v, path=()):
    """All values in there with their paths."""
    if path:
        yield path, v
    for k, x in v.items() if isinstance(v, dict) else enumerate(v) if isinstance(v, list) else ():
        yield from places(x, path + (k,))


def key_of(path):
    """The name a value goes by: values of one name can stand for each other, more often than not."""
    names = [k for k in path if isinstance(k, str)]
    return names[-1] + ('[]' if isinstance(path[-1], int) else '')


def pool_of(files):
    pool = collections.defaultdict(dict)
    for v in files:
        for path, x in places(v):
            pool[key_of(path)].setdefault(json.dumps(x, sort_keys=True), None)
    return {k: [json.loads(s) for s in v] for k, v in pool.items()}


def change(rng, v, pool):
    """One change in `v`: what was done, or nothing if nothing came of it."""
    path, x = rng.choice(list(places(v)))
    at = v
    for k in path[:-1]:
        at = at[k]
    last = path[-1]
    if last in ('type', 'properties', 'Properties'):
        return None
    if isinstance(x, bool):
        new = not x
    elif isinstance(x, int):
        new = rng.choice([x + 1, x - 1, x * 2, x // 2, 0, 1, x + 3])
    elif isinstance(x, float):
        new = rng.choice([round(x * rng.uniform(0, 2), 3), 0.0, 1.0, -x, 0.5])
    else:
        new = copy.deepcopy(rng.choice(pool[key_of(path)]))
    if new == x:
        return None
    at[last] = new
    if last in ('id', 'Name') and isinstance(at, dict):
        for k in ('properties', 'Properties'):
            at.pop(k, None)
    return f"{'.'.join(map(str, path))} = {json.dumps(new)[:160]}"


def make(rng, jar, n, per, most):
    """The features: name: (dimension type, biome, step, placed feature, feature, what is changed)."""
    read = lambda n: json.loads(jar.read(f'data/minecraft/worldgen/{n}.json'))
    names = lambda reg: sorted(m[1] for m in (re.fullmatch(rf'data/minecraft/worldgen/{reg}/(.+)\.json', x) for x in jar.namelist()) if m)
    features, placed = ({n: read(f'{reg}/{n}') for n in names(reg)} for reg in ('feature', 'placed_feature'))
    where = collections.defaultdict(list)
    for b in names('biome'):
        for step, l in enumerate(read(f'biome/{b}').get('features', [])):
            for f in l if isinstance(l, list) else []:
                if isinstance(f, str) and f[0] != '#':
                    where[short(f)].append((b, step))
    by_type = collections.defaultdict(list)
    for p, v in placed.items():
        f = features[short(v['feature'])] if isinstance(v['feature'], str) else v['feature']
        by_type[f['type']].append(p)
    # (Features only others name have a kind too: with the places of one of the same kind, or of trees.)
    lone = collections.defaultdict(list)
    for f, v in features.items():
        lone[v['type']].append(f)
    pool, spots = pool_of(features.values()), pool_of(v['placement'] and {'placement': v['placement']} for v in placed.values())
    out = {}
    for i in range(n * per * 3):
        kind = rng.choices(sorted(lone), [len(lone[k]) ** 0.5 for k in sorted(lone)])[0]
        f = rng.choice(lone[kind])
        p = rng.choice(by_type.get(kind) or by_type['minecraft:tree'])
        biome, step = rng.choice(where.get(p) or [('plains', 9)])
        feature, place, told = copy.deepcopy(features[f]), copy.deepcopy(placed[p]['placement']), []
        for _ in range(rng.randint(1, most)):
            told.append(change(rng, feature, pool))
        box = {'placement': place}
        for q in place:
            if short(q['type']) == 'rarity_filter':
                q['chance'] = min(q['chance'], 2)
        if place and rng.random() < 0.3:
            told.append(change(rng, box, spots))
        told = [t for t in told if t]
        if told:
            out[f'f{i}'] = (biome, step, {'feature': f't:f{i}', 'placement': box['placement']}, feature, [f'{f} at {p}', *told])
    return out


def write(path, files):
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('pack.mcmeta', json.dumps({'pack': {'min_format': [48, 0], 'max_format': [1000, 0], 'supported_formats': [48, 1000], 'pack_format': 48, 'description': 'x'}}))
        for name, v in files.items():
            z.writestr(f'data/t/{name}.json', json.dumps(v))


def entries(made):
    out = {}
    for name, (_, _, place, feature, _) in made.items():
        out[f'worldgen/feature/{name}'] = feature
        out[f'worldgen/placed_feature/{name}'] = place
    return out


def taken(made, work, vdir):
    """Those vanilla takes."""
    inner = W.inner_jar(vdir)
    path = ':'.join([os.path.abspath(inner), *glob.glob(os.path.abspath(vdir) + '/libraries/**/*.jar', recursive=True)])
    java = os.path.dirname(W.JAVA)
    classes, run, pack = f'{work}/classes', f'{work}/run', f'{work}/tried.zip'
    os.makedirs(classes, exist_ok=True)
    os.makedirs(run, exist_ok=True)
    subprocess.run([os.path.join(java, 'javac') if java else 'javac', '-cp', path, '-d', classes, f'{HERE}/LoadPacks.java'], check=True)
    for _ in range(8):
        write(pack, entries(made))
        log = subprocess.run([W.JAVA, '-Xmx1500M', '-cp', f'{path}:{classes}', 'LoadPacks', run, pack], cwd=run, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode('utf8', 'replace')
        open(f'{work}/tried.txt', 'w').write(log)
        bad = {m for m in re.findall(r'\bt:(f\d+)', '\n'.join(l for l in log.split('\n') if l.startswith('>') or 'Unbound' in l))}
        # (A name of another registry than the one it is looked for in now.)
        gone = {n for l in re.findall(r'Unbound \w+ in registry [^:]*:[^:]*:[^:]*: \[(.*?)\]', log) for n in l.split(', ')}
        bad |= {k for k, m in made.items() if any(f'"{n}"' in t for n in gone for t in m[4][1:])}
        if not bad:
            if '==== taken' not in log:
                raise SystemExit('vanilla does not take the pack: ' + log[-1500:])
            return made
        made = {k: v for k, v in made.items() if k not in bad}
    raise SystemExit('there is always one more that vanilla refuses')


def dimensions(rng, made, jar, n, per):
    """The files of the dimensions, and what is in each."""
    kind = lambda biome: 'nether' if biome in NETHER else 'end' if biome in END else 'overworld'
    left, files, told = collections.defaultdict(list), {}, {}
    for name, m in made.items():
        left[kind(m[0])].append(name)
    while len(told) < n and any(left.values()):
        k = max(left, key=lambda k: len(left[k]))
        mine, left[k] = left[k][:per], left[k][per:]
        d = f'd{len(told)}'
        biome = json.loads(jar.read(f'data/minecraft/worldgen/biome/{made[mine[0]][0]}.json'))
        steps = [[] for _ in range(11)]
        for f in mine:
            steps[made[f][1]].append(f't:{f}')
        biome['features'] = steps
        files[f'worldgen/biome/{d}'] = biome
        files.update(entries({f: made[f] for f in mine}))
        ty = {'nether': 'minecraft:the_nether', 'end': 'minecraft:the_end'}.get(k, 'minecraft:overworld')
        files[f'dimension/{d}'] = {'type': ty, 'generator': {'type': 'minecraft:noise', 'settings': f'minecraft:{k}', 'biome_source': {'type': 'minecraft:fixed', 'biome': f't:{d}'}}}
        told[d] = [' | '.join(made[f][4]) for f in mine]
    return files, told


def kept(e):
    """A block entity without what is only there once it was loaded."""
    return json.dumps({k: v for k, v in e.items() if k not in ('components', 'keepPacked') and v != []}, sort_keys=True, default=str)


def differ(a, b, dims):
    """How many blocks and block entities of each dimension differ, and which."""
    out = {}
    for d in dims:
        ca, cb, pairs, n, missing = {}, {}, collections.Counter(), 0, 0
        for cx in range(W.SIZE):
            for cz in range(W.SIZE):
                x, y = (W.chunk(W.region_dir(w, f't:{d}'), cx, cz, c) for w, c in ((a, ca), (b, cb)))
                if not all(c and 'full' in str(c.get('Status', c.get('status'))) for c in (x, y)):
                    missing += 1
                    continue
                sx, sy = ({s['Y']: s for s in c.get('sections', [])} for c in (x, y))
                for h in sorted(set(sx) | set(sy)):
                    px, py = (W.paletted(s[h]['block_states'], 4096, 4) if h in s and 'block_states' in s[h] else W.np.full(4096, W.gid('air'), dtype=W.np.int32) for s in (sx, sy))
                    diff = px != py
                    n += int(diff.sum())
                    pairs.update(zip(px[diff].tolist(), py[diff].tolist()))
                bx, by = ({(e['x'], e['y'], e['z']): kept(e) for e in c.get('block_entities', [])} for c in (x, y))
                for at in set(bx) | set(by):
                    if bx.get(at) != by.get(at) and at in bx and at in by:
                        n += 1
                        pairs[(W.gid('block entity ' + bx[at][:300]), W.gid(by[at][:300]))] += 1
        out[d] = (n, missing, pairs)
    return out


def main():
    if len(sys.argv) < 5:
        raise SystemExit(__doc__)
    work, vdir, flint, seed = sys.argv[1:5]
    n, per, most = int(sys.argv[5]) if len(sys.argv) > 5 else 60, int(os.environ.get('PER', 3)), int(os.environ.get('CHANGES', 4))
    os.makedirs(work, exist_ok=True)
    work = os.path.abspath(work)
    W.SIZE = 4
    pack = f'{work}/s{seed}.zip'
    if not os.path.exists(pack) or not os.path.exists(pack + '.json'):
        rng, jar = random.Random(int(seed)), zipfile.ZipFile(W.inner_jar(vdir))
        made = make(rng, jar, n, per, most)
        fit = taken(made, work, vdir)
        files, told = dimensions(rng, fit, jar, n, per)
        write(pack, files)
        json.dump(told, open(pack + '.json', 'w'))
        print(f'{len(made)} features made, vanilla takes {len(fit)}; {len(told)} dimensions', flush=True)
    told = json.load(open(pack + '.json'))
    dims = [d for d in told if not os.environ.get('ONLY') or d in os.environ['ONLY'].split(',')]

    def run(who):
        """`who`: (name, side, dimensions) of servers that run at once."""
        def one(i, name, side, dims, backwards=False):
            W.CASES[name] = ('minecraft:normal', pack, [(f't:{d}', 0, 0) for d in dims])
            t = time.time()
            wrong = W.serve(side, f'{work}/{name}', name, vdir, os.path.abspath(flint), 26180 + 2 * i, backwards)
            print(f'{name}: {time.time() - t:.0f} s' + (f', {wrong}' if wrong else ''), flush=True)
        ts = [threading.Thread(target=one, args=(i, *w)) for i, w in enumerate(who)]
        [t.start() for t in ts]
        [t.join() for t in ts]
    if not os.environ.get('KEEP'):
        run([('v', 'v', dims), ('f', 'v' if os.environ.get('VV') else 'f', dims)])
    got = differ(f'{work}/v', f'{work}/f', dims)
    bad = [d for d in dims if got[d][0] or got[d][1]]
    if bad and not os.environ.get('KEEP') and not os.environ.get('VV'):
        run([('v2', 'v', bad, True)])
    again = differ(f'{work}/v', f'{work}/v2', bad) if os.path.isdir(f'{work}/v2') else {}
    # (Features that build on each other come out differently in another order, by as much as this or more.)
    order = [d for d in bad if not got[d][1] and d in again and got[d][0] <= 3 * again[d][0]]
    bad = [d for d in bad if d not in order]
    print(f'{len(dims)} dimensions, {len(bad)} differ; {len(order)} only by the order of the chunks: ' + ' '.join(f'{d}:{got[d][0]}/{again[d][0]}' for d in order))
    for d in sorted(bad, key=lambda d: -got[d][0]):
        n, missing, pairs = got[d]
        print(f"## {d}: {n} blocks differ (vanilla twice: {again[d][0] if d in again else '?'})" + (f', {missing} chunks not there' if missing else ''))
        for t in told[d]:
            print('  ', t[:700])
        for (a, b), k in pairs.most_common(5):
            print(f'    {k:6d} {W.LIST[a][:200]} | {W.LIST[b][:200]}')


if __name__ == '__main__':
    main()
