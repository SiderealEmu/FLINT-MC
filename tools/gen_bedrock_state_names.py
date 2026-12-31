#!/usr/bin/env python3
"""Write src/assets/bedrock_states.z: the names and properties of the Bedrock blocks that Java's
blocks turn into, for packets that spell a block out (a block pushed by a piston).

usage: gen_bedrock_state_names.py path/to/minecraft-data/data

A line per block: `name|property:type:value,value|...`, properties in the order of their
names. Every combination of the values is a state (checked here)."""
import json, math, os, struct, sys, zlib

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
states = json.load(open(f'{sys.argv[1]}/bedrock/1.26.70/blockStates.json'))
raw = open(f'{ROOT}/src/assets/java_to_bedrock_blocks.bin', 'rb').read()
wanted = set(struct.unpack(f'<{len(raw) // 4}I', raw))


def text(s):
    return struct.pack('<H', len(s)) + s.encode()


def block_hash(name, props):
    d = b'\x0a\0\0\x08' + text('name') + text('minecraft:' + name) + b'\x0a' + text('states')
    for k in sorted(props):
        t, v = props[k]['type'], props[k]['value']
        d += {'string': lambda: b'\x08' + text(k) + text(v), 'byte': lambda: b'\x01' + text(k) + struct.pack('<b', v),
              'int': lambda: b'\x03' + text(k) + struct.pack('<i', v)}[t]()
    h = 0x811c9dc5
    for b in d + b'\0\0':
        h = (h ^ b) * 0x01000193 & 0xffffffff
    return h


blocks, used, found = {}, set(), set()
for s in states:
    blocks.setdefault(s['name'], []).append(s['states'])
    h = block_hash(s['name'], s['states'])
    if h in wanted:
        used.add(s['name'])
        found.add(h)
lines = []
for name in sorted(used):
    props = {}
    for s in blocks[name]:
        for k, v in s.items():
            vals = props.setdefault(k, (v['type'], []))[1]
            if v['value'] not in vals:
                vals.append(v['value'])
    assert math.prod(len(v) for _, v in props.values()) == len(blocks[name]), name
    lines.append('|'.join([name] + [f'{k}:{t[0]}:{",".join(map(str, v))}' for k, (t, v) in sorted(props.items())]))
out = zlib.compress('\n'.join(lines).encode(), 9)
open(f'{ROOT}/src/assets/bedrock_states.z', 'wb').write(out)
print(f'{len(lines)} blocks, {len(out)} bytes, {len(wanted - found)} ids without a name')
