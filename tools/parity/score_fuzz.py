#!/usr/bin/env python3
"""Random arithmetic of scores in functions, as data packs do it: Flint against vanilla.

Each function has 5 to 40 random lines: /scoreboard players of every kind (extreme numbers, holders by name, UUID, selector
and *), /execute with conditions on scores and stores into scores and storage, tags, a read-only objective, one that is not
there. After each the scores of all holders, the storage, the tags and the answer are the same on both servers. Of a function
that differs the first line that makes a difference is looked for.

    python3 tools/parity/score_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD VANILLA_WORLD FLINT_WORLD [functions] [seed]

The worlds are the folders with `datapacks/`. LIMITS=1: with small `max_command_sequence_length` and `max_command_forks` now
and then. SHOW=n: look for the line of the first n that differ (4). About 80 functions a minute.
"""
import os
import random
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vanilla_run import Rcon

OBJECTIVES = {'a': 'dummy', 'b': 'dummy', 'c': 'dummy', 'd': 'dummy', 'hp': 'health', 'trg': 'trigger', 'gone': None}
NAMES = ['#x', '#y', '$z', 'name', '*x', '0-0-0-0-3', '00000000-0000-0000-0000-000000000005']
NUMBERS = [0, 1, -1, 2, 3, 7, -7, 100, -100, 2147483647, -2147483648, 2147483646, 65536, -65537]
ONE = ['@s'] * 6 + ['@e[tag=m,limit=1,sort=nearest]', '@e[tag=m3,limit=1]', '@e[tag=none,limit=1]', '@n[tag=m]']
MANY = ['@s'] * 4 + ['@e[tag=m]', '@e[tag=odd]', '@e[tag=none]', '@e[type=marker,scores={a=1..}]', '*', '@e[tag=odd,limit=2]']
# What each function begins with.
BEFORE = [
    'scoreboard players reset *', 'data remove storage t:o s', 'tag @e[tag=m] remove odd', *(f'tag @e[tag=m{i}] add odd' for i in (1, 3, 5, 7)),
    'scoreboard players set #x a 5', 'scoreboard players set #x b -3', 'scoreboard players set #y a 7', 'scoreboard players set @e[tag=m] a 1',
    'scoreboard players set @e[tag=m3] b 9', 'scoreboard players set @e[tag=odd] c -4', 'scoreboard players set name d 2']


class Lines:
    def __init__(self, r):
        self.r, self.last = r, None

    def objective(self): return self.r.choices(list(OBJECTIVES), [8, 8, 6, 4, 1, 1, .4])[0]
    def who(self, one): return self.r.choice(NAMES if self.r.random() < .5 else ONE if one else MANY)
    def number(self): return self.r.choice(NUMBERS) if self.r.random() < .4 else self.r.randint(-20, 20)

    def range(self):
        a, b = sorted((self.number(), self.number()))
        return self.r.choice([str(a), f'{a}..', f'..{b}', f'{a}..{b}'])

    def condition(self):
        r = self.r
        word, k = r.choice(['if', 'if', 'unless']), r.random()
        if k < .45: return f'{word} score {self.who(True)} {self.objective()} matches {self.range()}'
        if k < .85: return f'{word} score {self.who(True)} {self.objective()} {r.choice(["<", "<=", "=", ">=", ">"])} {self.who(True)} {self.objective()}'
        if k < .92: return f'{word} entity @s[tag={r.choice(["odd", "m3", "m"])}]'
        if k < .96: return f'{word} entity @s[scores={{{r.choice("abc")}={self.range()}}}]'
        return f'{word} data storage t:o {r.choice(["s", "r", "s.x"])}'

    def store(self):
        r = self.r
        what = r.choice(['result', 'result', 'success'])
        if r.random() < .7: return f'store {what} score {self.who(False)} {self.objective()}'
        return f'store {what} storage t:o s.{r.choice("xyz")} {r.choice(["int", "double", "byte", "long"])} {r.choice(["1", "0.5", "-3", "1000000"])}'

    def deed(self):
        r = self.r
        k = r.random()
        if k < .3: return f'scoreboard players {r.choice(["add", "remove"])} {self.who(False)} {self.objective()} {r.choice([1, 1, 2, 5, 100, 2147483647])}'
        if k < .45: return f'scoreboard players set {self.who(False)} {self.objective()} {self.number()}'
        if k < .8:
            how = r.choice(['+=', '-=', '*=', '/=', '%=', '=', '<', '>', '><'])
            return f'scoreboard players operation {self.who(False)} {self.objective()} {how} {self.who(r.random() < .8)} {self.objective()}'
        if k < .88: return f'scoreboard players get {self.who(True)} {self.objective()}'
        if k < .92: return f'scoreboard players reset {self.who(False)} {self.objective() if r.random() < .8 else ""}'.strip()
        if k < .94: return f'scoreboard players enable {self.who(False)} trg'
        if k < .96: return f'tag {r.choice(MANY) if r.random() < .7 else "@s"} {r.choice(["add", "remove"])} odd'
        if k < .98: return f'data get storage t:o s.{r.choice("xyz")}'
        return 'scoreboard players list'

    def line(self):
        r = self.r
        if r.random() < .35: return self.deed()
        # (Lines in a row often begin alike: Flint asks for that beginning once.)
        if self.last and r.random() < .4: parts = self.last
        else:
            parts = [self.condition() if r.random() < .7 else self.store() for _ in range(r.randint(1, 3))]
            if r.random() < .5: parts.insert(0, r.choice(['as @e[tag=m]', 'as @e[tag=odd]', 'as @e[tag=m3]', 'at @s', 'as @e[tag=m] at @s']))
        self.last = parts
        alone = parts[-1].startswith(('if', 'unless')) and r.random() < .15
        return 'execute ' + ' '.join(parts) + ('' if alone else ' run ' + self.deed())


class Pair:
    def __init__(self, ports, password, worlds):
        self.servers, self.worlds = [Rcon(p, password) for p in ports], worlds

    def ask(self, command): return [s.cmd(command) for s in self.servers]

    def write(self, functions):
        for world in self.worlds:
            pack = f'{world}/datapacks/score_fuzz'
            os.makedirs(f'{pack}/data/t/function', exist_ok=True)
            with open(f'{pack}/pack.mcmeta', 'w') as f: f.write('{"pack":{"description":"score_fuzz.py","min_format":80,"max_format":1000}}')
            for name, lines in functions.items():
                with open(f'{pack}/data/t/function/{name}.mcfunction', 'w') as f: f.write('\n'.join(lines))
        self.ask('reload')
        self.ask('datapack enable "file/score_fuzz"')
        time.sleep(3)

    def limits(self, length, forks):
        self.ask(f'gamerule max_command_sequence_length {length}')
        self.ask(f'gamerule max_command_forks {forks}')

    def play(self, name, start, limits):
        """What a function answers and leaves behind, on both."""
        self.limits(65536, 65536)
        self.ask('function t:before')
        self.limits(*limits)
        said = [self.ask(f'{start}function t:{name}')]
        said += [self.ask(f'scoreboard players list {n}') for n in NAMES]
        said += [self.ask(f'scoreboard players list @e[tag=m{i},limit=1]') for i in range(1, 9)]
        said += [self.ask('data get storage t:o')] + [self.ask(f'execute if entity @e[tag=odd,tag=m{i}]') for i in range(1, 9)]
        return [[told(x) for x in both] for both in said]


def told(text):
    # (In which order vanilla lists the objectives of a holder is chance.)
    return ' '.join(sorted(re.findall(r'\[[^]]*\]: -?\d+', text))) if ' has ' in text else text


def main():
    vanilla, flint, password, vworld, fworld, *rest = sys.argv[1:]
    count, seed = int(rest[0]) if rest else 60, int(rest[1]) if len(rest) > 1 else 0
    r = random.Random(seed)
    pair = Pair((int(vanilla), int(flint)), password, (vworld, fworld))
    lines = Lines(r)
    functions = {f's{seed}_{i}': [lines.line() for _ in range(r.randint(5, 40))] for i in range(count)}
    starts = {n: r.choice(['', 'execute as @e[tag=m3] run ', 'execute as @e[tag=m] run ']) for n in functions}
    small = 'LIMITS' in os.environ
    limits = {n: (r.choice([65536, 65536, 20, 50, 100, 300, 1000]), r.choice([65536, 65536, 1, 2, 3, 8, 9, 20])) if small else (65536, 65536) for n in functions}
    bad = []
    try:
        pair.limits(65536, 65536)
        for name, criterion in OBJECTIVES.items():
            if criterion: pair.ask(f'scoreboard objectives add {name} {criterion}')
        pair.ask('forceload add 0 0')
        pair.ask('kill @e[type=marker]')
        for i in range(1, 9): pair.ask(f'summon marker {i} -60 {i % 3} {{UUID:[I;0,0,0,{i}],Tags:[m,m{i}]}}')
        pair.write(functions | {'before': BEFORE})
        asked = 0
        for name in functions:
            said = pair.play(name, starts[name], limits[name])
            # (A line vanilla refuses makes the whole function unknown, on both.)
            asked += 'Unknown function' not in said[0][0]
            if any(v != f for v, f in said): bad.append(name)
        print(f'{asked} functions, {sum(map(len, functions.values()))} lines, {len(bad)} differ {bad[:20]}')
        for name in bad[:int(os.environ.get('SHOW', 4))]:
            all_of = functions[name]
            parts = {f'{name}p{k}': all_of[:k] for k in range(1, len(all_of) + 1)}
            pair.write(parts)
            for part, those in parts.items():
                differ = [(v, f) for v, f in pair.play(part, starts[name], limits[name]) if v != f]
                if not differ: continue
                print(f'{name}, limits {limits[name]}, {starts[name]}line {len(those)}: {those[-1]}')
                for v, f in differ[:6]: print(f'  vanilla {v[:200]}\n  Flint   {f[:200]}')
                print('  after', *those[-12:-1], sep='\n    ')
                break
    finally:
        pair.limits(65536, 65536)
        pair.ask('datapack disable "file/score_fuzz"')
    sys.exit(bool(bad))


if __name__ == '__main__':
    main()
