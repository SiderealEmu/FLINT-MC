#!/usr/bin/env python3
"""Write src/assets/old_blocks.z: what blocks and items of older versions are called today, for buildings
saved by other programs (src/world/building/old.rs). Everything comes from vanilla's own upgrade of
saved data (tools/OldBlocks.java) and from what each version had.

usage: gen_old_blocks.py path/to/minecraft-data/data 'class path of the server and its libraries'

Lines, names without `minecraft:`, properties in the order of their names:
  N                 the 4096 blocks of before 1.13 by id * 16 + data, one line each after this one;
                    an empty line is the same as data 0 of that id
  K id|name         the number of an item before 1.8
  D name.data|new   an item before 1.13
  I version|old|new an item up to that version (1.13 to 1.17)
  B version|old|new a block state up to that version (1.12, 1.13 to 1.17)
  R old|new         a block state of an older Bedrock version, and the block of Java it was"""
import itertools, json, os, re, subprocess, sys, tempfile, zlib

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
DATA, CLASSES = sys.argv[1], sys.argv[2]
# The last release of each year's version, as minecraft-data names it, with its data version.
JAVA = [('1.13.2', 1631), ('1.14.4', 1976), ('1.15.2', 2230), ('1.16.2', 2586), ('1.17', 2730)]
# (1.17's Java blocks are what the oldest Bedrock table speaks of; later names stay right.)
BEDROCK_JAVA = 2730


def java(lines, *args):
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(['javac', '-cp', CLASSES, '-d', d, f'{ROOT}/tools/OldBlocks.java'], check=True)
        r = subprocess.run(['java', '-cp', f'{CLASSES}:{d}', 'OldBlocks', *args], input='\n'.join(lines) + '\n', stdout=subprocess.PIPE, check=True, text=True)
    # (Heads of before 1.13: which one it is is kept beside the block.)
    return [l.replace('minecraft:', '').replace('%%FILTER_ME%%', 'skull') for l in r.stdout.split('\n')[:-1]]


def ask(lines):
    out = java(lines)
    assert len(out) == len(lines), (len(out), len(lines))
    return out


def values(p):
    if p['type'] == 'bool':
        return ['true', 'false']
    return p.get('values') or [str(i) for i in range(p['num_values'])]


def state(name, props):
    props = sorted(props)
    return name + ('[' + ','.join(f'{k}={v}' for k, v in props) + ']' if props else '')


def canonical(s):
    name, props = s[:-1].split('[')
    return state(name.removeprefix('minecraft:'), [tuple(p.split('=')) for p in props.split(',') if p])


questions, about = [], []


def question(line, *what):
    questions.append(line)
    about.append(what)


for i in range(4096):
    question(f'N 0 {i}', 'N')
old = json.load(open(f'{DATA}/pc/1.12/items.json')) + json.load(open(f'{DATA}/pc/1.12/blocks.json'))
for name in sorted({i['name'] for i in old}):
    for data in range(16):
        question(f'D 0 minecraft:{name}.{data}', 'D', f'{name}.{data}')
    question(f'I 1451 minecraft:{name}', 'I', 1451, name)
for version, number in JAVA:
    for b in json.load(open(f'{DATA}/pc/{version}/blocks.json')):
        props = b.get('states', [])
        for v in itertools.product(*map(values, props)):
            s = state(b['name'], [(p['name'], x) for p, x in zip(props, v)])
            question(f'B {number} minecraft:{s}', 'B', number, s)
    for i in json.load(open(f'{DATA}/pc/{version}/items.json')):
        question(f'I {number} minecraft:{i["name"]}', 'I', number, i['name'])

def keys(s):
    return re.sub('=[^,\\]]*', '', s)


# (1.12.2 is 1343. Where only values differ, such as which way a fence reaches, vanilla forgets them
# to work them out again; the old ones are right as well.)
changes = {}
for line in java([], 'states'):
    old, new = line.split('|')
    changes['B', old] = [(1343, new if keys(new) != keys(old) else None)]

today = set()
for s in json.load(open(f'{DATA}/bedrock/1.26.70/blockStates.json')):
    today.add(state(s['name'], [(k, str(v['value'])) for k, v in s['states'].items()]))
bedrock = {}
for v in sorted(os.listdir(f'{DATA}/bedrock'), key=lambda v: [int(n) for n in v.split('.')] if v[0].isdigit() else []):
    file = f'{DATA}/bedrock/{v}/blocksB2J.json'
    if os.path.exists(file):
        for b, j in json.load(open(file)).items():
            b = canonical(b)
            # A name of its own that no Java block has says nothing.
            if b not in today and not (canonical(j) == 'air' and b != 'air'):
                bedrock[b] = canonical(j)
for b, j in sorted(bedrock.items()):
    question(f'B {BEDROCK_JAVA} minecraft:{j}', 'R', b)

numbers, items, bedrocks = [], [], []
for line, what, new in zip(questions, about, ask(questions)):
    match what:
        case ['N']:
            numbers.append(new)
        case ['D', name]:
            if new != '-' and new != name[:name.rindex('.')]:
                items.append(f'D {name}|{new}')
        case [kind, version, name]:
            if new != name:
                changes.setdefault((kind, name), []).append((version, new))
            else:
                changes.setdefault((kind, name), []).append((version, None))
        case ['R', b]:
            bedrocks.append(f'R {b}|{new}')
lines = ['N'] + [n if i % 16 == 0 or n != numbers[i // 16 * 16] else '' for i, n in enumerate(numbers)]
lines += [f'K {i["id"]}|{i["name"]}' for i in json.load(open(f'{DATA}/pc/1.12/items.json')) if i['id'] > 255] + items
for (kind, name), all_ in sorted(changes.items()):
    # The last version a change holds for: one line for several.
    for i, (version, new) in enumerate(all_):
        if new is not None and (i + 1 == len(all_) or all_[i + 1][1] != new):
            lines.append(f'{kind} {version}|{name}|{new}')
lines += bedrocks
text = '\n'.join(lines) + '\n'
packed = zlib.compress(text.encode(), 9)
open(f'{ROOT}/src/assets/old_blocks.z', 'wb').write(packed)
kinds = {k: sum(l.startswith(k + ' ') for l in lines) for k in 'DIBR'}
print(f'{kinds}, {len(text)} bytes, {len(packed)} packed')
