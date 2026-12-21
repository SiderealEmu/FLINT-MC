#!/usr/bin/env python3
"""Writes src/data/interact_gen.rs: small tables the block interaction features need
(vanilla 26.4.1): what a composter takes, what each potted plant is on Bedrock, and which
song each music disc plays.

usage: tools/gen_interact.py

Inputs (environment variables, see README "Regenerating data"):
  VANILLA_REPORTS  java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
  VANILLA_DATA     the data/minecraft folder of the inner server jar
  MINECRAFT_DATA   a PrismarineJS/minecraft-data checkout's data folder (Bedrock block states)
"""
import json
import os

VAN = os.environ.get('VANILLA_REPORTS', '/tmp/gen/out/reports')
DATA = os.environ.get('VANILLA_DATA', '/tmp/vjar/data/data/minecraft')
MD = os.environ.get('MINECRAFT_DATA', '/tmp/ref/minecraft-data/data')


def bare(name):
    return name.removeprefix('minecraft:')


# ---------- composter: item -> chance in percent that one adds a layer ----------
def layer_chance(provider):
    """A `compostable/*` provider as a percentage: a constant 1, or a weighted list of 1
    and 0 (with the rule, the same in all of them, that an empty composter always fills)."""
    if provider == 1:
        return 100
    assert provider['type'] == 'minecraft:number_dispatcher', provider
    case = provider['cases']
    assert len(case) == 1 and case[0]['value'] == 1 and case[0]['condition']['state'] == {'level': '0'}, case
    dist = provider['default']['distribution']
    total = sum(e['weight'] for e in dist)
    ones = sum(e['weight'] for e in dist if e['data'] == 1)
    assert all(e['data'] in (0, 1) for e in dist) and ones * 100 % total == 0, dist
    return ones * 100 // total


chances = {}
compost = []
discs = []
folder = os.path.join(VAN, 'minecraft/components/item')
for f in sorted(os.listdir(folder)):
    components = json.load(open(os.path.join(folder, f)))['components']
    # ---------- jukebox: item -> the song it plays (`jukebox_playable`) ----------
    if 'minecraft:jukebox_playable' in components:
        discs.append((f[:-5], bare(components['minecraft:jukebox_playable'])))
    comp = components.get('minecraft:compostable')
    if comp is None:
        continue
    ref = bare(comp['layers'])
    if ref not in chances:
        chances[ref] = layer_chance(json.load(open(os.path.join(DATA, 'context_int_provider', ref + '.json'))))
    compost.append((f[:-5], chances[ref]))

# ---------- flower pots: potted block -> plant item, and the plant's Bedrock block ----------
blocks = json.load(open(os.path.join(VAN, 'blocks.json')))
j2b = json.load(open(os.path.join(MD, 'bedrock/1.26.30/blocksJ2B.json')))
by_name = {}
for e in json.load(open(os.path.join(MD, 'bedrock/1.26.70/blockStates.json'))):
    n = e['name'] if ':' in e['name'] else 'minecraft:' + e['name']
    by_name.setdefault(n, []).append(e['states'])


def parse_state(s):
    name, rest = s.split('[', 1)
    props = {}
    rest = rest.rstrip(']')
    if rest:
        for kv in rest.split(','):
            k, v = kv.split('=', 1)
            props[k] = v
    return name, props


def value_matches(v, want):
    if v['type'] == 'byte' and want in ('true', 'false'):
        return (int(v['value']) != 0) == (want == 'true')
    return str(v['value']) == want


def bedrock_block(java_name):
    """The Bedrock block (name, states) of a Java block's default state."""
    b = blocks[java_name]
    props = next(s for s in b['states'] if s.get('default')).get('properties', {})
    key = java_name + '[' + ','.join(f'{k}={v}' for k, v in props.items()) + ']'
    if key not in j2b:
        # Newer than the mapping table: the block of the same name if Bedrock has one, else
        # none (the pot then shows empty on Bedrock).
        same = by_name.get(java_name)
        return (java_name, same[0]) if same else ('', {})
    name, want = parse_state(j2b[key])
    for st in by_name[name]:
        if all(value_matches(st[k], v) for k, v in want.items() if k in st):
            return name, st
    raise Exception(f'no Bedrock state for {key}')


def rust_value(v):
    t, val = v['type'], v['value']
    if t == 'string':
        return f'Bv::S("{val}")'
    if t == 'byte':
        return f'Bv::B({int(val)})'
    if t == 'int':
        return f'Bv::I({int(val)})'
    raise Exception(t)


potted = []
for name in sorted(blocks):
    # Every potted plant drops the pot and the plant; no other block is called potted_*.
    if not name.startswith('minecraft:potted_'):
        continue
    table = json.load(open(os.path.join(DATA, 'loot_table/blocks', bare(name) + '.json')))
    items = [e['name'] for p in table['pools'] for e in p['entries'] if e['name'] != 'minecraft:flower_pot']
    assert len(items) == 1, (name, items)
    # The plant item places the plant block of the same name.
    assert items[0] in blocks, items
    bname, states = bedrock_block(items[0])
    potted.append((bare(name), bare(items[0]), bname, states))

out = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'src/data/interact_gen.rs')
with open(out, 'w') as o:
    o.write('// Generated by tools/gen_interact.py from the vanilla 26.4.1 reports and data pack and the\n')
    o.write('// Bedrock 1.26.70 block states. Do not edit.\n\n')
    o.write('/// A Bedrock block state value.\n')
    o.write('#[derive(Clone, Copy, Debug, PartialEq)]\n')
    o.write('pub enum Bv {\n    B(i8),\n    I(i32),\n    S(&\'static str),\n}\n\n')
    o.write('/// Items a composter takes (the `compostable` item component): the chance in percent that\n')
    o.write('/// one adds a layer. An empty composter always takes its first layer.\n')
    o.write('pub static COMPOSTABLE: &[(&str, u8)] = &[\n')
    for name, chance in compost:
        o.write(f'    ("{name}", {chance}),\n')
    o.write('];\n\n')
    o.write('/// Potted plants: (potted block, plant item, the plant as a Bedrock block, its states).\n')
    o.write('#[allow(clippy::type_complexity)]\n')
    o.write('pub static POTTED: &[(&str, &str, &str, &[(&str, Bv)])] = &[\n')
    for block, item, bname, states in potted:
        st = ', '.join(f'("{k}", {rust_value(states[k])})' for k in sorted(states))
        o.write(f'    ("{block}", "{item}", "{bname}", &[{st}]),\n')
    o.write('];\n\n')
    o.write('/// Items a jukebox plays (the `jukebox_playable` item component): (item, song).\n')
    o.write('pub static DISCS: &[(&str, &str)] = &[\n')
    for item, song in discs:
        o.write(f'    ("{item}", "{song}"),\n')
    o.write('];\n')
print(f'{len(compost)} compostable items, {len(potted)} potted plants, {len(discs)} discs')
