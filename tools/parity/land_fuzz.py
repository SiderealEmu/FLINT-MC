#!/usr/bin/env python3
"""Vanilla's world generation with random changes, each in a dimension of its own: is the land the same on vanilla and on Flint?

usage: land_fuzz.py <work dir> <vanilla server dir> <flint binary> <seed> [dimensions (60)]
  KIND: features (these are placed on normal land with one biome), terrain (noise settings with their density functions, surface
  rules, noises, carvers and heights; no features), functions (the same, but the density functions and surface rules are made up
  from all kinds there are), structures (with their pools and processors, close together), flat (layers of any blocks), animals
  (what new land begins with) or placed (what `/place` puts into land that is there already). PER: features in a dimension (3). CHANGES: at most this many changes to each thing (4).
  FLINT_SERVER_JAR, JAVA: as for world_packs.py. XMX: vanilla's memory. KEEP=1 compares again what the last run left, KEEP=v lets
  Flint make its land again before. ONLY=d3,d7: just these dimensions (of the same pack), VV=1: with a second vanilla server in
  Flint's place. AMONG=mansion: just structures with this in their name.

The changes are such as a data pack could have: other numbers, blocks and parts taken from other features. What vanilla refuses
(LoadPacks.java tells) is left out before. Then both servers make 4 by 4 (features: 6 by 6) chunks of each dimension, with
the villagers and animals that come with them, and `/locate` is asked for structures, biomes and points of interest. For each
dimension that differs a third run, of vanilla again, tells how much of it comes from the order in which chunks are decorated, which
is another each time.
"""
import collections, copy, glob, gzip, io, json, os, random, re, subprocess, sys, threading, time, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import world_packs as W

NETHER = 'nether_wastes soul_sand_valley crimson_forest warped_forest basalt_deltas'.split()
END = 'the_end end_highlands end_midlands small_end_islands end_barrens'.split()
# (What `/place` draws comes from the level's own random, which nothing seeds: loot, and what mobs are like.)
LIVE = os.environ.get('KIND') == 'placed'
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
    if rng.random() < 0.5:
        path, x = rng.choice(list(places(v)))
    else:
        # (Going down step by step comes to what stands far up more often: in there most is deep down in long lists.)
        path, x = (), v
        while isinstance(x, (dict, list)) and x and (not path or rng.random() < 0.85):
            k = rng.choice(list(x) if isinstance(x, dict) else range(len(x)))
            path, x = path + (k,), x[k]
        if not path:
            return None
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


class Made:
    """Something made for a dimension: files by their paths below `data/t/` (`X`: its name), and what was changed."""

    def __init__(self, files, told, **more):
        self.files, self.told, self.__dict__ = files, told, {**more, 'files': files, 'told': told}


class Vanilla:
    """The files of vanilla's world generation."""

    def __init__(self, jar):
        self.jar = jar
        self.all = [m.groups() for m in (re.fullmatch(r'data/minecraft/worldgen/([a-z_]+)/(.+)\.json', x) for x in jar.namelist()) if m]

    def read(self, name):
        return json.loads(self.jar.read(f"data/minecraft/{'' if name.startswith('dimension_type') else 'worldgen/'}{name}.json"))

    def names(self, reg):
        return sorted(n for r, n in self.all if r == reg)

    def files(self, reg):
        return {n: self.read(f'{reg}/{n}') for n in self.names(reg)}


def changes(rng, v, pool, most):
    return [t for t in (change(rng, v, pool) for _ in range(rng.randint(1, most))) if t]


def features(rng, van, n, most):
    """Features, each with places such as vanilla has for this kind."""
    every, placed = van.files('feature'), van.files('placed_feature')
    where = collections.defaultdict(list)
    for b in van.names('biome'):
        for step, l in enumerate(van.read(f'biome/{b}').get('features', [])):
            for f in l if isinstance(l, list) else []:
                if isinstance(f, str) and f[0] != '#':
                    where[short(f)].append((b, step))
    by_type = collections.defaultdict(list)
    for p, v in placed.items():
        f = every[short(v['feature'])] if isinstance(v['feature'], str) else v['feature']
        by_type[f['type']].append(p)
    # (Features only others name have a kind too: with the places of one of the same kind, or of trees.)
    lone = collections.defaultdict(list)
    for f, v in every.items():
        lone[v['type']].append(f)
    pool, spots = pool_of(every.values()), pool_of(v['placement'] and {'placement': v['placement']} for v in placed.values())
    for _ in range(n):
        kind = rng.choices(sorted(lone), [len(lone[k]) ** 0.5 for k in sorted(lone)])[0]
        f = rng.choice(lone[kind])
        p = rng.choice(by_type.get(kind) or by_type['minecraft:tree'])
        biome, step = rng.choice(where.get(p) or [('plains', 9)])
        feature, box = copy.deepcopy(every[f]), {'placement': copy.deepcopy(placed[p]['placement'])}
        told = changes(rng, feature, pool, most)
        for q in box['placement']:
            if short(q['type']) == 'rarity_filter':
                q['chance'] = min(q['chance'], 2)
        if box['placement'] and rng.random() < 0.3:
            told += changes(rng, box, spots, 1)
        if not any(short(q['type']) == 'biome' for q in box['placement'] if isinstance(q, dict)):
            box['placement'].append({'type': 'minecraft:biome'})
        if told:
            yield Made({'worldgen/feature/X': feature, 'worldgen/placed_feature/X': {'feature': 't:X', **box}}, [f'{f} at {p}', *told], biome=biome, step=step)


def opened(rng, v, van, named, share):
    """`v` with some of the names in it replaced by what they stand for."""
    for path, x in list(places(v)):
        if isinstance(x, str) and ':' in x and rng.random() < share:
            for reg, keys in named:
                if short(x) in van[reg] and (keys is None or key_of(path) in keys):
                    at = v
                    for k in path[:-1]:
                        at = at[k]
                    at[path[-1]] = copy.deepcopy(van[reg][short(x)])
                    break
    return v


TYPES = {'nether': 'the_nether', 'end': 'the_end', 'caves': 'overworld_caves'}


def heights(rng, van, kind, s, told):
    """Now and then the dimension has a height of its own, and its noise another one: file of the dimension type."""
    if rng.random() < 0.65:
        return {}
    ty = van.read(f"dimension_type/{TYPES.get(kind, 'overworld')}")
    ty['min_y'], ty['height'] = 16 * rng.randint(-10, 4), 16 * rng.choice([1, 2, 5, 8, 12, 16, 20, 24, 33])
    ty['logical_height'] = rng.randint(0, ty['height'])
    ty['has_skylight'] = rng.random() < 0.7
    if rng.random() < 0.7:
        s['noise'].update(min_y=16 * rng.randint(-10, 6), height=16 * rng.choice([0, 1, 3, 8, 10, 16, 21, 24, 32]))
    told.append(f"{ty['min_y']}+{ty['height']} high, noise {s['noise']}")
    return {'dimension_type/X': ty}


def terrain(rng, van, n, most):
    """Noise settings: their functions, surface rules and carvers."""
    all_ = {reg: van.files(reg) for reg in ('density_function', 'material_rule', 'material_condition', 'noise_settings', 'carver')}
    pool = pool_of(v for reg in all_.values() for v in reg.values())
    pool['noise'] += [f't:X{i}' for i in range(2)] * 8
    named = [('material_rule', {'material_rule', 'then_run', 'sequence[]', 'rule'}), ('material_condition', {'if_true', 'invert', 'condition'}), ('density_function', None)]
    kinds = [k for k in all_['noise_settings'] if k not in ('large_biomes', 'amplified')]
    for _ in range(n):
        kind = rng.choice(kinds)
        s, told = copy.deepcopy(all_['noise_settings'][kind]), []
        for k in ('debug_functions', 'spawn_target'):
            s.pop(k, None)
        s['spawn_target'] = []
        for _ in range(rng.randint(1, 4)):
            opened(rng, s, all_, named, 0.5)
        some = {k: s[k] for k in s if k not in ('noise', 'spawn_target')}
        told = changes(rng, some, pool, most)
        s.update(some)
        files = {'worldgen/noise_settings/X': s, **heights(rng, van, kind, s, told)}
        for i in range(2):
            files[f'worldgen/noise/X{i}'] = {'base_octave': rng.randint(-10, 0), 'base_amplitude': rng.choice([0.5, 1.0, 1.7]), 'octave_count': rng.randint(1, 6)}
        carvers = []
        for i in range(rng.randint(0, 2)):
            c = rng.choice(sorted(all_['carver']))
            carver = copy.deepcopy(all_['carver'][c])
            more = changes(rng, carver, pool, most)
            carver['probability'] = max(carver.get('probability', 0.0), 0.15)
            files[f'worldgen/carver/X{i}'] = carver
            carvers.append(f't:X{i}')
            told.append(f"{c}: {' | '.join(more)}")
        yield Made(files, [kind, *told], settings=kind, carvers=carvers)


class Grower:
    """Makes up density functions and surface rules."""

    def __init__(self, rng, van, low, high):
        self.rng, self.low, self.high = rng, low, max(high, low + 40)
        self.functions = van.names('density_function')
        self.noises = van.names('noise')
        self.costly = 0

    def noise(self):
        return self.rng.choice(['t:X0', 't:X1', 'minecraft:' + self.rng.choice(self.noises)])

    def number(self):
        r = self.rng
        return r.choice([0.0, 1.0, -1.0, 0.5, -0.5, 2.0, round(r.uniform(-2, 2), 3), round(r.uniform(-0.2, 0.2), 4), float(r.randint(-40, 40))])

    def leaf(self):
        r = self.rng
        kind = r.choice(['noise'] * 6 + ['gradient'] * 4 + ['name'] * 4 + ['constant'] * 2 + ['old_blended_noise', 'shift', 'shift_a', 'shift_b', 'distance_to_point', 'end_outer_islands', 'blend_alpha', 'blend_offset', 'beardifier'])
        scale = lambda: r.choice([0.25, 0.5, 1.0, 1.5, 2.0, 4.0, 0.0, round(r.uniform(0.01, 8), 2)])
        if kind == 'constant':
            return self.number() if r.random() < 0.7 else {'type': 'constant', 'value': self.number()}
        if kind == 'name':
            return 'minecraft:' + r.choice(self.functions)
        if kind == 'noise':
            more = {f'shift_{a}': r.choice(['minecraft:shift_x', 'minecraft:shift_z', self.number()]) for a in 'xyz' if r.random() < 0.15}
            return {'type': 'noise', 'noise': self.noise(), 'xz_scale': scale(), 'y_scale': scale(), **more}
        if kind == 'gradient':
            axis = r.choice('xyyyz')
            a, b = r.sample(range(self.low, self.high) if axis == 'y' else range(-20, 80), 2)
            more = {'tiling': r.choice(['clamp_to_edge', 'repeat', 'mirrored_repeat'])} if r.random() < 0.6 else {}
            if axis == 'y' and r.random() < 0.2:
                a, b = {'above_bottom': r.randint(0, 40)}, {'below_top': r.randint(0, 40)}
            return {'type': 'gradient', 'axis': axis, 'from_coordinate': a, 'to_coordinate': b, 'from_value': self.number(), 'to_value': self.number(), **more}
        if kind == 'old_blended_noise':
            return {'type': kind, 'xz_scale': r.choice([0.25, 1.0]), 'y_scale': r.choice([0.125, 0.25, 1.0]), 'xz_factor': 80.0, 'y_factor': r.choice([60.0, 160.0]), 'smear_scale_multiplier': r.choice([1.0, 4.0, 8.0])}
        if kind.startswith('shift'):
            return {'type': kind, 'noise': self.noise()}
        if kind == 'distance_to_point':
            return {'type': 'mul', 'left': 0.05, 'right': {'type': kind, 'point': [r.randint(0, 64), r.randint(self.low, self.high), r.randint(0, 64)], 'metric': r.choice(['euclidean', 'euclidean_squared', 'manhattan', 'chebyshev'])}}
        return {'type': kind}

    def spline(self, depth):
        r = self.rng
        at = sorted(round(r.uniform(-1.3, 1.3), 3) for _ in range(r.randint(1, 5)))
        value = lambda: self.spline(depth - 1) if depth > 0 and r.random() < 0.25 else round(r.uniform(-1.5, 1.5), 3)
        return {'coordinate': self.function(depth - 1), 'points': [{'location': l, 'value': value(), 'derivative': r.choice([0.0, 0.0, round(r.uniform(-1, 1), 3)])} for l in at]}

    def function(self, depth):
        r = self.rng
        if depth <= 0 or r.random() < 0.12:
            return self.leaf()
        one = lambda: self.function(depth - 1)
        kind = r.choice('add sub mul div min max add mul abs square cube sqrt half_negative quarter_negative reciprocal negate squeeze log sign blend_density cache '
                        'floor round ceil truncate clamp domain_warp domain_warp find_top_surface interval_select interval_select lerp lerp pow range_choice range_choice slice spline spline spline upscale upscale'.split())
        if kind in ('find_top_surface', 'upscale') and self.costly > 2:
            kind = 'add'
        self.costly += kind in ('find_top_surface', 'upscale')
        v = {'type': kind}
        if kind in ('add', 'sub', 'mul', 'div', 'min', 'max'):
            v.update(left=one(), right=one())
        elif kind in ('floor', 'round', 'ceil', 'truncate'):
            v.update(input=one(), **({'multiple': r.choice([0.25, 0.1, 0.5, one()])} if r.random() < 0.8 else {}))
        elif kind == 'clamp':
            low, high = sorted((self.number(), self.number()))
            v.update(input=one(), min=low, max=high)
        elif kind == 'domain_warp':
            axes = [a for a in 'xyz' if r.random() < 0.5] or ['x']
            v.update(input=one(), **{f'offset_{a}': r.choice([{'type': 'mul', 'left': float(r.randint(2, 30)), 'right': one()}, one(), float(r.randint(-30, 30)) or 1.0]) for a in axes})
        elif kind == 'find_top_surface':
            v.update(density=one(), upper_bound=r.choice([float(self.high), one()]), lower_bound=self.low, cell_height=r.choice([4, 8, 16]))
        elif kind == 'interval_select':
            at = sorted(self.number() for _ in range(r.randint(1, 4)))
            v.update(input=one(), thresholds=at, functions=[one() for _ in range(len(at) + 1)])
        elif kind == 'lerp':
            v.update(alpha=one(), first=one(), second=one())
        elif kind == 'pow':
            v.update(base=one(), exponent=r.choice([2.0, 0.5, -1.0, 3.0, one()]))
        elif kind == 'range_choice':
            low, high = sorted((self.number(), self.number()))
            v.update(input=one(), min_inclusive=low, max_exclusive=high, when_in_range=one(), when_out_of_range=one())
        elif kind == 'slice':
            v.update(axis=r.choice('xyz'), coordinate=r.randint(-30, 100), input=one())
        elif kind == 'spline':
            v.update(spline=self.spline(depth - 1))
        elif kind == 'upscale':
            cell = lambda: {'mode': r.choice(['nearest_neighbor', 'interpolate_linear', 'interpolate_linear', 'interpolate_cosine', 'interpolate_cubic', 'b_spline_cubic']), 'cell_size': r.choice([1, 2, 4, 4, 8, 8, 16, 5, 7])}
            v.update(input=one(), x=cell(), y=cell(), z=cell())
        else:
            v.update(input=one())
        return v

    def height(self):
        r = self.rng
        return r.choice([{'absolute': r.randint(self.low, self.high)}, {'above_bottom': r.randint(0, 80)}, {'below_top': r.randint(0, 200)}])

    def condition(self, depth):
        r = self.rng
        kind = r.choice('biome noise_threshold noise_threshold stone_depth stone_depth stone_depth vertical_gradient water water y_above y_above above_preliminary_surface hole steep temperature'.split() + ['not'] * 4 * (depth > 0))
        v = {'type': kind}
        if kind == 'not':
            v['invert'] = self.condition(depth - 1)
        elif kind == 'biome':
            v['biome_is'] = [f't:X{i}' for i in r.sample(range(3), r.randint(1, 2))]
        elif kind == 'noise_threshold':
            low, high = sorted(round(r.uniform(-0.8, 0.8), 3) for _ in 'ab')
            v.update(noise=self.noise(), min_threshold=low, max_threshold=high, **({'is_3d': r.random() < 0.5} if r.random() < 0.6 else {}))
        elif kind == 'stone_depth':
            v.update(offset=r.randint(-1, 6), add_surface_depth=r.random() < 0.5, secondary_depth_range=r.choice([0, 0, 6, 30]), surface_type=r.choice(['floor', 'floor', 'ceiling']))
        elif kind == 'vertical_gradient':
            a = r.randint(self.low, self.high - 20)
            v.update(random_name=f't:{r.choice("abc")}', true_at_and_below={'absolute': a}, false_at_and_above={'absolute': a + r.randint(1, 20)})
        elif kind == 'water':
            v.update(offset=r.randint(-8, 3), surface_depth_multiplier=r.randint(-3, 3), add_stone_depth=r.random() < 0.5)
        elif kind == 'y_above':
            v.update(anchor=self.height(), surface_depth_multiplier=r.randint(-3, 3), add_stone_depth=r.random() < 0.5)
        return v

    def rule(self, depth):
        r = self.rng
        kind = r.choice(['block'] * 3 + ['bandlands', 'ore_vein'] + ['condition'] * 7 * (depth > 0) + ['sequence'] * 6 * (depth > 0))
        block = lambda: r.choice(['grass_block', 'dirt', 'sand', 'gravel', 'red_sand', 'snow_block', 'powder_snow', 'water', 'lava', 'air', 'ice', 'packed_ice', 'calcite', 'tuff', 'oak_log', 'coarse_dirt', 'netherrack', 'terracotta'])
        if kind == 'block':
            return {'type': kind, 'result_state': 'minecraft:' + block()}
        if kind == 'condition':
            return {'type': kind, 'if_true': self.condition(2), 'then_run': self.rule(depth - 1)}
        if kind == 'sequence':
            return {'type': kind, 'sequence': [self.rule(depth - 1) for _ in range(r.randint(2, 5))]}
        if kind == 'ore_vein':
            return {'type': kind, 'ore_block': 'minecraft:gold_ore', 'raw_ore_block': 'minecraft:raw_gold_block', 'filler_block': 'minecraft:' + block(), 'raw_ore_chance': r.choice([0.02, 0.3, 1.0]),
                    'density': self.function(2), 'richness': self.function(1), 'filler_gap': self.function(1)}
        return {'type': kind}


CLIMATE = 'temperature humidity continentalness erosion depth weirdness'.split()


def biomes(rng, g, router):
    """Some biomes of its own (without features) and how they are spread."""
    count = rng.choice([1, 2, 3, 5])
    names = [f't:X{i}' for i in range(count)]
    kind = rng.choice(['fixed', 'checkerboard', 'multi_noise', 'multi_noise', 'multi_noise'])
    if kind == 'fixed':
        return count, {'type': kind, 'biome': names[-1]}
    if kind == 'checkerboard':
        return count, {'type': kind, 'biomes': names, **({'scale': rng.randint(0, 3)} if rng.random() < 0.8 else {})}
    for k in ('temperature', 'vegetation', 'continents', 'erosion', 'depth', 'ridges'):
        if rng.random() < 0.6:
            router[k] = {'type': 'noise', 'noise': rng.choice(['t:X0', 't:X1', 'minecraft:temperature']), 'xz_scale': rng.choice([1.0, 4.0, 12.0]), 'y_scale': rng.choice([0.0, 0.0, 2.0])}
    end = lambda: rng.choice([0, round(rng.uniform(-1, 1), 3), round(rng.uniform(-1, 1), 3), round(rng.uniform(-2, 2), 2)])

    def point():
        return {**{k: end() if rng.random() < 0.4 else sorted([end(), end()]) for k in CLIMATE}, 'offset': rng.choice([0, 0, 0.1, 0.5])}
    return count, {'type': kind, 'biomes': [{'biome': rng.choice(names), 'parameters': point()} for _ in range(rng.choice([1, 3, 6, 7, 20, 60]))]}


def functions(rng, van, n, most):
    """Noise settings whose density functions, surface rules and biomes are made up."""
    for _ in range(n):
        kind = rng.choice(['overworld', 'overworld', 'nether', 'end', 'caves', 'floating_islands'])
        s = van.read(f'noise_settings/{kind}')
        s.pop('debug_functions', None)
        s['spawn_target'] = []
        told = [kind]
        own = heights(rng, van, kind, s, told)
        low, high = s['noise']['min_y'], s['noise']['min_y'] + s['noise']['height']
        g, router = Grower(rng, van, low, high), s['noise_router']
        if rng.random() < 0.85:
            # The function's value decides how high the land is: so more than its sign can be seen.
            f = {'type': 'mul', 'left': rng.choice([0.25, 0.5, 1.0]), 'right': g.function(rng.randint(1, 4))}
            slope = {'type': 'gradient', 'axis': 'y', 'from_coordinate': low + 8, 'to_coordinate': high - 8, 'from_value': 1.0, 'to_value': -1.0}
            router['final_density'] = {'type': 'add', 'left': {'type': 'clamp', 'input': f, 'min': -1.0, 'max': 1.0}, 'right': slope}
            told.append(f'final_density: {json.dumps(f)}')
        for k in ('chunk_surface_level', 'depth', 'erosion', 'continents', 'ridges'):
            if rng.random() < 0.15:
                router[k] = g.function(2)
                told.append(f'{k}: {json.dumps(router[k])}')
        water = s.get('aquifers')
        for k in water or ():
            if rng.random() < 0.2:
                water[k] = g.function(2)
                told.append(f'aquifers.{k}: {json.dumps(water[k])}')
        if rng.random() < 0.6:
            s['material_rule'] = {'type': 'sequence', 'sequence': [g.rule(3) for _ in range(rng.randint(1, 4))]}
            told.append(f'material_rule: {json.dumps(s["material_rule"])}')
        if rng.random() < 0.2:
            s['legacy_random_source'] = not s['legacy_random_source']
            told.append('legacy_random_source')
        count, source = biomes(rng, g, router)
        told.append(f'biomes: {json.dumps(source)}')
        files = {'worldgen/noise_settings/X': s, **own}
        for i in range(2):
            files[f'worldgen/noise/X{i}'] = {'base_octave': rng.randint(-10, 0), 'base_amplitude': rng.choice([0.5, 1.0, 1.7]), 'octave_count': rng.randint(1, 6)}
        for i in range(max(count, 3)):
            biome = van.read('biome/' + rng.choice(['plains', 'desert', 'badlands', 'frozen_ocean', 'swamp', 'stony_peaks', 'mangrove_swamp', 'nether_wastes', 'the_end', 'snowy_plains', 'warm_ocean']))
            files[f'worldgen/biome/X{i}'] = {**biome, 'features': [], 'carvers': []}
        yield Made(files, told, settings=kind, source=source)


def placement(rng):
    """Where structures stand, close together."""
    more = {'salt': rng.randint(0, 2 ** 31 - 1)}
    if rng.random() < 0.3:
        more['locate_offset'] = [rng.randint(-16, 16) for _ in range(3)]
    if rng.random() < 0.3:
        more.update(frequency=round(rng.uniform(0.3, 1), 2), frequency_reduction_method=rng.choice(['default', 'legacy_type_1', 'legacy_type_2', 'legacy_type_3']))
    if rng.random() < 0.1:
        more['exclusion_zone'] = {'chunk_count': rng.randint(1, 16), 'other_set': 'minecraft:' + rng.choice(['villages', 'mineshafts', 'strongholds'])}
    if rng.random() < 0.05:
        return {'type': 'minecraft:dimension_origin'}
    if rng.random() < 0.15:
        return {'type': 'minecraft:concentric_rings', 'distance': rng.randint(0, 2), 'spread': rng.randint(1, 5), 'count': rng.randint(1, 60), 'preferred_biomes': rng.choice(['#minecraft:stronghold_biased_to', 't:X']), **more}
    separation = rng.choice([0, 1, 1, 2])
    return {'type': 'minecraft:random_spread', 'separation': separation, 'spacing': separation + rng.randint(1, 5), 'spread_type': rng.choice(['linear', 'triangular']), **more}


def structures(rng, van, n, most):
    """Structures close together; those of jigsaws with some pools of their own."""
    every, pools, processors = van.files('structure'), van.files('template_pool'), van.files('processor_list')
    pool, parts = pool_of(every.values()), pool_of([*pools.values(), *processors.values(), *(p for l in processors.values() for p in l['processors'])])
    for _ in range(n):
        kind = rng.choice(sorted(k for k in every if re.search(os.environ.get('AMONG', ''), k)))
        s = copy.deepcopy(every[kind])
        some = {k: v for k, v in s.items() if k not in ('biomes', 'start_pool', 'step')}
        told = changes(rng, some, pool, most)
        some = {**s, **some, 'biomes': ['t:X']}
        where = 'nether' if re.match('bastion|fortress|nether|.*_nether', kind) else 'end' if kind == 'end_city' else 'overworld'
        biome = van.read('biome/' + {'nether': 'nether_wastes', 'end': 'end_highlands'}.get(where, 'plains'))
        files = {'worldgen/biome/X': {**biome, 'features': []}}
        if s['type'] == 'minecraft:jigsaw':
            family = short(s['start_pool']).rsplit('/', 1)[0].rsplit('/town_centers', 1)[0]
            near = [p for p in sorted(pools) if p.startswith(family)] or [short(s['start_pool'])]
            aliases = some.setdefault('pool_aliases', [])
            taken = {short(a.get('alias', '')) for a in aliases}
            for i, p in enumerate(rng.sample(near, min(len(near), rng.randint(0, 3)))):
                mine = opened(rng, copy.deepcopy(pools[p]), {'processor_list': processors}, [('processor_list', {'processors'})], 0.3)
                more = changes(rng, mine, parts, most)
                if p in taken or not more:
                    continue
                files[f'worldgen/template_pool/X{i}'] = mine
                aliases.append({'type': 'minecraft:direct', 'alias': f'minecraft:{p}', 'target': f't:X{i}'})
                told.append(f"{p}: {' | '.join(more)}")
                if rng.random() < 0.3:
                    mine['fallback'] = copy.deepcopy(pools[rng.choice(near)])
                    told.append(f'{p}: fallback written out')
            # (Pools may be written out in the place of their name.)
            if rng.random() < 0.25:
                some['start_pool'] = copy.deepcopy(pools[short(s['start_pool'])])
                told.append('start pool written out')
        place = {'type': 'minecraft:random_spread', 'salt': rng.randint(0, 2 ** 31 - 1), 'separation': 1, 'spacing': rng.randint(3, 6)} if rng.random() < 0.6 else placement(rng)
        told.append(json.dumps(place))
        noise = van.read(f'noise_settings/{where}')
        if own := heights(rng, van, where, noise, told):
            files.update({'worldgen/noise_settings/X': noise, **own})
        if told:
            files.update({'worldgen/structure/X': some, 'worldgen/structure_set/X': {'structures': [{'structure': 't:X', 'weight': 1}], 'placement': place}})
            yield Made(files, [kind, *told], where=where)


def flat(rng, van, n, most):
    """Superflat land of any blocks, with the features of a biome, lakes and structures."""
    blocks = sorted(m[1] for m in (re.fullmatch(r'data/minecraft/loot_table/blocks/([a-z_]+)\.json', x) for x in van.jar.namelist()) if m)
    kinds = van.files('structure')
    for _ in range(n):
        where = rng.choice(['overworld', 'overworld', 'overworld', 'nether', 'end'])
        names = NETHER if where == 'nether' else END if where == 'end' else [b for b in van.names('biome') if b not in NETHER + END]
        biome, told = rng.choice(names), [where]
        # (Vanilla forgets the layers that do not block motion when the first chunk gets its features: structures before that stand higher.)
        built = rng.random() < 0.7
        layers = [{'block': f'minecraft:{rng.choice(COMMON[2 * built:] if built or rng.random() < 0.6 else blocks)}', 'height': rng.choice([1, 1, 2, 3, 8, 20, 60])} for _ in range(rng.choice([0, 1, 2, 4, 7]))]
        s = {'layers': layers, 'biome': 't:X', 'lakes': rng.random() < 0.3, 'features': rng.random() < 0.5}
        files = {'worldgen/biome/X': van.read(f'biome/{biome}')}
        told.append(f'{biome}: {json.dumps(s)}')
        files.update(heights(rng, van, where, {'noise': {}}, told))
        if built:
            some = rng.sample(sorted(k for k in kinds if k != 'end_city'), rng.choice([1, 1, 3]))
            for i, k in enumerate(some):
                files[f'worldgen/structure/X{i}'] = {**kinds[k], 'biomes': ['t:X']}
            files['worldgen/structure_set/X'] = {'structures': [{'structure': f't:X{i}', 'weight': rng.randint(1, 5)} for i in range(len(some))], 'placement': placement(rng)}
            told.append(f"{some}: {json.dumps(files['worldgen/structure_set/X'])}")
        s['structure_overrides'] = ['t:X'] if 'worldgen/structure_set/X' in files else []
        yield Made(files, told, flat=s, where=where)


def animals(rng, van, n, most):
    """Land with any living things as its first animals (`spawnMobsForChunkGeneration`), many of them."""
    kinds = sorted(m[1] for m in (re.fullmatch(r'data/minecraft/loot_table/entities/([a-z_]+)\.json', x) for x in van.jar.namelist()) if m)
    kinds = [k for k in kinds if k not in ('player', 'ender_dragon', 'wither', 'armor_stand')]
    for i in range(n):
        where = rng.choice(['overworld', 'overworld', 'nether'])
        biome = rng.choice(NETHER if where == 'nether' else [b for b in van.names('biome') if b not in NETHER + END])
        spawns = [{'type': f'minecraft:{k}', 'count': rng.choice([1, 2, 4, {'type': 'minecraft:uniform', 'min_inclusive': 1, 'max_inclusive': 6}]), 'weight': rng.randint(1, 5)}
                  for k in [kinds[i % len(kinds)], *rng.sample(kinds, rng.randint(0, 2))]]
        land = van.read(f'biome/{biome}')
        land.update(features=[], carvers=[])
        land.setdefault('attributes', {}).update({
            'minecraft:gameplay/natural_mob_spawns': {'argument': {'spawn_costs': {}, 'spawns_by_category': {'creature': spawns}}, 'modifier': 'overlay'},
            'minecraft:gameplay/creature_world_gen_spawn_probability': round(rng.uniform(0.3, 0.8), 2)})
        ty = van.read(f"dimension_type/{rng.choice(['overworld', 'the_nether', 'the_end'])}")
        ty['has_ceiling'] = where == 'nether'
        settings = van.read(f'noise_settings/{where}')
        if where != 'nether' and rng.random() < 0.7:  # (Dry land.)
            settings.update(sea_level=-64, aquifers_enabled=False)
        yield Made({'worldgen/biome/X': land, 'dimension_type/X': ty, 'worldgen/noise_settings/X': settings}, [biome, json.dumps(spawns)], where=where)


# What flat land is mostly made of here (else any block).
COMMON = 'short_grass snow stone dirt grass_block sand gravel water lava air snow_block deepslate netherrack end_stone oak_leaves ice glass bedrock'.split()


def jigsaws(van, pool):
    """The names of the jigsaw blocks in the parts of a pool."""
    out = set()
    for place in re.findall(r'"location": "([a-z0-9_:/]+)"', json.dumps(pool)):
        path = f'data/minecraft/structure/{short(place)}.nbt'
        if path in van.jar.namelist():
            f = io.BytesIO(gzip.decompress(van.jar.read(path)))
            f.read(3)
            out |= {b['nbt']['name'] for b in W.tag(f, 10)['blocks'] if 'jigsaw' in str(b.get('nbt', {}).get('id'))}
    return sorted(out)


def placed(rng, van, n, most):
    """What `/place` puts into land that is there already: structures, parts of jigsaws, templates and features."""
    whole, some = structures(rng, van, 10 * n, most), features(rng, van, 10 * n, most)
    templates, pools = sorted(p[len('data/minecraft/structure/'):-4] for p in van.jar.namelist() if re.fullmatch(r'data/minecraft/structure/.*\.nbt', p)), van.files('template_pool')
    for _ in range(n):
        kind = rng.choice(['structure', 'structure', 'jigsaw', 'template', 'feature'])
        where, files, told = rng.choice(['overworld', 'overworld', 'nether', 'end']), {}, []
        at = lambda: f'{rng.randint(40, 88)} {rng.randint(40, 100)} {rng.randint(40, 88)}'
        if kind == 'structure':
            m = next(whole)
            where, told = m.where, m.told
            files = {k: v for k, v in m.files.items() if 'structure_set' not in k}
            put = [f'run place structure t:X {at()}']
        elif kind == 'feature':
            m = next(some)
            where, told = 'nether' if m.biome in NETHER else 'end' if m.biome in END else 'overworld', m.told
            files = {'worldgen/feature/X': m.files['worldgen/feature/X']}
            put = [f'positioned {x} {rng.randint(30, 90)} {z} ' + ('' if where == 'nether' else 'positioned over world_surface ') + 'run place feature t:X' for x in (24, 64, 104) for z in (24, 64, 104)]
        elif kind == 'jigsaw':
            pool = rng.choice(sorted(pools))
            name = rng.choice(jigsaws(van, pools[pool]) or ['minecraft:empty'])
            told = [pool]
            put = [f'run place jigsaw {pool} {name} {rng.randint(1, 7)} {at()}']
        else:
            put = [f"run place template {rng.choice(templates)} {x + rng.randint(0, 9)} {rng.randint(40, 100)} {z + rng.randint(0, 9)} {rng.choice(['none', '180', 'clockwise_90', 'counterclockwise_90'])} {rng.choice(['none', 'front_back', 'left_right'])} "
                   f"{rng.choice([1, 1, round(rng.random(), 2)])} {rng.randint(0, 99)}{rng.choice(['', '', ' strict'])}" for x in (16, 72) for z in (16, 72)]
        if 'worldgen/biome/X' not in files:
            files['worldgen/biome/X'] = {**van.read('biome/' + {'nether': 'nether_wastes', 'end': 'end_highlands'}.get(where, 'plains')), 'features': []}
        yield Made(files, [kind, *told, *('> ' + c for c in put)], where=where)


MAKERS = {'animals': animals, 'flat': flat, 'features': features, 'terrain': terrain, 'functions': functions, 'structures': structures, 'placed': placed}


def write(path, files):
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('pack.mcmeta', json.dumps({'pack': {'min_format': [48, 0], 'max_format': [1000, 0], 'supported_formats': [48, 1000], 'pack_format': 48, 'description': 'x'}}))
        for name, v in files.items():
            z.writestr(f'data/t/{name}.json', json.dumps(v))


def named(v, name):
    """The files with their name instead of `X`."""
    return json.loads(re.sub(r'(t:|/)X(?=\d*")', rf'\1{name}_', json.dumps(v)))


def entries(made):
    return {k: v for m in made.values() for k, v in m.files.items()}


def taken(made, work, vdir):
    """Those vanilla takes."""
    inner = W.inner_jar(vdir)
    path = ':'.join([os.path.abspath(inner), *glob.glob(os.path.abspath(vdir) + '/libraries/**/*.jar', recursive=True)])
    java = os.path.dirname(W.JAVA)
    classes, run, pack = f'{work}/classes', f'{work}/run', f'{work}/tried.zip'
    os.makedirs(classes, exist_ok=True)
    os.makedirs(run, exist_ok=True)
    subprocess.run([os.path.join(java, 'javac') if java else 'javac', '-cp', path, '-d', classes, f'{HERE}/LoadPacks.java'], check=True)
    # (How far off a feature may lie is only asked of those a biome has.)
    empty = {'temperature': 0.5, 'downfall': 0.5, 'has_precipitation': False, 'effects': {'water_color': 1}, 'spawners': {}, 'spawn_costs': {}, 'carvers': []}
    for _ in range(8):
        write(pack, {**entries(made), **{f'worldgen/biome/{k}_try': {**empty, 'features': [[f't:{k}_']]} for k, m in made.items() if hasattr(m, 'step')}})
        log = subprocess.run([W.JAVA, '-Xmx1500M', '-cp', f'{path}:{classes}', 'LoadPacks', run, pack], cwd=run, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode('utf8', 'replace')
        open(f'{work}/tried{_}.txt', 'w').write(log)
        bad = {m for m in re.findall(r'\bt:([a-z]\d+)_', '\n'.join(l for l in log.split('\n') if l.startswith('>') or 'Unbound' in l))}
        # (A name of another registry than the one it is looked for in now.)
        gone = {n for l in re.findall(r'Unbound \w+ in registry [^:]*:[^:]*:[^:]*: \[(.*?)\]', log) for n in l.split(', ')}
        bad |= {k for k, m in made.items() if any(f'"{n}"' in t for n in gone for t in m.told[1:])}
        if not bad:
            if '==== taken' not in log:
                raise SystemExit('vanilla does not take the pack: ' + log[-1500:])
            return made
        made = {k: v for k, v in made.items() if k not in bad}
    raise SystemExit('there is always one more that vanilla refuses')


def generator(settings, **source):
    kind = settings.split(':')[-1]
    return {'type': f"minecraft:{TYPES.get(kind, 'overworld')}", 'generator': {'type': 'minecraft:noise', 'settings': settings, 'biome_source': source}}


def away(axis):
    """How far it is to the middle of the next chunk with features: 0 to 2 in 24 blocks."""
    return {'type': 'minecraft:gradient', 'axis': axis, 'tiling': 'mirrored_repeat', 'from_coordinate': 22, 'to_coordinate': 46, 'from_value': 0.0, 'to_value': 2.0}


# The biome with the features is only in every third chunk along x and z, so that none of them meets the features of another
# chunk: these come in another order each time.
SPOTS = {'type': 'minecraft:max', 'left': away('x'), 'right': away('z')}


def dimensions(rng, made, van, n, per):
    """The files of the dimensions, and what is in each."""
    files, told = {}, {}
    if any(hasattr(m, 'step') for m in made.values()):
        left = collections.defaultdict(list)
        for name, m in made.items():
            left['nether' if m.biome in NETHER else 'end' if m.biome in END else 'overworld'].append(name)
        while len(told) < n and any(left.values()):
            k = max(left, key=lambda k: len(left[k]))
            mine, left[k] = left[k][:per], left[k][per:]
            d = f'd{len(told)}'
            biome = van.read(f'biome/{made[mine[0]].biome}')
            files[f'worldgen/biome/{d}_none'] = {**biome, 'features': []}
            biome['features'] = [[f't:{f}_' for f in mine if made[f].step == i] for i in range(11)]
            files.update({f'worldgen/biome/{d}': biome, **entries({f: made[f] for f in mine})})
            settings = van.read(f'noise_settings/{k}')
            settings['noise_router']['temperature'] = SPOTS
            notes = []
            files.update({p.replace('X', d): v for p, v in heights(rng, van, k, settings, notes).items()})
            files[f'worldgen/noise_settings/{d}'] = settings
            point = lambda *t: {'temperature': t, **{k: 0.0 for k in ('humidity', 'continentalness', 'erosion', 'depth', 'weirdness', 'offset')}}
            files[f'dimension/{d}'] = {'type': f't:{d}' if notes else generator(k)['type'], 'generator': {'type': 'minecraft:noise', 'settings': f't:{d}', 'biome_source': {
                'type': 'minecraft:multi_noise', 'biomes': [{'biome': f't:{d}', 'parameters': point(0.0, 0.6)}, {'biome': f't:{d}_none', 'parameters': point(0.75, 2.0)}]}}}
            told[d] = [' | '.join(made[f].told) for f in mine] + notes
        return files, told
    for name, m in list(made.items())[:n]:
        d = f'd{len(told)}'
        told[d] = [' | '.join(m.told).replace('t:X', f't:{name}_')]
        files.update(m.files)
        if hasattr(m, 'flat'):
            ty = f't:{name}_' if f'dimension_type/{name}_' in m.files else generator(m.where)['type']
            files[f'dimension/{d}'] = {'type': ty, 'generator': {'type': 'minecraft:flat', 'settings': named(m.flat, name)}}
        elif hasattr(m, 'source'):
            files[f'dimension/{d}'] = named(generator('t:X', **m.source), name)
            files[f'dimension/{d}']['type'] = f't:{name}_' if f'dimension_type/{name}_' in m.files else generator(m.settings)['type']
        elif hasattr(m, 'settings'):
            biome = van.read('biome/' + {'nether': 'nether_wastes', 'end': 'the_end'}.get(m.settings, rng.choice(['plains', 'desert', 'badlands', 'frozen_ocean', 'swamp', 'stony_peaks', 'mangrove_swamp'])))
            biome.update(features=[], carvers=[c.replace('t:X', f't:{name}_') for c in m.carvers])
            files[f'worldgen/biome/{d}'] = biome
            files[f'dimension/{d}'] = generator(f't:{name}_', type='minecraft:fixed', biome=f't:{d}')
            files[f'dimension/{d}']['type'] = f't:{name}_' if f'dimension_type/{name}_' in m.files else generator(m.settings)['type']
        else:
            own = f'dimension_type/{name}_' in m.files
            files[f'dimension/{d}'] = generator(f't:{name}_' if own else f'minecraft:{m.where}', type='minecraft:fixed', biome=f't:{name}_')
            files[f'dimension/{d}']['type'] = f't:{name}_' if own else generator(m.where)['type']
    return files, told


def kept(e):
    """A block entity without what is only there once it was loaded."""
    text = {'color': 'black', 'has_glowing_text': 0, 'messages': [''] * 4}
    new = {'Age': 0, 'countdown': -1, 'last_vibration_frequency': 0, 'warning_level': 0, 'listener': {'event_delay': 0, 'selector': {'tick': -1}},
           'CookingTimes': [0] * 4, 'CookingTotalTimes': [0] * 4, 'back_text': text, 'front_text': text, 'is_waxed': 0}
    return json.dumps({k: v for k, v in e.items() if k not in ('components', 'keepPacked', *(['LootTableSeed'] if LIVE else [])) and v != [] and new.get(k) != v}, sort_keys=True, default=str)


def lights(x, y, kind):
    """How much of the light of two chunks differs. A section that has none is dark, has open sky, or the light of the lowest layer above."""
    a, b = ({s['Y']: W.np.frombuffer(bytes(s[kind]), W.np.uint8) for s in c.get('sections', []) if kind in s} for c in (x, y))
    n = 0
    for h in set(a) | set(b):
        if h in a and h in b:
            n += int((a[h] != b[h]).sum())
        else:
            of = a if h in a else b
            above = next((of[u] for u in range(h + 1, h + 30) if u in of), None)
            if len(set(of[h].tolist())) > 1 and (above is None or bytes(above[:128]) * 16 != bytes(of[h])):
                n += 1
    return n


def beings(c):
    """The entities of a chunk by kind and place, each as a text without its id and with its attributes in order."""
    out = collections.defaultdict(list)
    for e in (c or {}).get('Entities', []):
        # (Two attributes of zombies come from the zombie's own random, which nothing seeds.)
        e = dict(e, attributes=sorted(({'id': a['id']} if short(a['id']) in ('knockback_resistance', 'spawn_reinforcements') else a for a in e.get('attributes', [])), key=str))
        what = {k: json.dumps(v, sort_keys=True, default=str) for k, v in e.items() if k != 'UUID' and not LIVE}
        out[short(e['id']), *(round(float(v), 3) for v in e['Pos'])].append(what)
    return out


def differ(a, b, dims):
    """How many blocks, block entities, entities, biomes, heights, places of light and structures (by their number of pieces) of each dimension differ, and which."""
    out = {}
    told = [json.load(open(f'{w}/answers.json')) if os.path.exists(f'{w}/answers.json') else {} for w in (a, b)]
    for d in dims:
        ca, cb, pairs, n, missing = {}, {}, collections.Counter(), 0, 0
        ea, eb = {}, {}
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
                    if h in sx and h in sy and 'biomes' in sx[h] and 'biomes' in sy[h]:
                        px, py = (W.paletted(s[h]['biomes'], 64, 1) for s in (sx, sy))
                        diff = px != py
                        n += int(diff.sum())
                        pairs.update(zip(px[diff].tolist(), py[diff].tolist()))
                for k in ('SkyLight', 'BlockLight'):
                    k_ = lights(x, y, k)
                    n += k_
                    if k_:
                        pairs[(W.gid(k), W.gid(k))] += k_
                for k in ('MOTION_BLOCKING', 'MOTION_BLOCKING_NO_LEAVES', 'OCEAN_FLOOR', 'WORLD_SURFACE'):
                    p, q = (list(map(int, c.get('Heightmaps', {}).get(k, []))) for c in (x, y))
                    if p != q:
                        n += 1
                        pairs[(W.gid(f'heights {k}'), W.gid(f'heights {k}'))] += 1
                starts = [sorted((k, len(v.get('Children', []))) for k, v in (c.get('structures', {}).get('starts') or {}).items() if v.get('id') != 'INVALID') for c in (x, y)]
                if starts[0] != starts[1]:
                    n += 1
                    pairs[tuple(W.gid(f'structures {l}') for l in starts)] += 1
                bx, by = ({(e['x'], e['y'], e['z']): kept(e) for e in c.get('block_entities', [])} for c in (x, y))
                for at in set(bx) | set(by):
                    if bx.get(at) != by.get(at) and at in bx and at in by:
                        n += 1
                        pairs[(W.gid('block entity ' + bx[at][:300]), W.gid(by[at][:300]))] += 1
                bx, by = (beings(W.chunk(W.region_dir(w, f't:{d}')[:-len('region')] + 'entities', cx, cz, c)) for w, c in ((a, ea), (b, eb)))
                for at in set(bx) | set(by):
                    if len(bx[at]) != len(by[at]):
                        n += 1
                        pairs[tuple(W.gid(f'{len(l[at])} {at[0]}') for l in (bx, by))] += 1
                        continue
                    for x, y in zip(bx[at], by[at]):
                        for k in sorted(k for k in set(x) | set(y) if x.get(k) != y.get(k)):
                            n += 1
                            pairs[(W.gid(f'{at[0]} {k} {x.get(k)}'[:300]), W.gid(str(y.get(k))[:300]))] += 1
        for (ask, x), (_, y) in zip(*(l.get(f't:{d}', []) for l in told)):
            if x != y:
                n += 1
                pairs[(W.gid(f'{ask}: {x}'), W.gid(f'{y}'))] += 1
        out[d] = (n, missing, pairs)
    return out


def questions(files, d):
    """What `/locate` is asked in a dimension: its structures, its biomes and what villagers look for there. (A jigsaw of no size
    is nowhere: vanilla begins 40,000 chunks to find that out, and keeps them.)"""
    dim = files[f'data/t/dimension/{d}.json']
    out = []
    for at in ('0 64 0', '-1203 70 907'):
        names = sorted({n for n in re.findall(r'"t:(f\d+_)', dim)})
        out += [f'positioned {at} run locate structure t:{short(k[:-5])}' for n in names for k in [p.rsplit('/', 1)[1] for p in files if p.startswith(f'data/t/worldgen/structure/{n}') and '"size": 0' not in files[p]]]
        out += [f'positioned {at} run locate biome {b}' for b in sorted(set(re.findall(r'"biome": "([a-z0-9_:]+)"', dim)))]
    return out + [f'positioned 8 64 8 run locate poi {p}' for p in ('#minecraft:acquirable_job_site', 'minecraft:home', 'minecraft:meeting', 'minecraft:nether_portal', '#minecraft:bee_home')]


def main():
    if len(sys.argv) < 5:
        raise SystemExit(__doc__)
    work, vdir, flint, seed = sys.argv[1:5]
    n, per, most = int(sys.argv[5]) if len(sys.argv) > 5 else 60, int(os.environ.get('PER', 3)), int(os.environ.get('CHANGES', 4))
    os.makedirs(work, exist_ok=True)
    work = os.path.abspath(work)
    kind = os.environ.get('KIND', 'features')
    W.SIZE = {'features': 6, 'placed': 8}.get(kind, 4)
    pack = f'{work}/s{seed}.zip'
    if not os.path.exists(pack) or not os.path.exists(pack + '.json'):
        rng, jar = random.Random(int(seed)), zipfile.ZipFile(W.inner_jar(vdir))
        van = Vanilla(jar)
        made = {}
        for m in MAKERS[kind](rng, van, n * 2 * (per if kind == 'features' else 1), most):
            name = f'f{len(made)}'
            m.files = {k.replace('/X', f'/{name}_'): named(v, name) for k, v in m.files.items()}
            made[name] = m
        fit = taken(made, work, vdir)
        files, told = dimensions(rng, fit, van, n, per)
        write(pack, files)
        json.dump(told, open(pack + '.json', 'w'))
        print(f'{len(made)} {kind} made, vanilla takes {len(fit)}; {len(told)} dimensions', flush=True)
    told = json.load(open(pack + '.json'))
    dims = [d for d in told if not os.environ.get('ONLY') or d in os.environ['ONLY'].split(',')]

    far, z = set(), zipfile.ZipFile(pack)
    within = {d: [z.read(f'data/t/{k}/{d}.json').decode() for k in ('worldgen/biome', 'dimension') if f'data/t/{k}/{d}.json' in z.namelist()] for d in dims}

    texts = {n: z.read(n).decode() for n in z.namelist()}
    asks = {f't:{d}': [c[2:] for c in told[d][0].split(' | ') if c[:2] == '> '] if kind == 'placed' else questions(texts, d) for d in dims}
    touch = {}
    for d in dims if kind == 'flat' else []:
        ty = json.loads(z.read(f'data/t/dimension/{d}.json'))['type']
        path = f"data/t/dimension_type/{short(ty)}.json"
        touch[f't:{d}'] = json.loads(z.read(path))['min_y'] if path in z.namelist() else -64 if short(ty) == 'overworld' else 0

    def run(who):
        """`who`: (name, side, dimensions) of servers that run at once."""
        def one(i, name, side, dims, backwards=False):
            nonlocal far
            W.CASES[name] = ('minecraft:normal', pack, [(f't:{d}', 0, 0) for d in dims])
            t = time.time()
            wrong = W.serve(side, f'{work}/{name}', name, vdir, os.path.abspath(flint), 26180 + 2 * i, backwards, True, touch, asks)
            print(f'{name}: {time.time() - t:.0f} s' + (f', {wrong}' if wrong else ''), flush=True)
            if name != 'v':
                return
            # (Features that reach out of the chunks around: vanilla says so, and breaks if it is too far.)
            wide = {n for n in re.findall(r'currently generating: ResourceKey\[[^\]]* / t:([a-z]\d+)_', open(f'{work}/{name}/log.txt', errors='replace').read())}
            more = {d for d in dims if any(f'"t:{n}_' in v for n in wide for v in within[d])} - far
            if wrong and not more and 'did not start' not in wrong:
                # (It breaks for another reason: the first it did not get through.)
                done = set(re.findall(r'Unmarked all force loaded chunks in t:(\w+)', open(f'{work}/{name}/log.txt', errors='replace').read()))
                more = set([d for d in dims if d not in done][:1])
            far |= more
            if wrong and more:
                one(i, name, side, [d for d in dims if d not in far])
        ts = [threading.Thread(target=one, args=(i, *w)) for i, w in enumerate(who)]
        [t.start() for t in ts]
        [t.join() for t in ts]
    if not os.environ.get('KEEP'):
        run([('v', 'v', dims), ('f', 'v' if os.environ.get('VV') else 'f', dims)])
    elif os.environ['KEEP'] == 'v':
        run([('f', 'f', dims)])
    if far:
        print(f'{len(far)} left out: vanilla cannot make them, or what is in them reaches too far:', ' '.join(sorted(far)))
        for d in sorted(far):
            print('  ', d, str(told[d])[:600])
    dims = [d for d in dims if d not in far]
    got = differ(f'{work}/v', f'{work}/f', dims)
    bad = [d for d in dims if got[d][0] or got[d][1]]
    if bad and os.environ.get('KEEP') != '1' and not os.environ.get('VV'):
        run([('v2', 'v', bad, True), ('v3', 'v', bad, -1)])
    again = {}
    for w in ('v2', 'v3'):
        for d, g in differ(f'{work}/v', f'{work}/{w}', bad).items() if os.path.isdir(f'{work}/{w}') else []:
            again[d] = max(again.get(d, g), g, key=lambda g: g[0])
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
