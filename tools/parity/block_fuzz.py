#!/usr/bin/env python3
"""Random piles of blocks on a vanilla server and on Flint: water and lava, sand, redstone, rails,
plants, any block in any state, placed one after another and then changed here and there. The
blocks of every pile are compared after 1, 2, 4, 7, 12, 25 and 50 ticks.

  block_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]
  block_fuzz.py ... shrink SEED PILE      (the fewest blocks that still differ)
  THINGS=1 block_fuzz.py ...              (what lies and flies in the piles, instead of the blocks)
  ALSO='worldborder center 0 0;worldborder set 9' ...  (commands before the first round, for all that builds on this one)
  BLASTS=1 block_fuzz.py ...              (what a blast in the pile does to them)
  FILLS=1 block_fuzz.py ...               (larger boxes with /fill and /clone among what is placed)
  FAMILY=dust,pistons block_fuzz.py ...   (piles of these families alone; `dust` is mostly redstone dust,
                                           `diodes` repeaters, comparators and observers)

Both servers: a superflat world that does not pause when empty. No player is needed. The game is
frozen and stepped (`/tick step`), so both do the same number of ticks. Every pile stands in a
bedrock box in a chunk of its own; a round has 32 of them and is the same for the same seed.
Left out is what rolls dice within these ticks: random ticks, drops, fire, TNT, dying corals.
Known: a falling block caught inside an anvil that is put down around it breaks on the anvil's
neck in vanilla (its shapes stop what is inside them at every edge) and falls on in Flint.

With THINGS=1 four things are thrown into every pile (items, orbs, falling blocks, TNT, carts,
boats, armour stands) and where they are, how fast they go and how they fare is compared. Every
pile stands there twice: where vanilla's two differ from each other, dice were thrown. Vanilla
moves an item at rest every fourth tick by its number, so both servers are first brought to
numbers that go together.

With BLASTS=1 things and mobs stand and lie in the piles for a tick, then an end crystal among them
is blown up, and at once what it did to them is compared: health, speed, who is gone.
"""
import json
import os
import random
import re
import struct
import sys
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from vanilla_run import Chunk, Rcon, nbt

N, SIDE = 32, 8
# (Water and lava put down at these times never move in a tick that is 3 more than a multiple of 5.)
STEPS = [1, 1, 2, 3, 5, 13, 25]
FILLS = os.environ.get('FILLS')
# (With /fill they reach over the edge of a chunk section, at 112.)
SIZE, HIGH, FLOOR = (10, 14, 102) if FILLS else (6, 6, 100)
RATE = os.environ.get('RATE', 2000)
BLASTS = os.environ.get('BLASTS')
THINGS = BLASTS or os.environ.get('THINGS')
if BLASTS: STEPS = [1, 0]
# What may be thrown in, and how often.
THROWN = [
    (6, 'item', lambda r: f'Item:{{id:{r.choice(["stone", "stick", "dirt", "oak_log"])},count:{r.choice([1, 40])}}},PickupDelay:32767s'),
    (2, 'experience_orb', lambda r: f'Value:{r.choice([1, 7])}s'),
    (2, 'falling_block', lambda r: f'BlockState:{{Name:{r.choice(["sand", "anvil", "stone"])}}},Time:1'),
    (1, 'tnt', lambda r: 'fuse:300s'),
    (1, 'minecart', lambda r: ''),
    (1, 'chest_minecart', lambda r: ''),
    (1, 'oak_boat', lambda r: ''),
    (1, 'armor_stand', lambda r: ''),
    (1, 'arrow', lambda r: ''),
]
def dressed(r):
    """Armour that a blast is weighed against."""
    worn = [f'{slot}:{{id:{r.choice(["iron", "diamond", "leather", "netherite"])}_{piece},count:1,components:{{enchantments:{{{r.choice(["blast_protection", "protection", "fire_protection"])}:{r.randint(1, 4)}}}}}}}' for slot, piece in (('head', 'helmet'), ('chest', 'chestplate'), ('legs', 'leggings'), ('feet', 'boots')) if r.random() < 0.4]
    return HARDY + ',equipment:{' + ','.join(worn) + '}'


# Who is there when a crystal blows up. (Hardy ones, so that there is something to compare.)
HARDY = 'NoAI:1b,Health:900f,attributes:[{id:max_health,base:900d}]'
if BLASTS:
    THROWN = [t for t in THROWN if t[1] != 'tnt'] + [(2, kind, dressed) for kind in ('zombie', 'skeleton', 'piglin_brute')] + [
        (1, kind, lambda r: r.choice(['NoAI:1b', HARDY, HARDY + ',Age:-9999'])) for kind in ('cow', 'chicken', 'horse', 'villager', 'panda')] + [
        (1, kind, lambda r: HARDY) for kind in ('iron_golem', 'ravager', 'ghast', 'spider', 'wolf', 'bat', 'creeper', 'shulker', 'enderman', 'slime', 'warden', 'breeze', 'snow_golem')] + [
        (1, 'tnt', lambda r: 'fuse:300s'), (1, 'tnt_minecart', lambda r: ''), (1, 'item_display', lambda r: ''), (1, 'trident', lambda r: '')]
OUT = ('command_block', 'structure_', 'jigsaw', 'test_', 'tnt', 'fire', 'spawner', 'vault', 'moving_piston', 'frosted_ice', 'dried_ghast', 'end_gateway')
FAMILIES = {
    'fluids': 'water water lava lava ice blue_ice magma_block soul_sand sponge bubble_column kelp seagrass',
    'falling': 'sand red_sand gravel white_concrete_powder anvil dragon_egg scaffolding pointed_dripstone suspicious_sand snow powder_snow',
    'redstone': 'redstone_wire redstone_wire redstone_wire repeater comparator redstone_torch redstone_wall_torch lever stone_button observer redstone_lamp target daylight_detector redstone_block copper_bulb lightning_rod',
    'pistons': 'piston sticky_piston observer slime_block honey_block redstone_block piston redstone_wire',
    'doors': 'oak_door iron_door oak_trapdoor iron_trapdoor oak_fence_gate stone_pressure_plate oak_pressure_plate bell',
    'rails': 'rail powered_rail detector_rail activator_rail',
    'strings': 'tripwire_hook tripwire tripwire',
    'machines': 'dispenser dropper hopper crafter note_block jukebox composter barrel chest trapped_chest furnace',
    'plants': 'grass_block dirt farmland oak_leaves wheat tall_grass sunflower sugar_cane cactus bamboo vine big_dripleaf big_dripleaf_stem small_dripleaf chorus_plant chorus_flower sweet_berry_bush cave_vines hanging_roots mangrove_propagule',
    'shapes': 'oak_fence cobblestone_wall glass_pane iron_bars oak_stairs stone_slab iron_chain ladder lantern torch wall_torch oak_sign candle',
    'solid': 'stone dirt glass oak_log obsidian',
}
if os.environ.get('FAMILY'):
    FAMILIES['dust'] = 'redstone_wire ' * 14 + 'stone stone stone glass stone_slab lever redstone_block repeater comparator redstone_lamp redstone_wall_torch observer'
    FAMILIES['diodes'] = 'repeater ' * 9 + 'comparator comparator comparator observer observer observer redstone_wire redstone_wire lever redstone_block redstone_torch redstone_lamp copper_bulb stone stone'
    FAMILIES = {f: FAMILIES[f] for f in os.environ['FAMILY'].split(',')}


class Blocks:
    def __init__(self, reports):
        with open(os.path.join(reports, 'blocks.json')) as f: raw = json.load(f)
        self.states = {}
        for name, b in raw.items():
            name = name.split(':')[1]
            if any(o in name for o in OUT) or ('coral' in name and 'dead' not in name): continue
            self.states[name] = b
        self.names = sorted(self.states)

    def pick(self, r, name, plain):
        """A block in a state at random; `plain`: as it is when nothing is said."""
        b = self.states.get(name)
        if b is None: return 'stone'
        props = b.get('properties', {})
        if not props or (plain and 'facing' not in props): return name
        some = {'facing': r.choice(props['facing'])} if plain else r.choice(b['states'])['properties']
        return name + '[' + ','.join(f'{k}={v}' for k, v in sorted(some.items())) + ']'


def many(r, one, name):
    """A /fill or /clone somewhere in the box, its places counted from the box's corner."""
    def span(size): return sorted((r.randrange(size), r.randrange(size)))

    (x, a), (y, b), (z, c) = span(SIZE), span(HIGH), span(SIZE)
    if r.random() < 0.3:
        at = [r.randint(0, size - 1 - (q - p)) for size, p, q in ((SIZE, x, a), (HIGH, y, b), (SIZE, z, c))]
        text = f'clone {x} {y} {z} {a} {b} {c} {at[0]} {at[1]} {at[2]}' + r.choice(['', '', ' strict'])
        return (x, y, z, text + r.choice([' replace', ' masked', f' filtered {name()}']) + r.choice([' force', ' force', ' move']), False)
    how = r.choice(['', '', '', ' replace', f' replace {name()}', ' replace air', ' keep', ' hollow', ' outline', ' destroy', ' strict', ' strict'])
    return (x, y, z, f'fill {x} {y} {z} {a} {b} {c} {one((0, 0, 0))[3]}{how}', False)


def pile(blocks, r):
    """What is placed, in order: a list for each step (the first one builds the pile)."""
    families = r.sample(sorted(FAMILIES), min(len(FAMILIES), r.choice([1, 2, 2, 3, 4])))
    names = [n for f in families for n in FAMILIES[f].split()] + ['stone'] * r.choice([0, 2, 6])
    odd = 0 if 'dust' in FAMILIES else r.choice([0, 0.05, 0.3, 1])
    full = r.choice([0.02, 0.1, 0.3] if FILLS else [0.4, 0.7, 0.9] if 'dust' in FAMILIES else [0.2, 0.4, 0.7])
    strict = r.choice([0, 0, 0.1, 1])

    def one(at):
        name = r.choice(blocks.names) if r.random() < odd else r.choice(names)
        return at + (blocks.pick(r, name, r.random() < 0.5), r.random() < strict)

    cells = [(x, y, z) for y in range(HIGH) for x in range(SIZE) for z in range(SIZE)]
    if r.random() < 0.4: r.shuffle(cells)
    high = r.choice([2, 3, HIGH])
    if BLASTS: full, strict = r.choice([0.05, 0.15, 0.3]), 1
    out = [[one(c) for c in cells if c[1] < high and r.random() < full]]
    for _ in STEPS[1:]:
        now = []
        for _ in range(0 if BLASTS else r.choice([0, 1, 2, 4])):
            c = r.choice(cells)
            now.append(c + (r.choice(['air', 'air', 'redstone_block', 'water', 'stone']), False) if r.random() < 0.6 else one(c))
        out.append(now)
    if FILLS:
        for now in out:
            for _ in range(r.choice([0, 1, 1, 2, 4])):
                now.insert(r.randint(0, len(now)), many(r, one, lambda: r.choice(names)))
    if THINGS:
        # Flint has the turns of these one group after the other, vanilla by their numbers: what
        # they do to each other can be a tick apart.
        group = r.choice([('item', 'experience_orb', 'falling_block', 'tnt'), ('minecart', 'chest_minecart', 'oak_boat', 'armor_stand'), ('arrow', 'item')])
        some = [t for t in THROWN if BLASTS or t[1] in group]
        if BLASTS: out[0].append(tuple(round(r.uniform(1, e - 1), 3) for e in (SIZE, HIGH, SIZE)) + ('summon end_crystal {Tags:[bf,"9_end_crystal",blast],ShowBottom:0b}', False))
        for i in range(4):
            _, kind, tag = r.choices(some, [t[0] for t in some])[0]
            at = tuple(round(r.uniform(0.2, e - 0.2), 3) for e in (SIZE, HIGH + 1, SIZE))
            speed = [round(r.choice([0, 1]) * r.uniform(-0.5, 0.5), 3) for _ in range(3)]
            data = ','.join(x for x in (f'Tags:[bf,"{i}_{kind}"]', f'Motion:[{speed[0]}d,{speed[1]}d,{speed[2]}d]', tag(r)) if x)
            out[0].append(at + (f'summon {kind} {{{data}}}', False))
    return out


def tidy(state):
    """Without what is a throw of dice: how old a vine or kelp is that turned into a tip, and
    whether an anvil cracks as it lands."""
    name = state.split('[')[0]
    if 'anvil' in name: return state.replace('chipped_', '').replace('damaged_', '')
    if name not in ('kelp', 'twisting_vines', 'weeping_vines', 'cave_vines'): return state
    return name + (',berries' if 'berries=true' in state else '')


def corner(row, k):
    """The first block inside the box of pile k of a round."""
    return (k % SIDE * 16 + 5, FLOOR, row * (N // SIDE + 1) * 16 + k // SIDE * 16 + 5)


class Side:
    def __init__(self, port, password, world):
        self.rcon = Rcon(int(port), password)
        self.world = world
        self.region = os.path.join(world, 'dimensions', *os.environ.get('DIM', 'minecraft:overworld').split(':'), 'region')
        self.pack = os.path.join(world, 'datapacks', 'block_fuzz', 'data', 'b', 'function')
        os.makedirs(self.pack, exist_ok=True)
        with open(os.path.join(world, 'datapacks', 'block_fuzz', 'pack.mcmeta'), 'w') as f:
            f.write('{"pack":{"description":"","min_format":48,"max_format":1000,"supported_formats":[48,1000]}}')
        for x in ('reload', 'datapack enable "file/block_fuzz"', 'gamerule random_tick_speed 0', 'gamerule block_drops false', 'gamerule entity_drops false', 'gamerule spawn_mobs false', 'gamerule advance_time false', 'gamerule advance_weather false', 'time set 6000', 'weather clear', f'tick rate {RATE}', 'tick freeze', 'kill @e[type=!player]',
                  *filter(None, os.environ.get('ALSO', '').split(';'))):
            self.rcon.cmd(x)

    def time(self):
        return int(next(w for w in self.rcon.cmd('time query gametime').split() if w.isdigit()))

    def step(self, n):
        if n == 0: return
        end = self.time() + n
        self.rcon.cmd(f'tick step {n}')
        for _ in range(2000):
            if self.time() >= end: return
            time.sleep(0.01)
        raise RuntimeError('the steps never ended')

    def files(self, row, piles):
        for s in range(len(STEPS)):
            # (Things first: what drops from a block that breaks takes a number too, now and then.)
            first, lines = [], []
            for k, p in enumerate(piles):
                if p is None: continue
                x0, y0, z0 = corner(row, k)
                if s == 0:
                    lines.append(f'fill {x0 - 1} {y0 - 1} {z0 - 1} {x0 + SIZE} {y0 + HIGH + 1} {z0 + SIZE} bedrock')
                    lines.append(f'fill {x0} {y0} {z0} {x0 + SIZE - 1} {y0 + HIGH + 1} {z0 + SIZE - 1} air strict')
                thrown = 0
                for x, y, z, what, strict in p[s]:
                    if what.startswith('summon'):
                        _, kind, data = what.split(' ', 2)
                        first.append(f'summon {kind} {x0 + x:.3f} {y0 + y:.3f} {z0 + z:.3f} {data.replace("[bf,", f"[bf,p{k},")}')
                        thrown += 1
                        continue
                    if what.startswith(('fill ', 'clone ')):
                        words = what.split(' ')
                        n = 10 if words[0] == 'clone' else 7
                        words[1:n] = [str(int(w) + (x0, y0, z0)[i % 3]) for i, w in enumerate(words[1:n])]
                        lines.append(' '.join(words))
                        continue
                    lines.append(f'setblock {x0 + x} {y0 + y} {z0 + z} {what}' + (' strict' if strict else ''))
                # (Four numbers for every pile, see `pair_up`.)
                if THINGS and s == 0: first += [f'summon marker {x0} {y0} {z0}'] * (4 - thrown)
            if BLASTS and s == 1: lines.append('execute as @e[tag=blast] run damage @s 1')
            with open(os.path.join(self.pack, f's{s}.mcfunction'), 'w') as f: f.write('\n'.join(first + lines) + '\n')

    def begin(self, row, piles):
        self.files(row, piles)
        self.rcon.cmd('reload')
        a, b = corner(row, 0), corner(row, N - 1)
        self.area = f'{a[0]} {a[2]} {b[0]} {b[2]}'
        self.rcon.cmd(f'forceload add {self.area}')
        # (Vanilla's chunks load on the side: blocks in them tick once `if loaded` says so.)
        for k in range(N):
            at = ' '.join(map(str, corner(row, k)))
            for _ in range(1000):
                if 'passed' in self.rcon.cmd(f'execute if loaded {at}'): break
                time.sleep(0.01)
        # What goes by the time of the game starts alike. (Daylight detectors look 18 ticks from
        # here: not in a tick in which water moves, as vanilla's light comes a little later.)
        self.step(82 - self.time() % 80)

    def play(self, s):
        said = self.rcon.cmd(f'function b:s{s}')
        self.step(STEPS[s])
        self.rcon.cmd('save-all flush')
        return said

    def things(self, row):
        """Everything thrown into the boxes: what it is, where, how fast, on the ground or not."""
        out = [{} for _ in range(N)]
        for said in self.rcon.cmd('execute as @e[tag=bf] run data get entity @s').split('has the following entity data: ')[1:]:
            tags = re.search(r'Tags: \[([^]]*)\]', said).group(1).replace('"', '').split(', ')
            k = int(next(t for t in tags if re.fullmatch(r'p\d+', t))[1:])
            name = next(t for t in tags if '_' in t)
            def numbers(what):
                return [float(x.strip('dfb ')) for x in re.search(what + r': \[([^]]*)\]', said).group(1).split(',')]
            count = re.search(r'Health: ([\d.]+)' if BLASTS else r'count: (\d+)', said)
            at = [a - b for a, b in zip(numbers('Pos'), corner(row, k))]
            out[k][name] = (tuple(at), tuple(numbers('Motion')), 'OnGround: 1b' in said, count and count.group(1))
        return out

    def phase(self, row):
        """How many ticks an item at rest takes to notice that its ground is gone."""
        x, y, z = corner(row, 0)
        self.rcon.cmd(f'setblock {x} {y} {z} stone')
        self.rcon.cmd(f'summon item {x + 0.5} {y + 1} {z + 0.5} {{Tags:[bfp],Motion:[0d,0d,0d],PickupDelay:32767s,Item:{{id:stone,count:1}}}}')
        self.step(9)
        self.rcon.cmd(f'setblock {x} {y} {z} air')
        for n in range(1, 9):
            self.step(1)
            if f'{y + 1}.0d' not in self.rcon.cmd('data get entity @e[tag=bfp,limit=1] Pos'): break
        self.rcon.cmd('kill @e[tag=bfp]')
        return n

    def read(self, row):
        """The blocks in every box."""
        if THINGS: return self.things(row)
        files, out = {}, []
        for k in range(N):
            x0, y0, z0 = corner(row, k)
            cx, cz = x0 >> 4, z0 >> 4
            name = f'r.{cx >> 5}.{cz >> 5}.mca'
            if not os.path.exists(os.path.join(self.region, name)):
                out.append({})  # (Nothing was ever placed there.)
                continue
            if name not in files:
                with open(os.path.join(self.region, name), 'rb') as f: files[name] = f.read()
            data = files[name]
            off = struct.unpack_from('>I', data, ((cx & 31) + (cz & 31) * 32) * 4)[0]
            if off == 0:
                out.append({})
                continue
            n, how = struct.unpack_from('>IB', data, (off >> 8) * 4096)
            raw = data[(off >> 8) * 4096 + 5:(off >> 8) * 4096 + 4 + n]
            c = Chunk(nbt(zlib.decompress(raw) if how == 2 else raw, 3, 10)[0])
            out.append({(x, y, z): tidy(c.get(x0 + x, y0 + y, z0 + z).replace('minecraft:', '')) for y in range(HIGH + 2) for x in range(SIZE) for z in range(SIZE)})
        return out

    def end(self):
        self.rcon.cmd('kill @e[type=!player]')
        self.rcon.cmd(f'forceload remove {self.area}')


def pair_up(sides, row):
    """New entities get numbers on both servers that are alike when divided by four."""
    x, y, z = corner(row, 0)
    for _ in range(4):  # (Asked again: a chunk that is slow to come can spoil an answer.)
        v, f = (s.phase(row) for s in sides)
        if v == f: break
        for _ in range((f - v) % 4):
            sides[1].rcon.cmd(f'summon marker {x} {y} {z}')
    for s in sides: s.rcon.cmd('kill @e[type=marker]')


def unlike(a, b, much=2e-3):
    """What differs between two boxes: (where, vanilla, flint)."""
    if not THINGS:
        return [(c, a.get(c), b.get(c)) for c in sorted(a, key=lambda c: (c[1], c)) if a.get(c) != b.get(c)] if a != b else []
    out = []
    for name in sorted(set(a) | set(b)):
        v, f = a.get(name), b.get(name)
        if v and f and v[2:] == f[2:] and all(abs(p - q) < much for i in (0, 1) for p, q in zip(v[i], f[i])): continue
        def short(t): return t and f'at {" ".join(f"{p:.4f}" for p in t[0])} speed {" ".join(f"{p:.4f}" for p in t[1])}{" on the ground" if t[2] else ""}{" x" + t[3] if t[3] else ""}'
        out.append(((v or f)[0], f'{name} {short(v)}', f'{name} {short(f)}'))
    return out


def play(sides, row, piles, last=len(STEPS) - 1):
    """The first difference of each pile: (step, [(cell, vanilla, flint)]) or None."""
    piles = piles + [None] * (N - len(piles))
    twice = THINGS and len(piles) == N and piles[:N // 2] == piles[N // 2:]
    for s in sides: s.begin(row, piles)
    if THINGS: pair_up(sides, row)
    found = [None] * N
    for s in range(last + 1):
        said = [side.play(s) for side in sides]
        if said[0] != said[1]: print('  said:', said[0][:150], '|', said[1][:150])
        a, b = (side.read(row) for side in sides)
        for k in range(N):
            if not piles[k] or found[k]: continue
            if twice and (k >= N // 2 or unlike(a[k], a[k + N // 2], 1e-6)):
                piles[k] = None
                continue
            less = unlike(a[k], b[k])
            if less: found[k] = (s, less)
    for s in sides: s.end()
    return found


def play_again(sides, row, piles, found):
    """Only what differs at the usual pace too: vanilla works light out on the side, and daylight
    detectors see it late when the ticks fly by. Things are only played again: now and then
    something takes a number on one of the servers just before they come."""
    if not any(found): return found
    if THINGS:
        half = N // 2
        return play(sides, row, [p if found[k] or found[k % half] else None for k, p in enumerate(piles)])
    for s in sides: s.rcon.cmd('tick rate 20')
    again = play(sides, row, [p if f else None for p, f in zip(piles, found)], max(f[0] for f in found if f))
    for s in sides: s.rcon.cmd(f'tick rate {RATE}')
    return again


def tell(found):
    s, cells = found
    print(f'   after {sum(STEPS[:s + 1])} ticks (step {s}), {len(cells)} {"things" if THINGS else "blocks"}:')
    for c, v, f in cells[:6]: print(f'     {c}: vanilla {v}, flint {f}')


def shrink(sides, row, p):
    """Leaves blocks out for as long as the pile still differs."""
    flat = [(s, x) for s, now in enumerate(p) for x in now]
    best = None

    def attempt(some):
        """Which of these smaller piles still differ."""
        nonlocal row
        row += 1
        return play(sides, row, [[[x for t, x in one if t == s] for s in range(len(STEPS))] for one in some], best[0] if best else len(STEPS) - 1)

    best = attempt([flat])[0]
    if best is None:
        print('  no difference this time')
        return
    c = best[1][0][0]
    for far in (1, 2, 3):
        near = [(s, x) for s, x in flat if max(abs(a - b) for a, b in zip(x, c)) <= far]
        f = attempt([near])[0]
        if f:
            flat, best = near, f
            break
    while True:
        part = max(1, -(-len(flat) // N))
        cuts = [set(range(i, min(i + part, len(flat)))) for i in range(0, len(flat), part)]
        spare = [cut for cut, f in zip(cuts, attempt([[x for i, x in enumerate(flat) if i not in cut] for cut in cuts])) if f]
        if not spare:
            if part == 1: break
            # Nothing big can go: one block at a time.
            cuts = [{i} for i in range(len(flat))]
            spare = []
            for i in range(0, len(cuts), N):
                spare += [cut for cut, f in zip(cuts[i:i + N], attempt([[x for i, x in enumerate(flat) if i not in cut] for cut in cuts[i:i + N]])) if f]
            if not spare: break
        # As many of them at once as go.
        tries = [[x for i, x in enumerate(flat) if i not in set().union(*spare[:n])] for n in range(1, len(spare) + 1)][-N:]
        tries.append([x for i, x in enumerate(flat) if i not in spare[0]])
        found = attempt(tries[-N:])
        less = [(len(one), k) for k, one in enumerate(tries[-N:]) if found[k]]
        if not less: break
        k = min(less)[1]
        flat, best = tries[-N:][k], found[k]
    for s, x in flat: print(f'  step {s}: {x[:3]} {x[3]}' + (' strict' if x[4] else ''))
    tell(best)


def main():
    ports, password, reports, worlds = sys.argv[1:3], sys.argv[3], sys.argv[4], sys.argv[5:7]
    rest = sys.argv[7:]
    blocks = Blocks(reports)
    sides = [Side(p, password, w) for p, w in zip(ports, worlds)]
    # Every round stands on a new place, also when the worlds were used before.
    row = int(time.time()) % (400 if THINGS else 40000)
    def piles(seed): return [pile(blocks, random.Random(seed * 1000 + (k % (N // 2) if THINGS else k))) for k in range(N)]
    if rest and rest[0] == 'shrink':
        shrink(sides, row, piles(int(rest[1]))[int(rest[2])])
        return
    rounds, first = int(rest[0]) if rest else 10, int(rest[1]) if len(rest) > 1 else 1
    bad = 0
    for i in range(rounds):
        p = piles(first + i)
        for k, f in enumerate(play_again(sides, row + rounds + i, p, play(sides, row + i, p))):
            if f:
                bad += 1
                print(f'seed {first + i} pile {k}:')
                tell(f)
        sys.stdout.flush()
    print(f'{rounds * N // (2 if THINGS else 1)} piles, {bad} differ')


if __name__ == '__main__':
    main()
