#!/usr/bin/env python3
"""Checks the Bedrock resource packs that Flint makes against themselves, and against what the
server says of its own blocks and items: that everything one part names is there in another.
The real Java game says that by itself in its log; Bedrock's only shows nothing.

    bedrock_diff listen -url http://127.0.0.1:19190 -for 10s -keep out
    python3 tools/plugin_fuzz/packs.py out

What it cannot find may be one of the game's own: those names are printed once, to be looked up.
"""
import json, os, re, struct, sys, zlib

wrong, theirs = [], {}


def say(what):
    wrong.append(what)


def outside(kind, name, where):
    """Something no pack has: the game's own, by its look, or a mistake."""
    if 'mess' in name or 'flint' in name:
        say(f'{where}: there is no {kind} {name}')
    else:
        theirs.setdefault(kind, {}).setdefault(name, where)


def values(tree, key):
    """All values under a key, however deep."""
    if isinstance(tree, dict):
        for k, v in tree.items():
            if k == key:
                yield v
            yield from values(v, key)
    elif isinstance(tree, list):
        for v in tree:
            yield from values(v, key)


def read(folder):
    """The files of all packs: JSON as what it says, the others as bytes."""
    files = {}
    for pack in sorted(os.listdir(folder)):
        root = os.path.join(folder, pack)
        for at, _, names in os.walk(root) if os.path.isdir(root) else []:
            for name in names:
                path = os.path.join(at, name)
                short = os.path.relpath(path, root)
                with open(path, 'rb') as f:
                    data = f.read()
                if name.endswith('.json'):
                    try:
                        data = json.loads(data, parse_constant=lambda c: say(f'{short} says {c}'))
                    except ValueError as e:
                        say(f'{short} is no JSON: {e}')
                        continue
                files.setdefault(short, []).append(data)
    return files


def picture(path, data):
    """The size of a PNG, whole and in order."""
    try:
        assert data[:8] == b'\x89PNG\r\n\x1a\n', 'it is no PNG'
        at, packed = 8, b''
        while at < len(data):
            size, kind = struct.unpack('>I4s', data[at:at + 8])
            body = data[at + 8:at + 8 + size]
            assert zlib.crc32(kind + body) == struct.unpack('>I', data[at + 8 + size:at + 12 + size])[0], 'its checksum is wrong'
            packed += body if kind == b'IDAT' else b''
            at += 12 + size
        zlib.decompress(packed)
        return struct.unpack('>II', data[16:24])
    except (AssertionError, struct.error, zlib.error) as e:
        say(f'{path}: {e}')


def main(folder):
    files = read(folder)
    sizes = {path[:-4]: picture(path, datas[-1]) for path, datas in files.items() if path.endswith('.png')}

    def texture(name, where):
        if name not in sizes:
            outside('texture', name, where)

    # What there is, by its name.
    atlas = {}
    for sheet in ['terrain', 'item']:
        names = atlas[sheet] = {}
        for data in files.get(f'textures/{sheet}_texture.json', []):
            names.update(data['texture_data'])
        for name, said in names.items():
            for t in values({'said': said}, 'textures'):
                for one in t if isinstance(t, list) else [t]:
                    texture(one['path'] if isinstance(one, dict) else one, f'{sheet}_texture.json, {name}')
    shapes, moves, draws = {}, {}, {}
    for path, datas in files.items():
        for data in datas if path.endswith('.json') else []:
            if path.startswith('models/'):
                old = [{'description': {'identifier': name.split(':')[0]}, **g} for name, g in data.items() if name.startswith('geometry.')]
                for g in data.get('minecraft:geometry', []) + old:
                    name = g['description']['identifier']
                    if name in shapes:
                        say(f'{path}: {name} is there twice')
                    shapes[name] = g
                    bones = [b['name'] for b in g.get('bones', [])]
                    if len(set(b.lower() for b in bones)) < len(bones):
                        say(f'{path}: {name} has two bones of one name')
                    for b in g.get('bones', []):
                        if 'parent' in b and b['parent'] not in bones:
                            say(f'{path}: {name}: {b["name"]} hangs on {b["parent"]}, which is not there')
            moves.update({name: a for key in ['animations', 'animation_controllers'] for name, a in data.get(key, {}).items()} if path.startswith('animation') else {})
            draws.update(data.get('render_controllers', {}) if path.startswith('render_controllers') else {})

    # Entities, and what is held and worn.
    for path, datas in files.items():
        for data in datas if path.endswith('.json') else []:
            for key in ['minecraft:client_entity', 'minecraft:attachable']:
                if key not in data:
                    continue
                d = data[key]['description']
                for name in d.get('textures', {}).values():
                    texture(name, path)
                for name in d.get('geometry', {}).values():
                    name in shapes or outside('geometry', name, path)
                for name in d.get('animations', {}).values():
                    name in moves or outside('animation', name, path)
                for c in d.get('render_controllers', []):
                    for name in c if isinstance(c, dict) else [c]:
                        name in draws or outside('render controller', name, path)
                known = set(d.get('animations', {}))
                for step in d.get('scripts', {}).get('animate', []):
                    for name in step if isinstance(step, dict) else [step]:
                        name in known or say(f'{path}: it plays {name}, which it does not name')
                for how in d.get('particle_effects', {}).values():
                    how.startswith('minecraft:') or any(how == p.get('particle_effect', {}).get('description', {}).get('identifier') for ps in files.values() for p in ps if isinstance(p, dict)) or outside('particle', how, path)
                egg = d.get('spawn_egg', {}).get('texture')
                egg is None or egg in atlas['item'] or outside('picture of an item', egg, path)
            if 'particle_effect' in data:
                texture(data['particle_effect']['description']['basic_render_parameters']['texture'], path)

    # Sounds and texts.
    for data in files.get('sounds/sound_definitions.json', []):
        for name, said in data.get('sound_definitions', data).items():
            for s in said.get('sounds', []) if isinstance(said, dict) else []:
                file = s['name'] if isinstance(s, dict) else s
                f'{file}.ogg' in files or outside('sound', file, f'sound_definitions.json, {name}')
    for data in files.get('texts/languages.json', []):
        for language in data:
            f'texts/{language}.lang' in files or say(f'languages.json: there are no texts for {language}')

    # The blocks and items.
    def load(name):
        with open(os.path.join(folder, name + '.json')) as f:
            return json.load(f)
    blocks, items = [b for b in load('blocks') if not b['Name'].startswith('minecraft:')], load('items')
    for b in blocks:
        p = b['Properties']
        has = {q['name']: q['enum'] for q in p.get('properties') or []}
        for traits in p.get('traits') or []:
            has.update({name: None for name in traits.get('enabled_states', {})})
        every = 1
        for enum in has.values():
            every *= len(enum) if enum else 1
        parts = [(b['Name'], p.get('components', {}))]
        for one in p.get('permutations') or []:
            parts.append((f'{b["Name"]} where {one["condition"]}', one['components']))
            for name, value in re.findall(r"(?:block_state|block_property)\('([^']+)'\)\s*==\s*('[^']*'|[-\d.]+|true|false)", one['condition']):
                if name not in has:
                    say(f'{parts[-1][0]}: it has no property {name}')
                elif has[name] and value.strip("'") not in [str(v) for v in has[name]] and not (value in ('true', 'false') and len(has[name]) <= 2):
                    say(f'{parts[-1][0]}: {name} is never {value}, only {has[name]}')
        for where, c in parts:
            shape = c.get('minecraft:geometry', {}).get('identifier')
            if shape and shape not in shapes and shape not in ('minecraft:geometry.full_block', 'minecraft:geometry.cross'):
                outside('geometry', shape, where)
            told = {m for m in c.get('minecraft:material_instances', {}).get('materials', {})}
            for name, m in c.get('minecraft:material_instances', {}).get('materials', {}).items():
                m['texture'] in atlas['terrain'] or outside('picture of a block', m['texture'], f'{where}, {name}')
            if shape in shapes and told and '*' not in told:
                used = {f.get('material_instance', '*') for bone in shapes[shape].get('bones', []) for cube in bone.get('cubes', []) if isinstance(cube.get('uv'), dict) for f in cube['uv'].values()}
                used <= told or say(f'{where}: nothing says how {sorted(used - told)} of {shape} looks')
            for bone in c.get('minecraft:geometry', {}).get('bone_visibility') or {}:
                shape not in shapes or bone in [x['name'] for x in shapes[shape]['bones']] or say(f'{where}: {shape} has no bone {bone}')
            for box in ['minecraft:collision_box', 'minecraft:selection_box']:
                if c.get(box, {}).get('enabled') and 'origin' in c[box]:
                    (x, y, z), (w, h, d) = c[box]['origin'], c[box]['size']
                    if min(x, z) < -8.001 or y < -0.001 or max(x + w, z + d) > 8.001 or y + h > (24.001 if 'collision' in box else 16.001):
                        say(f'{where}: its {box} is too large: {c[box]}')
        if every > 4096:
            say(f'{b["Name"]} has {every} states')
    own = [i for i in items if i['ComponentBased'] and not i['Name'].startswith('minecraft:')]
    for i in own:
        c = i['Data'].get('components', {})
        p = c.get('item_properties', {})
        icon = p.get('minecraft:icon', c.get('minecraft:icon', {}))
        for name in icon.get('textures', {}).values() if isinstance(icon.get('textures'), dict) else [icon.get('texture')] if icon.get('texture') else []:
            name in atlas['item'] or outside('picture of an item', name, i['Name'])
        icon or 'minecraft:block_placer' in c or say(f'{i["Name"]} has no picture')

    # Screens.
    for path, datas in files.items():
        for data in datas if path.startswith('ui/') and path.endswith('.json') else []:
            for name in values(data, 'texture'):
                name.startswith('textures/') and texture(name, path)

    print(f'{len(files)} files, {len(shapes)} shapes, {len(blocks)} blocks and {len(own)} items of its own: {len(wrong)} things wrong')
    for line in wrong[:60]:
        print('  ' + line[:300])
    for kind, names in theirs.items():
        print(f'of the game\'s own ({kind}):', ', '.join(sorted(names))[:1500])
    return 1 if wrong else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1]))
