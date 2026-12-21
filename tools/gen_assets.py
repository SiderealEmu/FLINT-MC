# Generates Flint's embedded data assets from official/extracted game data.
# Inputs: vanilla 26.4.1 reports + captured config packets, minecraft-data bedrock tables, dragonfly item table.
import json, struct, os, sys, glob
import bedrock_states
import os
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, 'assets')
# Inputs (see README "Regenerating data"):
VAN = os.environ.get('VANILLA_REPORTS', '/tmp/vanilla/gen/reports')     # java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
MD = os.environ.get('MINECRAFT_DATA', '/tmp/ref/minecraft-data/data')  # PrismarineJS/minecraft-data checkout
CAPTURE = os.environ.get('JAVA_CAPTURE', '/tmp/jcap')                  # tools/java_capture.py output from a vanilla server
DRAGONFLY = os.environ.get('DRAGONFLY', '/tmp/ref/dragonfly')          # df-mc/dragonfly checkout (vanilla_items.nbt)

def uvar(n):
    o = bytearray()
    while True:
        b = n & 0x7f; n >>= 7
        if n: o.append(b | 0x80)
        else: o.append(b); return bytes(o)
def zz32(n): return uvar(((n << 1) ^ (n >> 31)) & 0xffffffff)
def string(s): s = s.encode(); return uvar(len(s)) + s

# ---------- Java: config-phase registry + tag packets captured from vanilla 26.4.1 ----------
cap = sorted(glob.glob(CAPTURE + '/*_config_07.bin')) + sorted(glob.glob(CAPTURE + '/*_config_0e.bin'))
blob = bytearray()
for f in cap:
    pid = int(f.rsplit('_', 1)[1].split('.')[0], 16)
    body = uvar(pid) + open(f, 'rb').read()
    blob += uvar(len(body)) + body
open(f'{OUT}/java_config.bin', 'wb').write(blob)
print('java_config.bin', len(cap), 'packets', len(blob), 'bytes')

# ---------- Java block states ----------
jb = json.load(open(f'{VAN}/blocks.json'))
max_state = max(s['id'] for v in jb.values() for s in v['states'])
java_states = [None] * (max_state + 1)  # id -> (name, props)
for name, v in jb.items():
    for s in v['states']:
        java_states[s['id']] = (name, s.get('properties', {}))

# ---------- Bedrock block states (1.26.70) and network hashes ----------
bs = json.load(open(f'{MD}/bedrock/1.26.70/blockStates.json'))
def fnv1a32(data):
    h = 0x811c9dc5
    for b in data:
        h ^= b; h = (h * 0x01000193) & 0xffffffff
    return h
def le_str(s): s = s.encode(); return struct.pack('<H', len(s)) + s
def bedrock_hash(name, states):
    if name == 'minecraft:unknown': return 0xfffffffe
    d = bytearray(b'\x0a\x00\x00')
    d += b'\x08' + le_str('name') + le_str(name)
    d += b'\x0a' + le_str('states')
    for k in sorted(states):
        t, v = states[k]['type'], states[k]['value']
        if t == 'string': d += b'\x08' + le_str(k) + le_str(v)
        elif t == 'byte': d += b'\x01' + le_str(k) + struct.pack('<b', int(v))
        elif t == 'short': d += b'\x02' + le_str(k) + struct.pack('<h', int(v))
        elif t == 'int': d += b'\x03' + le_str(k) + struct.pack('<i', int(v))
        else: raise Exception(t)
    d += b'\x00\x00'
    return fnv1a32(d)
by_name = {}
for e in bs:
    n = e['name'] if ':' in e['name'] else 'minecraft:' + e['name']
    by_name.setdefault(n, []).append(e['states'])
def bval_ok(v, want):
    val = v['value']
    if v['type'] == 'byte':
        if want in ('true', 'false'): return (int(val) != 0) == (want == 'true')
    return str(val) == want

j2b = json.load(open(f'{MD}/bedrock/1.26.30/blocksJ2B.json'))
def parse_state(s):
    name, rest = s.split('[', 1)
    props = {}
    rest = rest.rstrip(']')
    if rest:
        for kv in rest.split(','):
            k, v = kv.split('=', 1); props[k] = v
    return name, props
def java_key(name, props):
    return name + '[' + ','.join(f'{k}={v}' for k, v in props.items()) + ']'
fallback = bedrock_hash('minecraft:info_update', {})
def with_states(states, over):
    """The palette entry `states` with some values changed."""
    out = {k: dict(v) for k, v in states.items()}
    for k, v in over.items():
        out[k]['value'] = int(v) if out[k]['type'] == 'byte' else v
    return out
mapped = 0; table = []
cache = {}
for sid, (name, props) in enumerate(java_states):
    target = j2b.get(java_key(name, props))
    if not target and (like := bedrock_states.sibling(name.split(':')[1], props)):
        other, a, b = like
        target = j2b.get(java_key('minecraft:' + other, props))
        if target:
            bname, rest = target.split('[', 1)
            target = bname.replace(a, b) + '[' + rest
    renamed, over = bedrock_states.states(name.split(':')[1], props)
    if renamed:
        target = renamed + '[]'
    h = None
    if target:
        bname, bprops = parse_state(target)
        # Mojang's Bedrock server (1.26.71) keeps suspicious sand and gravel "hanging" also
        # when they rest on a block (seen in bedrock_diff's brush script).
        if bname in ('minecraft:suspicious_sand', 'minecraft:suspicious_gravel'):
            bprops['hanging'] = 'true'
        cands = by_name.get(bname, [])
        best = None
        for st in cands:
            ok = all(bval_ok(st[k], v) for k, v in bprops.items() if k in st)
            if ok: best = st; break
        if best is not None:
            h = bedrock_hash(bname, with_states(best, over)); mapped += 1
    if h is None:
        cands = by_name.get(name)
        h = bedrock_hash(name, cands[0]) if cands else fallback
    table.append(h)
open(f'{OUT}/java_to_bedrock_blocks.bin', 'wb').write(b''.join(struct.pack('<I', h) for h in table))
print('block map', len(table), 'states, exact', mapped)

# ---------- Bedrock item registry packet body (from dragonfly's vanilla_items.nbt, raw NBT copied) ----------
class R:
    def __init__(s, b): s.b = b; s.i = 0
    def u8(s): v = s.b[s.i]; s.i += 1; return v
    def uvar(s):
        r = 0; sh = 0
        while True:
            c = s.u8(); r |= (c & 0x7f) << sh; sh += 7
            if not c & 0x80: return r
    def zz(s): v = s.uvar(); return (v >> 1) ^ -(v & 1)
    def string(s): n = s.uvar(); v = s.b[s.i:s.i+n].decode(); s.i += n; return v
    def skip(s, t):
        if t == 1: s.i += 1
        elif t == 2: s.i += 2
        elif t in (3, 4): s.uvar()
        elif t == 5: s.i += 4
        elif t == 6: s.i += 8
        elif t == 7: n = s.zz(); s.i += n
        elif t == 8: s.string()
        elif t == 9:
            et = s.u8(); n = s.zz()
            for _ in range(n): s.skip(et)
        elif t == 10:
            while True:
                et = s.u8()
                if et == 0: return
                s.string(); s.skip(et)
        elif t == 11:
            n = s.zz()
            for _ in range(n): s.uvar()
        else: raise Exception(t)
    def val(s, t):
        if t == 1: v = s.b[s.i]; s.i += 1; return v
        if t == 3: return s.zz()
        if t == 8: return s.string()
        st = s.i; s.skip(t); return ('raw', s.b[st:s.i])
raw = open(DRAGONFLY + '/server/world/vanilla_items.nbt', 'rb').read()
r = R(raw); assert r.u8() == 10; r.string()
items = []
while True:
    t = r.u8()
    if t == 0: break
    name = r.string(); assert t == 10
    entry = {}
    while True:
        et = r.u8()
        if et == 0: break
        k = r.string(); entry[k] = r.val(et)
    items.append((name, entry))
items.sort(key=lambda x: x[0])
body = bytearray(uvar(len(items)))
item_ids = {}
for name, e in items:
    data = e.get('data')
    payload = data[1] if data else b'\x00'
    body += string(name) + struct.pack('<h', e['runtime_id']) + bytes([1 if e['component_based'] else 0]) + zz32(e['version'])
    body += b'\x0a\x00' + payload
    item_ids[name] = e['runtime_id']
open(f'{OUT}/bedrock_item_registry.bin', 'wb').write(body)
print('bedrock items', len(items), len(body), 'bytes')

# ---------- Generated Rust constants ----------
def jdef(name):
    v = jb[name]
    return [s['id'] for s in v['states'] if s.get('default')][0]
consts = {
    'AIR': jdef('minecraft:air'), 'STONE': jdef('minecraft:stone'), 'DIRT': jdef('minecraft:dirt'),
    'GRASS_BLOCK': jdef('minecraft:grass_block'), 'BEDROCK': jdef('minecraft:bedrock'),
}
reg = json.load(open(f'{VAN}/registries.json'))
reg_all = reg
ent = reg['minecraft:entity_type']['entries']
blk = reg['minecraft:block']['entries']
itm = reg['minecraft:item']['entries']
with open(os.path.join(ROOT, 'src/data/generated.rs'), 'w') as f:
    f.write('// @generated by tools/gen_assets.py from vanilla 26.4.1 data reports. Do not edit.\n')
    for k, v in consts.items(): f.write(f'pub const {k}: u16 = {v};\n')
    f.write(f'pub const JAVA_STATE_COUNT: usize = {len(table)};\n')
    f.write(f"pub const ENTITY_PLAYER: i32 = {ent['minecraft:player']['protocol_id']};\n")
    f.write(f"pub const BEDROCK_SHIELD_ID: i16 = {item_ids['minecraft:shield']};\n")
    f.write(f"pub const BEDROCK_STATE_AIR: u32 = {bedrock_hash('minecraft:air', {})};\n")
    # item -> default block state for placing blocks (Java)
    pairs = []
    for iname, iv in itm.items():
        if iname in jb: pairs.append((iv['protocol_id'], jdef(iname)))
    pairs.sort()
    f.write('/// (java item id, default java block state) for items that place a block of the same name.\n')
    f.write('pub static ITEM_TO_BLOCK: &[(u32, u16)] = &[' + ','.join(f'({a},{b})' for a, b in pairs) + '];\n')
    def names_by_id(reg):
        e = reg_all[reg]['entries']
        out = [None] * (max(v['protocol_id'] for v in e.values()) + 1)
        for k, v in e.items(): out[v['protocol_id']] = k.removeprefix('minecraft:')
        return out
    f.write('/// block_entity_type registry, indexed by network id.\n')
    f.write('pub static BLOCK_ENTITY_TYPES: &[&str] = &[' + ','.join(f'"{n}"' for n in names_by_id('minecraft:block_entity_type')) + '];\n')
    f.write('/// item registry, indexed by network id.\n')
    f.write('pub static ITEM_NAMES: &[&str] = &[' + ','.join(f'"{n}"' for n in names_by_id('minecraft:item')) + '];\n')
    f.write(f"pub const WATER: u16 = {jdef('minecraft:water')};\n")
    f.write(f"pub const LAVA: u16 = {jdef('minecraft:lava')};\n")
    f.write(f"pub const DATA_VERSION: i32 = {json.load(open(VAN + '/../../version.json'))['world_version'] if os.path.exists(VAN + '/../../version.json') else 5141};\n")
print('generated.rs written')

# ---------- Block state registry (names + properties), for world files and commands ----------
import itertools
blk_out = bytearray(struct.pack('<H', len(jb)))
for name, v in jb.items():
    props = v.get('properties', {})
    states = v['states']
    base = min(s['id'] for s in states)
    default = [s['id'] for s in states if s.get('default')][0]
    def fits(keys):
        for s in states:
            idx = 0
            for k in keys:
                vals = props[k]; idx = idx * len(vals) + vals.index(s['properties'][k])
            if base + idx != s['id']: return False
        return True
    order = list(props.keys())
    if not fits(order):
        order = next(list(p) for p in itertools.permutations(order) if fits(list(p)))
    n = name.removeprefix('minecraft:').encode()
    blk_out += bytes([len(n)]) + n + struct.pack('<HH', base, default) + bytes([len(order)])
    for k in order:
        kb = k.encode(); blk_out += bytes([len(kb)]) + kb + bytes([len(props[k])])
        for val in props[k]:
            vb = val.encode(); blk_out += bytes([len(vb)]) + vb
open(f'{OUT}/blocks.bin', 'wb').write(blk_out)
print('blocks.bin', len(jb), 'blocks', len(blk_out), 'bytes')

# ---------- Biomes: Java network order (from the captured registry_data) + Bedrock ids ----------
import re
def rd_var(b, i):
    r = 0; s = 0
    while True:
        c = b[i]; i += 1; r |= (c & 0x7f) << s; s += 7
        if not c & 0x80: return r, i
def rd_str(b, i):
    n, i = rd_var(b, i); return b[i:i+n].decode(), i + n
java_biomes = None
for f in sorted(glob.glob(CAPTURE + '/*_config_07.bin')):
    d = open(f, 'rb').read()
    reg, i = rd_str(d, 0)
    if reg != 'minecraft:worldgen/biome': continue
    n, i = rd_var(d, i)
    java_biomes = []
    for _ in range(n):
        e, i = rd_str(d, i)
        has = d[i]; i += 1
        assert not has, 'expected known-pack entries without data'
        java_biomes.append(e.removeprefix('minecraft:'))
assert java_biomes, 'biome registry not found in capture'
bedrock_ids = {}
for f in glob.glob(DRAGONFLY + '/server/world/biome/*.go'):
    src = open(f).read()
    # dragonfly's Go type names follow the Java ids (Badlands -> badlands); String() is the Bedrock name.
    for ty, bid in re.findall(r'func \((\w+)\) EncodeBiome\(\) int \{\s*return (\d+)', src):
        snake = re.sub(r'(?<!^)(?=[A-Z])', '_', ty).lower()
        bedrock_ids[snake] = int(bid)
# Java ids whose dragonfly type has an older name.
for j, alias in {'the_end': 'end', 'end_barrens': 'end', 'end_highlands': 'end', 'end_midlands': 'end',
                 'small_end_islands': 'end', 'sparse_jungle': 'jungle_edge', 'wooded_badlands': 'wooded_badlands_plateau'}.items():
    if alias in bedrock_ids: bedrock_ids.setdefault(j, bedrock_ids[alias])
bio_out = bytearray(struct.pack('<H', len(java_biomes)))
for b_ in java_biomes:
    nb = b_.encode()
    bio_out += bytes([len(nb)]) + nb + struct.pack('<h', bedrock_ids.get(b_, 1))
open(f'{OUT}/biomes.bin', 'wb').write(bio_out)
print('biomes.bin', len(java_biomes), 'biomes;', sum(1 for b_ in java_biomes if b_ in bedrock_ids), 'with Bedrock ids')
