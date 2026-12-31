#!/usr/bin/env python3
# Writes src/assets/item_pictures.txt: which of the game's own pictures shows an item on a button of a
# plugin's form (src/plugin/pictured.rs). Only names of pictures are written down, none is copied.
#
#   <item> <sprite of Java's> <path of Bedrock's, without textures/> [<colour of Java's>]
#
# `i` is short for the picture of an item called as the item is (item/<item> on Java, items/<item> on
# Bedrock), `b` for that of a block (block/<item>, blocks/<item>). An item with `i i` is not listed.
#
# Java shows a picture as a sprite in a line of text: `item/...` out of the atlas of items,
# `block/...` out of that of blocks. An item that is drawn with a model is shown by the side one sees
# in the hand. Bedrock takes a picture by its path.
#
#   python3 tools/gen_item_pictures.py <Minecraft's client.jar> <resource_pack of Mojang's bedrock-samples>
#
# (Of the second it reads blocks.json and textures/{item_texture,terrain_texture,flipbook_textures}.json.) It ends with an error
# if an item has no picture: then a line belongs into BY_HAND.
import collections, json, os, re, struct, sys, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
jar = zipfile.ZipFile(sys.argv[1])
SAMPLES = sys.argv[2]
have = set(jar.namelist())
COLOURS = 'white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black'.split()


def bare(name):
    return name.split(':')[-1]


def read(path):
    return json.loads(jar.read(f'assets/minecraft/{path}.json'))


def loose(path):
    """One of Mojang's files for Bedrock, which have comments."""
    text = open(os.path.join(SAMPLES, path), encoding='utf-8-sig').read()
    text = re.sub(r'("(?:\\.|[^"\\])*")|//[^\n]*|/\*.*?\*/', lambda m: m.group(1) or '', text, flags=re.S)
    return json.loads(re.sub(r',(\s*[}\]])', r'\1', text))


# ---------- Java ----------

def simplest(m):
    """The model that an item has when nothing is special about it, and its colours."""
    kind = bare(m['type'])
    if kind == 'model':
        return bare(m['model']), m.get('tints', [])
    if kind == 'special':
        return None, []
    if kind == 'composite':
        return simplest(m['models'][0])
    if kind == 'condition':
        return simplest(m['on_false'])
    if kind == 'select' and bare(m['property']) == 'display_context':
        in_slot = [c['model'] for c in m['cases'] if 'gui' in c['when']]
        return simplest(in_slot[0] if in_slot else m['fallback'])
    if kind in ('select', 'range_dispatch'):
        return simplest(m['fallback'] if 'fallback' in m else (m.get('cases') or m['entries'])[0]['model'])
    return None, []


def model(name):
    """Its pictures, and its parts."""
    textures, parts, flat = {}, None, False
    while name:
        if name in ('item/generated', 'builtin/generated'):
            flat = True
            break
        m = read(f'models/{name}')
        textures = {**m.get('textures', {}), **textures}
        parts = parts if parts is not None else m.get('elements')
        name = bare(m['parent']) if 'parent' in m else None
    def picture(key):
        while isinstance(key, str) and key.startswith('#'):
            key = textures.get(key[1:])
        return bare(key['sprite'] if isinstance(key, dict) else key) if key else None
    return picture, parts, flat


def colour(tint):
    """What a part is coloured with in a slot."""
    kind = bare(tint['type'])
    if kind == 'constant':
        return tint['value'] & 0xffffff
    if kind == 'grass':
        return 0x7cbd6b
    value = tint.get('default')
    return value & 0xffffff if isinstance(value, int) else None


def java(name):
    m, tints = simplest(read(f'items/{name}')['model'])
    if m is None:
        return None
    picture, parts, flat = model(m)
    if flat:
        sprite, index = picture('#layer0'), 0
    else:
        seen = collections.Counter()
        for part in parts or []:
            (x0, y0, z0), (x1, y1, z1) = part['from'], part['to']
            for side, size in (('north', (x1 - x0) * (y1 - y0)), ('east', (z1 - z0) * (y1 - y0)), ('up', (x1 - x0) * (z1 - z0))):
                if side in part['faces']:
                    f = part['faces'][side]
                    # (What faces us comes first, and what is drawn over something else last.)
                    order = {'north': 0.02, 'east': 0.01, 'up': 0}[side] - (0.005 if 'tintindex' in f else 0)
                    seen[(picture(f['texture']), f.get('tintindex', -1))] = max(seen[(picture(f['texture']), f.get('tintindex', -1))], abs(size) + order)
        if not seen:
            return None
        sprite, index = max(seen, key=lambda k: seen[k])
    tint = colour(tints[index]) if 0 <= index < len(tints) else None
    if sprite is None or not sprite.startswith(('item/', 'block/')) or f'assets/minecraft/textures/{sprite}.png' not in have:
        return None
    return sprite, tint if tint != 0xffffff else None


# ---------- Bedrock ----------

ITEMS, TERRAIN = (loose(f'textures/{kind}_texture.json')['texture_data'] for kind in ('item', 'terrain'))
BLOCKS = loose('blocks.json')


def paths(entry):
    """All the pictures of an entry, in order."""
    t = entry['textures'] if isinstance(entry, dict) and 'textures' in entry else entry
    if isinstance(t, list):
        return [p for e in t for p in paths(e)[:1]]
    if isinstance(t, dict):
        return [t['path']] if 'path' in t else [v['path'] for v in t.get('variations', [])][:1]
    return [t]


# (Only blocks that stand in the world have their pictures in the tables; this is what one holds.)
IN_THE_HAND = {'blocks/grass_side_carried'}
ALL = IN_THE_HAND | {bare(p).removeprefix('textures/') for table in (ITEMS, TERRAIN) for e in table.values() for p in paths(e)}
# A picture that moves is a strip of many, which a button would show all at once.
STRIPS = {bare(e['flipbook_texture']).removeprefix('textures/') for e in loose('textures/flipbook_textures.json')}
BY_END = collections.defaultdict(list)
for p in sorted(ALL):
    BY_END[p.split('/')[-1]].append(p)


class Reader:
    def __init__(self, b): self.b, self.i = b, 0
    def u8(self): self.i += 1; return self.b[self.i - 1]
    def uv(self):
        r = s = 0
        while True:
            c = self.u8(); r |= (c & 127) << s; s += 7
            if c < 128: return r
    def st(self): n = self.uv(); self.i += n; return self.b[self.i - n:self.i].decode()
    def skip(self, t):
        if t == 1: self.i += 1
        elif t == 2: self.i += 2
        elif t in (3, 4): self.uv()
        elif t == 5: self.i += 4
        elif t == 6: self.i += 8
        elif t == 8: self.st()
        elif t in (7, 11, 12):
            n = self.uv() >> 1
            self.i += n if t == 7 else 0
            for _ in range(n if t != 7 else 0): self.uv()
        elif t == 9:
            kind = self.u8()
            for _ in range(self.uv() >> 1): self.skip(kind)
        elif t == 10:
            while (kind := self.u8()):
                self.st(); self.skip(kind)
        else: raise ValueError(t)


r, IDS = Reader(open(f'{ROOT}/src/assets/bedrock_item_registry.bin', 'rb').read()), {}
for _ in range(r.uv()):
    name, number = r.st(), struct.unpack('<h', r.b[r.i:r.i + 2])[0]
    r.i += 3
    r.uv()
    kind = r.u8()
    r.st()
    r.skip(kind)
    IDS[number] = bare(name)


def older(name):
    """What the names of pictures were made of when Bedrock's were drawn."""
    name = name.replace('golden_', 'gold_').replace('wooden_', 'wood_')
    yield name
    first, _, last = name.rpartition('_')
    colour = first.replace('light_gray', 'silver')
    if last == 'egg' and first.endswith('_spawn'):
        yield 'spawn_egg_' + first.removesuffix('_spawn')
    if last == 'map':
        yield 'map_' + first.removeprefix('buried_')
    if last == 'dye':
        yield f'dye_powder_{colour}_new'
        yield f'dye_powder_{colour}'
    if name.startswith('music_disc_'):
        yield 'record_' + name.removeprefix('music_disc_')
    if first:
        yield f'{last}_{first}'
        yield f'{last}_{colour}'
    if first == 'cooked':
        yield f'{last}_cooked'
    yield f'{name}_raw'


def bedrock(name, theirs, meta, sprite):
    """The path for an item, called `theirs` on Bedrock."""
    if sprite and sprite.startswith('item/'):
        for key in (theirs, name):
            if key in ITEMS:
                all = paths(ITEMS[key])
                return all[meta] if meta < len(all) else all[0]
        for end in (name, theirs, sprite.split('/')[-1], *older(name)):
            found = [p for p in BY_END.get(end, []) if p.startswith('items/')]
            if found:
                return found[0]
    for key in (theirs, name):
        t = BLOCKS.get(key, {}).get('carried_textures') or BLOCKS.get(key, {}).get('textures')
        if isinstance(t, dict):
            t = t.get('south') or t.get('side') or t.get('north') or t.get('up')
        if t and t in TERRAIN:
            all = paths(TERRAIN[t])
            return all[meta] if meta < len(all) else all[0]
    return next((p for p in BY_END.get(name, [])), None)


# What is drawn by code has no picture of its own. Heads are shown by the faces on the spawn eggs.
HEADS = {'skeleton_skull': 'skeleton', 'wither_skeleton_skull': 'wither_skeleton', 'zombie_head': 'zombie', 'creeper_head': 'creeper',
         'dragon_head': 'ender_dragon', 'piglin_head': 'piglin', 'player_head': 'villager'}
AGES = ('', 'exposed_', 'weathered_', 'oxidized_')
BY_HAND_JAVA = {
    'chest': 'item/chest_minecart', 'trapped_chest': 'item/chest_minecart', 'ender_chest': 'item/ender_eye', 'conduit': 'block/conduit',
    'heavy_core': 'block/heavy_core', 'decorated_pot': 'block/flower_pot', 'shield': 'block/oak_planks', 'trident': 'item/trident',
    'shulker_box': 'block/shulker_box',
    # The bottle, and not what is in it.
    'potion': 'item/potion', 'splash_potion': 'item/splash_potion', 'lingering_potion': 'item/lingering_potion', 'tipped_arrow': 'item/arrow',
    **{f'{c}_shulker_box': f'block/{c}_shulker_box' for c in COLOURS},
    **{f'{c}_banner': f'block/{c}_wool' for c in COLOURS},
    **{head: f'item/{mob}_spawn_egg' for head, mob in HEADS.items()},
    **{f'{wax}{age}{what}': 'block/' + (f'{age}copper' if age else 'copper_block') for wax in ('', 'waxed_') for age in AGES for what in ('copper_chest', 'copper_golem_statue')},
}
BY_HAND_BEDROCK = {
    **{f'crimson_{what}': 'blocks/huge_fungus/crimson_log_top' for what in ('stem', 'hyphae')},
    **{f'warped_{what}': 'blocks/huge_fungus/warped_stem_top' for what in ('stem', 'hyphae')},
    **{f'prismarine{what}': 'blocks/prismarine_bricks' for what in ('', '_slab', '_stairs', '_wall')},
    'sea_lantern': 'items/prismarine_crystals', 'magma_block': 'items/magma_cream', 'sculk': 'blocks/sculk_catalyst_top', 'sculk_vein': 'blocks/sculk_catalyst_top',
    'sculk_shrieker': 'blocks/sculk_shrieker_side', 'sculk_sensor': 'blocks/sculk_sensor_top',
    'grass_block': 'blocks/grass_side_carried', 'tripwire_hook': 'blocks/trip_wire_source', 'sugar_cane': 'items/reeds', 'shelf_mushroom': 'blocks/shelf_mushroom_large', 'iron_chain': 'items/chain',
    'test_block': 'blocks/structure_block', 'test_instance_block': 'blocks/structure_block_data', 'conduit': 'blocks/conduit_base',
    'golden_carrot': 'items/carrot_golden', 'chest': 'blocks/chest_front', 'trapped_chest': 'blocks/trapped_chest_front', 'ender_chest': 'blocks/ender_chest_front',
    'decorated_pot': 'blocks/decorated_pot_side', 'shield': 'items/empty_armor_slot_shield', 'trident': 'items/trident',
    'redstone': 'items/redstone_dust', 'minecart': 'items/minecart_normal', 'turtle_scute': 'items/turtle_shell_piece', 'bow': 'items/bow_standby',
    'lapis_lazuli': 'items/dye_powder_blue', 'golden_apple': 'items/apple_golden', 'enchanted_golden_apple': 'items/apple_golden',
    'tropical_fish_bucket': 'items/bucket_tropical', 'oak_sign': 'items/sign', 'dark_oak_sign': 'items/sign_darkoak', 'dark_oak_boat': 'items/boat_darkoak',
    'book': 'items/book_normal', 'writable_book': 'items/book_writable', 'written_book': 'items/book_written', 'enchanted_book': 'items/book_enchanted',
    'knowledge_book': 'items/book_enchanted', 'slime_ball': 'items/slimeball', 'compass': 'items/compass_item', 'clock': 'items/clock_item',
    'cod': 'items/fish_raw', 'cooked_cod': 'items/fish_cooked', 'tropical_fish': 'items/fish_clownfish_raw', 'ink_sac': 'items/dye_powder_black',
    'glow_ink_sac': 'items/dye_powder_glow', 'cocoa_beans': 'items/dye_powder_brown', 'bone_meal': 'items/dye_powder_white', 'filled_map': 'items/map_filled',
    'map': 'items/map_empty', 'ocean_monument_map': 'items/map_monument', 'woodland_mansion_map': 'items/map_mansion', 'jungle_pyramid_map': 'items/map_jungle_temple',
    'buried_treasure_map': 'items/map_nautilus', 'abandoned_camp_map': 'items/map_abandoned_campsite', 'melon_slice': 'items/melon',
    'glistering_melon_slice': 'items/melon_speckled', 'glass_bottle': 'items/potion_bottle_empty', 'fermented_spider_eye': 'items/spider_eye_fermented',
    'tropical_fish_spawn_egg': 'items/spawn_eggs/spawn_egg_tropicalfish', 'fire_charge': 'items/fireball', 'firework_rocket': 'items/fireworks',
    'firework_star': 'items/fireworks_charge', 'popped_chorus_fruit': 'items/chorus_fruit_popped', 'totem_of_undying': 'items/totem',
    'potion': 'items/potion_bottle_drinkable', 'golden_spear': 'items/spear/gold_spear', 'wooden_spear': 'items/spear/wood_spear',
    'command_block_minecart': 'items/minecart_command_block', 'music_disc_otherside': 'items/record_otherside',
    'splash_potion': 'items/potion_bottle_splash', 'lingering_potion': 'items/potion_bottle_lingering',
    **{f'{c}_banner': 'blocks/wool_colored_' + c.replace('light_gray', 'silver') for c in COLOURS},
    **{head: f'items/spawn_eggs/spawn_egg_{mob}' for head, mob in HEADS.items()},
    **{f'{wax}{age}{what}': f'blocks/{age}copper_chest_inventory_front' if what == 'copper_chest' else f'blocks/{age}copper' + ('' if age else '_block')
       for wax in ('', 'waxed_') for age in AGES for what in ('copper_chest', 'copper_golem_statue')},
}

out, no_java, no_bedrock, found = [], [], [], 0
for line in open(f'{ROOT}/src/data/items_gen.rs'):
    m = re.match(r'\s*ItemInfo \{ name: "([a-z0-9_]+)".*bedrock_id: (-?\d+), bedrock_meta: (\d+)', line)
    if not m or m[1] == 'air':
        continue
    name = m[1]
    j = (BY_HAND_JAVA[name], None) if name in BY_HAND_JAVA else java(name)
    if j and f'assets/minecraft/textures/{j[0]}.png' not in have:
        j = None
    b = BY_HAND_BEDROCK.get(name) or bedrock(name, IDS.get(int(m[2]), name), int(m[3]), j and j[0])
    b = b and bare(b).removeprefix('textures/')
    if not j:
        no_java.append(name)
    if not b or b not in ALL or b in STRIPS:
        no_bedrock.append(f'{name}={b}')
    if j and b:
        found += 1
        said = [name, {f'item/{name}': 'i', f'block/{name}': 'b'}.get(j[0], j[0]), {f'items/{name}': 'i', f'blocks/{name}': 'b'}.get(b, b)]
        said += [] if j[1] is None else [f'{j[1]:06x}']
        if said[1:] != ['i', 'i']:
            out.append(' '.join(said))
print(found, 'items,', len(out), 'of them listed')
print(len(no_java), 'without a picture on Java:', *no_java)
print(len(no_bedrock), 'without a picture on Bedrock:', *no_bedrock)
open(f'{ROOT}/src/assets/item_pictures.txt', 'w').write('\n'.join(out) + '\n')
sys.exit(bool(no_java or no_bedrock))
