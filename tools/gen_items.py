# Generates Flint's item, tag and data-pack assets.
#
# Outputs:
#   src/data/items_gen.rs   static item table (stack size, durability, food, tools, armor, Bedrock ids)
#   assets/tags.bin         block and item tags, fully resolved
#   assets/block_extra.bin  per-block friction, speed/jump factors, blast resistance, class
#   assets/datapack.bin     vanilla data-pack JSON (loot tables, predicates, recipes, enchantments...),
#                           minified and deflated file by file so each is inflated only when used
#   assets/bedrock_creative.bin  Bedrock creative inventory: groups and entries in vanilla's order
#
# Inputs (environment variables, see README "Regenerating data"):
#   VANILLA_REPORTS  java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
#   VANILLA_DATA     the data/ folder of the inner server jar (META-INF/versions/<v>/server-<v>.jar)
#   VANILLA_LANG     assets/minecraft/lang/en_us.json from the same jar
#   EXTRACT_FACTS    facts.jsonl written by tools/extractor (second argument)
#   GEYSER_MAPPINGS  a GeyserMC/mappings checkout (MIT), for Java -> Bedrock item ids
#   DRAGONFLY        a df-mc/dragonfly checkout (MIT), for the Bedrock creative inventory layout
#
# Also writes assets/bedrock_creative.bin: the Bedrock creative inventory (groups and items, in
# vanilla Bedrock's order) as Java items, so creative picks become ordinary Java item stacks.
import json, os, struct, glob, zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, 'assets')
VAN = os.environ.get('VANILLA_REPORTS', '/tmp/gen/out/reports')
DATA = os.environ.get('VANILLA_DATA', '/tmp/vjar/data/data/minecraft')
FACTS = os.environ.get('EXTRACT_FACTS', '/tmp/ext/facts.jsonl')
GEYSER = os.environ.get('GEYSER_MAPPINGS', '/tmp/ref/geyser-mappings')
DRAGONFLY = os.environ.get('DRAGONFLY', '/tmp/ref/df/github.com/df-mc/dragonfly@v0.11.6')

def uvar(n):
    o = bytearray()
    while True:
        b = n & 0x7f; n >>= 7
        if n: o.append(b | 0x80)
        else: o.append(b); return bytes(o)
def s8(s): b = s.encode(); assert len(b) < 256; return bytes([len(b)]) + b
def s16(s): b = s.encode(); return struct.pack('<H', len(b)) + b
def strip(n): return n.removeprefix('minecraft:')

reg = json.load(open(f'{VAN}/registries.json'))
items_reg = sorted(reg['minecraft:item']['entries'].items(), key=lambda kv: kv[1]['protocol_id'])
blocks_json = json.load(open(f'{VAN}/blocks.json'))
block_index = {strip(n): i for i, n in enumerate(blocks_json)}  # Flint's block order (blocks.bin)
facts = [json.loads(l) for l in open(FACTS)]
item_facts = {f['name']: f for f in facts if 'item' in f}
block_facts = {f['name']: f for f in facts if 'block' in f}

# ---------- Tags ----------
def load_tags(kind):
    raw = {}
    base = f'{DATA}/tags/{kind}/'
    for f in glob.glob(base + '**/*.json', recursive=True):
        raw[f[len(base):-5]] = json.load(open(f))['values']
    done = {}
    def resolve(name, stack=()):
        if name in done: return done[name]
        out = []
        for v in raw.get(name, []):
            opt = False
            if isinstance(v, dict): v, opt = v['id'], not v.get('required', True)
            if v.startswith('#'):
                t = strip(v[1:])
                if t in raw and t not in stack: out += resolve(t, stack + (name,))
                elif not opt: raise SystemExit(f'{kind} tag {name}: unknown tag {v}')
            else:
                out.append(strip(v))
        done[name] = list(dict.fromkeys(out))
        return done[name]
    return {n: resolve(n) for n in sorted(raw)}

block_tags = load_tags('block')
item_tags = load_tags('item')
item_index = {strip(k): v['protocol_id'] for k, v in items_reg}
tag_out = bytearray()
for tags, index in ((block_tags, block_index), (item_tags, item_index)):
    tag_out += struct.pack('<H', len(tags))
    for name, members in tags.items():
        ids = [index[m] for m in members if m in index]
        tag_out += s8(name) + struct.pack('<H', len(ids)) + b''.join(struct.pack('<H', i) for i in ids)
open(f'{OUT}/tags.bin', 'wb').write(tag_out)
block_tag_id = {n: i for i, n in enumerate(block_tags)}
item_tag_id = {n: i for i, n in enumerate(item_tags)}
print('tags.bin', len(block_tags), 'block tags,', len(item_tags), 'item tags,', len(tag_out), 'bytes')

# ---------- Per-block extras ----------
ext = bytearray(struct.pack('<H', len(blocks_json)))
for n in blocks_json:
    f = block_facts[strip(n)]
    ext += struct.pack('<ffff', f['friction'], f['speed'], f['jump'], f['resistance']) + s8(f['class']) + s8(f['loot'])
open(f'{OUT}/block_extra.bin', 'wb').write(ext)
print('block_extra.bin', len(ext), 'bytes')

# ---------- Data pack ----------
# Everything except structure templates and tags (block and item tags are resolved above;
# enchantment, banner pattern, instrument, worldgen and block tags are kept as files; block
# tags as files too, for the few places that need a tag's order).
SKIP = ('structure/', 'tags/', 'datapacks/')
files = []
for f in sorted(glob.glob(DATA + '/**/*.json', recursive=True)):
    rel = f[len(DATA) + 1:-5]
    if rel.startswith(SKIP) and not rel.startswith(('tags/enchantment/', 'tags/banner_pattern/', 'tags/instrument/', 'tags/worldgen/', 'tags/block/')): continue
    files.append((rel, json.dumps(json.load(open(f)), separators=(',', ':')).encode()))
index = bytearray(struct.pack('<I', len(files)))
body = bytearray()
for rel, js in files:
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    z = c.compress(js) + c.flush()
    index += s16(rel) + struct.pack('<III', len(body), len(z), len(js))
    body += z
open(f'{OUT}/datapack.bin', 'wb').write(struct.pack('<I', len(index)) + index + body)
print('datapack.bin', len(files), 'files,', sum(len(j) for _, j in files), 'bytes JSON ->', len(index) + len(body), 'bytes')

# ---------- Bedrock item runtime ids (from the ItemRegistry packet Flint sends) ----------
class R:
    def __init__(s, b): s.b = b; s.i = 0
    def u8(s): v = s.b[s.i]; s.i += 1; return v
    def uv(s):
        r = sh = 0
        while True:
            c = s.u8(); r |= (c & 0x7f) << sh; sh += 7
            if not c & 0x80: return r
    def zz(s): v = s.uv(); return (v >> 1) ^ -(v & 1)
    def st(s): n = s.uv(); v = s.b[s.i:s.i + n].decode(); s.i += n; return v
    def nbt(s, t):  # network NBT: skip a value of tag type t
        if t in (1,): s.i += 1
        elif t == 2: s.i += 2
        elif t == 3: s.zz()
        elif t == 4: s.uv()
        elif t == 5: s.i += 4
        elif t == 6: s.i += 8
        elif t == 7: s.i += s.zz()
        elif t == 8: s.st()
        elif t == 9:
            et = s.u8(); n = s.zz()
            for _ in range(n): s.nbt(et)
        elif t == 10:
            while True:
                et = s.u8()
                if et == 0: break
                s.st(); s.nbt(et)
        elif t == 11:
            for _ in range(s.zz()): s.zz()
        elif t == 12:
            for _ in range(s.zz()): s.uv()
        else: raise ValueError(t)
r = R(open(f'{OUT}/bedrock_item_registry.bin', 'rb').read())
bedrock_ids = {}
for _ in range(r.uv()):
    name = r.st(); rid = struct.unpack('<h', r.b[r.i:r.i + 2])[0]; r.i += 2
    r.u8(); r.zz()
    t = r.u8(); r.st(); r.nbt(t)
    bedrock_ids[name] = rid
geyser = json.load(open(f'{GEYSER}/items.json'))
# Dragonfly's creative_items.nbt is network little-endian NBT: {groups: [...], items: [...]}.
class LR(R):
    def i16(s): v = struct.unpack('<h', s.b[s.i:s.i + 2])[0]; s.i += 2; return v
    def val(s, t):
        if t == 1: v = s.b[s.i]; s.i += 1; return v - 256 if v > 127 else v
        if t == 2: return s.i16()
        if t in (3, 4): return s.zz()
        if t == 5: v = struct.unpack('<f', s.b[s.i:s.i + 4])[0]; s.i += 4; return v
        if t == 6: v = struct.unpack('<d', s.b[s.i:s.i + 8])[0]; s.i += 8; return v
        if t == 7: n = s.zz(); v = s.b[s.i:s.i + n]; s.i += n; return v
        if t == 8: return s.st()
        if t == 9: et = s.u8(); return [s.val(et) for _ in range(s.zz())]
        if t == 10:
            d = {}
            while True:
                et = s.u8()
                if et == 0: return d
                k = s.st(); d[k] = s.val(et)
        if t == 11: return [s.zz() for _ in range(s.zz())]
        raise ValueError(t)
cr = LR(open(f'{DRAGONFLY}/server/item/creative/creative_items.nbt', 'rb').read())
assert cr.u8() == 10; cr.st()
creative = cr.val(10)
# Geyser's bedrock_data is the pre-flattening meta for most blocks (spruce_planks = 1); current Bedrock
# only keeps meta variants for the items its creative inventory lists with a meta.
META_VARIANT = {e['name'] for e in creative['items'] if e.get('meta')}

# ---------- Item table ----------
SLOTS = {'mainhand': 1, 'offhand': 2, 'feet': 3, 'legs': 4, 'chest': 5, 'head': 6, 'body': 7, 'saddle': 8}
ANIM = {'none': 0, 'eat': 1, 'drink': 2, 'block': 3, 'bow': 4, 'trident': 5, 'crossbow': 6, 'spyglass': 7,
        'toot_horn': 8, 'brush': 9, 'bundle': 10, 'spear': 11}
def rs(s): return json.dumps(s)
def f32(v): return repr(float(v)) if v == v and abs(v) < 1e30 else 'f32::MAX'

def block_set(b):
    if isinstance(b, list):
        return 'BlockSet::Blocks(&[' + ','.join(str(block_index[strip(x)]) for x in b) + '])'
    if b.startswith('#'):
        return f'BlockSet::Tag({block_tag_id[strip(b[1:])]})'
    return f'BlockSet::Blocks(&[{block_index[strip(b)]}])'

def provider(kind, ref, fast):
    """Evaluates a context_int_provider / context_float_provider (the cooking ones) for a furnace
    (fast=False) or a smoker / blast furnace (fast=True, the `block/fast_cooking` predicate)."""
    if isinstance(ref, str):
        return provider(kind, json.load(open(f'{DATA}/{kind}/{strip(ref)}.json')), fast)
    if isinstance(ref, (int, float)):
        return ref
    t = strip(ref['type'])
    if t == 'div':
        return provider(kind, ref['left'], fast) // provider(kind, ref['right'], fast)
    if t == 'conditional':
        assert ref['condition'] == 'minecraft:block/fast_cooking', ref
        return provider(kind, ref['on_true' if fast else 'on_false'], fast)
    raise ValueError(f'unknown provider {ref}')

def fuel_of(c):
    f = c.get('minecraft:cooking_fuel')
    if not f:
        return '[0, 0]', '[1.0, 1.0]'
    t = [provider('context_int_provider', f['burn_time'], x) for x in (False, True)]
    v = [provider('context_float_provider', f.get('speed_multiplier', 1.0), x) for x in (False, True)]
    return f'[{t[0]}, {t[1]}]', f'[{f32(v[0])}, {f32(v[1])}]'

def brew_fuel_of(c):
    f = c.get('minecraft:brewing_fuel')
    if not f:
        return '0', '1.0'
    return str(provider('context_int_provider', f['uses'], False)), f32(provider('context_float_provider', f.get('speed_multiplier', 1.0), False))

# English names (the server jar's en_us.json), for comparisons like the anvil's "unchanged name".
LANG = os.environ.get('VANILLA_LANG', '/tmp/vjar/lang/en_us.json')
lang = json.load(open(LANG))
missing_bedrock = []
rows = []
for key, v in items_reg:
    name = strip(key)
    c = json.load(open(f'{VAN}/minecraft/components/item/{name}.json'))['components']
    fct = item_facts[name]
    food = c.get('minecraft:food')
    cons = c.get('minecraft:consumable')
    dmg = spd = armor = tough = kres = 0.0
    for m in c.get('minecraft:attribute_modifiers', []):
        t, a = strip(m['type']), m['amount']
        if m.get('operation', 'add_value') != 'add_value': continue
        if t == 'attack_damage' and m.get('slot') == 'mainhand': dmg += a
        elif t == 'attack_speed' and m.get('slot') == 'mainhand': spd += a
        elif t == 'armor': armor += a
        elif t == 'armor_toughness': tough += a
        elif t == 'knockback_resistance': kres += a
    eq = c.get('minecraft:equippable')
    tool = c.get('minecraft:tool')
    if tool:
        rules = ','.join(
            f"ToolRule {{ blocks: {block_set(r_['blocks'])}, speed: {f32(r_['speed']) if 'speed' in r_ else '-1.0'}, "
            f"correct: {'1' if r_.get('correct_for_drops') is True else ('0' if r_.get('correct_for_drops') is False else '2')} }}"
            for r_ in tool.get('rules', []))
        tool_s = (f"Some(&Tool {{ default_speed: {f32(tool.get('default_mining_speed', 1.0))}, "
                  f"damage_per_block: {tool.get('damage_per_block', 1)}, rules: &[{rules}] }})")
    else:
        tool_s = 'None'
    rem = c.get('minecraft:use_remainder')
    g = geyser.get(key)
    if g:
        bid = g['bedrock_identifier']
        bmeta = g.get('bedrock_data', 0) if bid in META_VARIANT else 0
    else:
        bid, bmeta = key, 0
    if bid not in bedrock_ids:
        missing_bedrock.append(name); bid, bmeta = 'minecraft:info_update', 0
    fuel, fuel_speed = fuel_of(c)
    brew_uses, brew_speed = brew_fuel_of(c)
    rows.append(
        f"    ItemInfo {{ name: {rs(name)}, class: {rs(fct['class'])}, max_stack: {c.get('minecraft:max_stack_size', 64)}, "
        f"max_damage: {c.get('minecraft:max_damage', 0)}, block: {fct['block'] if fct['block'] >= 0 else 'NONE'}, "
        f"wall_block: {fct['wall'] if fct['wall'] >= 0 else 'NONE'}, "
        f"food: {'Some(Food { nutrition: %d, saturation: %s, always: %s })' % (food['nutrition'], f32(food['saturation']), 'true' if food.get('can_always_eat') else 'false') if food else 'None'}, "
        f"consume_ticks: {round(cons.get('consume_seconds', 1.6) * 20) if cons is not None else 0}, "
        f"use_anim: {ANIM.get(cons.get('animation', 'eat'), 0) if cons is not None else 0}, "
        f"on_consume: {rs(json.dumps(cons.get('on_consume_effects', []), separators=(',', ':'))) if cons is not None and cons.get('on_consume_effects') else '\"\"'}, "
        f"attack_damage: {f32(dmg)}, attack_speed: {f32(spd)}, armor: {f32(armor)}, toughness: {f32(tough)}, "
        f"knockback_resistance: {f32(kres)}, equip_slot: {SLOTS.get(eq['slot'], 0) if eq else 0}, "
        f"enchantable: {c.get('minecraft:enchantable', {}).get('value', 0)}, tool: {tool_s}, "
        f"remainder: {rs(strip(rem['id'])) if rem else '\"\"'}, "
        f"fire_resistant: {'true' if c.get('minecraft:damage_resistant', {}).get('types') == '#minecraft:is_fire' else 'false'}, "
        f"weapon_damage: {c['minecraft:weapon'].get('item_damage_per_attack', 1) if 'minecraft:weapon' in c else 0}, "
        f"blocks_attacks: {'true' if 'minecraft:blocks_attacks' in c else 'false'}, "
        f"fuel: {fuel}, fuel_speed: {fuel_speed}, brew_uses: {brew_uses}, brew_speed: {brew_speed}, "
        f"display: {rs(lang.get(c.get('minecraft:item_name', {}).get('translate', ''), name))}, "
        f"repairable: {rs(c['minecraft:repairable']['items'] if isinstance(c['minecraft:repairable']['items'], str) else ' '.join(c['minecraft:repairable']['items'])) if 'minecraft:repairable' in c else '\"\"'}, "
        f"trim_material: {rs(strip(c['minecraft:provides_trim_material'])) if 'minecraft:provides_trim_material' in c else '\"\"'}, "
        f"banner_patterns: {rs(c['minecraft:provides_banner_patterns']) if 'minecraft:provides_banner_patterns' in c else '\"\"'}, "
        f"bedrock_id: {bedrock_ids[bid]}, bedrock_meta: {bmeta}, "
        f"bedrock_block: {'true' if g and g.get('is_block') else 'false'} }},")
with open(os.path.join(ROOT, 'src/data/items_gen.rs'), 'w') as f:
    f.write('// @generated by tools/gen_items.py from vanilla 26.4.1 item components and GeyserMC mappings. Do not edit.\n')
    f.write('use super::items::*;\n\n')
    f.write(f'pub static ITEMS: [ItemInfo; {len(rows)}] = [\n' + '\n'.join(rows) + '\n];\n')
    comps = sorted(reg['minecraft:data_component_type']['entries'].items(), key=lambda kv: kv[1]['protocol_id'])
    f.write('\n/// Data component types, indexed by network id.\n')
    f.write('pub static COMPONENT_TYPES: &[&str] = &[' + ','.join(rs(strip(k)) for k, _ in comps) + '];\n')
    for regname, const, what in (('minecraft:potion', 'POTION_TYPES', 'Potions'), ('minecraft:mob_effect', 'MOB_EFFECTS', 'Mob effects')):
        es = sorted(reg[regname]['entries'].items(), key=lambda kv: kv[1]['protocol_id'])
        f.write(f'\n/// {what}, indexed by network id.\n')
        f.write(f'pub static {const}: &[&str] = &[' + ','.join(rs(strip(k)) for k, _ in es) + '];\n')
    ents = sorted(reg['minecraft:entity_type']['entries'].items(), key=lambda kv: kv[1]['protocol_id'])
    f.write('\n/// Entity types, indexed by network id.\n')
    f.write('pub static ENTITY_TYPES: &[&str] = &[' + ','.join(rs(strip(k)) for k, _ in ents) + '];\n')
print('items_gen.rs', len(rows), 'items;', len(missing_bedrock), 'without a Bedrock item:', missing_bedrock)

# ---------- Bedrock creative inventory ----------

java_ids = {strip(k): v['protocol_id'] for k, v in items_reg}
rev = {}
for key, v in items_reg:
    g = geyser.get(key)
    if g:
        b = g['bedrock_identifier']
        rev.setdefault((b, g.get('bedrock_data', 0) if b in META_VARIANT else 0), strip(key))
# Bedrock potion ids (PotionType) -> Java potion names; 36 (decay) has no Java potion.
BEDROCK_POTIONS = ['water', 'mundane', 'luck', 'thick', 'awkward', 'night_vision', 'long_night_vision', 'invisibility',
    'long_invisibility', 'leaping', 'long_leaping', 'strong_leaping', 'fire_resistance', 'long_fire_resistance',
    'swiftness', 'long_swiftness', 'strong_swiftness', 'slowness', 'long_slowness', 'water_breathing',
    'long_water_breathing', 'healing', 'strong_healing', 'harming', 'strong_harming', 'poison', 'long_poison',
    'strong_poison', 'regeneration', 'long_regeneration', 'strong_regeneration', 'strength', 'long_strength',
    'strong_strength', 'weakness', 'long_weakness', None, 'turtle_master', 'long_turtle_master',
    'strong_turtle_master', 'slow_falling', 'long_slow_falling', 'strong_slowness', 'wind_charged', 'weaving',
    'oozing', 'infested']
BEDROCK_ENCHANTS = ['protection', 'fire_protection', 'feather_falling', 'blast_protection', 'projectile_protection',
    'thorns', 'respiration', 'depth_strider', 'aqua_affinity', 'sharpness', 'smite', 'bane_of_arthropods',
    'knockback', 'fire_aspect', 'looting', 'efficiency', 'silk_touch', 'unbreaking', 'fortune', 'power', 'punch',
    'flame', 'infinity', 'luck_of_the_sea', 'lure', 'frost_walker', 'mending', 'binding_curse', 'vanishing_curse',
    'impaling', 'riptide', 'loyalty', 'channeling', 'multishot', 'piercing', 'quick_charge', 'soul_speed',
    'swift_sneak', 'wind_burst', 'density', 'breach', 'lunge']
GOAT_HORNS = ['ponder_goat_horn', 'sing_goat_horn', 'seek_goat_horn', 'feel_goat_horn', 'admire_goat_horn',
    'call_goat_horn', 'yearn_goat_horn', 'dream_goat_horn']
assert all(os.path.exists(f'{DATA}/enchantment/{e}.json') for e in BEDROCK_ENCHANTS)

def creative_entry(e):
    """(java item, extra kind, extra a, extra b) or None when Java has no such item."""
    name, meta, nbt = e['name'], e.get('meta', 0), e.get('nbt') or {}
    if name in ('minecraft:potion', 'minecraft:splash_potion', 'minecraft:lingering_potion'):
        p = BEDROCK_POTIONS[meta] if meta < len(BEDROCK_POTIONS) else None
        return (strip(name), 2, p, 0) if p else None
    if name == 'minecraft:arrow' and meta > 0:
        p = BEDROCK_POTIONS[meta - 1] if meta - 1 < len(BEDROCK_POTIONS) else None
        return ('tipped_arrow', 2, p, 0) if p else None
    if name == 'minecraft:enchanted_book':
        ench = nbt.get('ench', [])
        if len(ench) != 1 or ench[0]['id'] >= len(BEDROCK_ENCHANTS): return None
        return ('enchanted_book', 1, BEDROCK_ENCHANTS[ench[0]['id']], ench[0]['lvl'])
    if name == 'minecraft:goat_horn':
        return ('goat_horn', 3, GOAT_HORNS[meta], 0) if meta < len(GOAT_HORNS) else None
    if name == 'minecraft:ominous_bottle':
        return ('ominous_bottle', 4, None, meta)
    if nbt == {'Type': 0} or nbt.get('Fireworks', {}).get('Explosions') == []:
        nbt = {}  # a plain banner; a rocket without stars
    if nbt:
        return None  # firework, firework-star and ominous-banner presets
    j = rev.get((name, meta)) or (rev.get((name, 0)) if meta == 0 or e.get('block_properties') is not None else None)
    return (j, 0, None, 0) if j else None

out = bytearray()
groups = creative['groups']
out += struct.pack('<H', len(groups))
for g in groups:
    icon = creative_entry(g['icon']) if g.get('icon', {}).get('name') else None
    out += bytes([g['category']]) + s8(g['name']) + struct.pack('<H', java_ids[icon[0]] if icon else 0xFFFF)
entries, seen, skipped = [], set(), []
for e in creative['items']:
    c = creative_entry(e)
    if not c:
        skipped.append(e['name'] + ':' + str(e.get('meta', 0))); continue
    key = c
    if key in seen: continue
    seen.add(key)
    entries.append((c, e.get('group_index', 0)))
out += struct.pack('<H', len(entries))
for (j, kind, a, b), gi in entries:
    out += struct.pack('<HHB', java_ids[j], gi, kind)
    if kind in (1, 2, 3): out += s8(a)
    if kind in (1, 4): out += bytes([b])
open(f'{OUT}/bedrock_creative.bin', 'wb').write(out)
print('bedrock_creative.bin', len(groups), 'groups,', len(entries), 'items,', len(out), 'bytes; skipped', len(skipped), skipped[:40])

# ---------- Bedrock item tags (for recipe ingredients sent to Bedrock clients) ----------
# One line per tag: "<tag> <item> <item> ...", from Dragonfly's dump of the vanilla tags.
tags_json = json.load(open(f'{DRAGONFLY}/server/item/recipe/item_tags.json'))
lines = [' '.join([t] + sorted(v)) for t, v in sorted(tags_json.items())]
open(f'{OUT}/bedrock_item_tags.txt', 'w').write('\n'.join(lines) + '\n')
print('bedrock_item_tags.txt', len(lines), 'tags')
