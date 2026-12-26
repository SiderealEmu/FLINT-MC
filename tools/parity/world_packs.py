#!/usr/bin/env python3
"""World types and data packs that change world generation: make the same world on a vanilla
server and on Flint, and compare the saved chunks (blocks, biomes, structure starts).

usage: world_packs.py <work dir> <vanilla server dir> <flint binary> <case>[,<case>...]
  The vanilla server dir holds server.jar's unpacked `libraries` and `versions` (a server that
  ran once). FLINT_SERVER_JAR names the jar; the packs take what they change from it.
  SEED is the worlds' seed (12345). KEEP=1 compares again what the last run left. TWICE=1 puts a second vanilla server in
  Flint's place: how much differs because chunks are decorated in another order each time.
Cases: see CASES. Two run at a time. A case may also be a pack from elsewhere, with the places to
compare: PACK.zip@DIMENSION/X/Z[@DIMENSION/X/Z...] (first chunk along x and z; default: the
overworld at 20, 20)."""
import collections, gzip, io, json, os, re, shutil, struct, subprocess, sys, threading, time, zipfile, zlib
import numpy as np

JAR = os.environ.get('FLINT_SERVER_JAR', '/tmp/vanilla/server.jar')
JAVA = os.environ.get('JAVA', 'java')
SEED = os.environ.get('SEED', '12345')


# ---------------------------------------------------------------- the packs

class Pack:
    """A data pack in the making; `van` reads vanilla's own files to change them."""

    def __init__(self, inner):
        self.z = zipfile.ZipFile(inner)
        self.files = {}

    def van(self, path):
        return json.loads(self.z.read('data/minecraft/%s.json' % path))

    def put(self, path, value):
        """path: "ns/folder/name" """
        self.files['data/%s.json' % path] = json.dumps(value, indent=1).encode()

    def raw(self, path, data):
        self.files['data/' + path] = data

    def write(self, world):
        d = os.path.join(world, 'datapacks', 'testpack')
        meta = json.loads(self.z.read('version.json'))['pack_version']['data_major']
        self.files['pack.mcmeta'] = json.dumps({'pack': {'description': 'test', 'min_format': meta, 'max_format': meta}}).encode()
        for name, data in self.files.items():
            p = os.path.join(d, name)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            open(p, 'wb').write(data)


def noise_stem(settings, source, ty='minecraft:overworld'):
    return {'type': ty, 'generator': {'type': 'minecraft:noise', 'settings': settings, 'biome_source': source}}


def at(t, h, c=(-2.0, 2.0), e=(-2.0, 2.0), d=0.0, w=(-2.0, 2.0), off=0.0):
    f = lambda v: list(v) if isinstance(v, tuple) else v
    return {'temperature': f(t), 'humidity': f(h), 'continentalness': f(c), 'erosion': f(e), 'depth': f(d), 'weirdness': f(w), 'offset': off}


def own_biome(p, ns='fl', name='glow'):
    """A biome of its own, with features, a carver and a structure of its own."""
    b = p.van('worldgen/biome/forest')
    b['temperature'] = 0.31
    b['downfall'] = 0.7
    b['effects'] = {'water_color': '#ff8800', 'grass_color': '#55ffcc'}
    b['features'][9] = ['minecraft:glow_lichen', ns + ':pillars', 'minecraft:patch_grass_forest', ns + ':moss']
    b['carvers'] = ['minecraft:cave', ns + ':wide_cave']
    p.put('%s/worldgen/biome/%s' % (ns, name), b)
    p.put(ns + '/worldgen/feature/pillar', {'type': 'minecraft:block_column', 'direction': 'up', 'allowed_placement': {'type': 'minecraft:matching_block_tag', 'tag': 'minecraft:air'},
          'prioritize_tip': False, 'layers': [{'height': {'type': 'minecraft:uniform', 'min_inclusive': 2, 'max_inclusive': 7}, 'provider': {'id': 'minecraft:sea_lantern'}}, {'height': 1, 'provider': {'id': 'minecraft:glowstone'}}]})
    p.put(ns + '/worldgen/placed_feature/pillars', {'feature': ns + ':pillar', 'placement': [{'type': 'minecraft:count', 'count': 3}, {'type': 'minecraft:in_square'},
          {'type': 'minecraft:heightmap', 'heightmap': 'WORLD_SURFACE_WG'}, {'type': 'minecraft:biome'}]})
    # A feature written out inside the placed one.
    p.put(ns + '/worldgen/placed_feature/moss', {'feature': {'type': 'minecraft:simple_block', 'to_place': {'id': 'minecraft:moss_carpet'}}, 'placement': [{'type': 'minecraft:count', 'count': 40}, {'type': 'minecraft:in_square'},
          {'type': 'minecraft:heightmap', 'heightmap': 'MOTION_BLOCKING_NO_LEAVES'}, {'type': 'minecraft:biome'}, {'type': 'minecraft:block_predicate_filter', 'predicate': {'type': 'minecraft:matching_block_tag', 'tag': 'minecraft:air'}}]})
    c = p.van('worldgen/carver/cave')
    c['probability'] = 0.4
    c['horizontal_radius_multiplier'] = {'type': 'minecraft:uniform', 'min_inclusive': 1.5, 'max_exclusive': 2.5}
    p.put(ns + '/worldgen/carver/wide_cave', c)
    return ns + ':' + name


def own_structure(p, biomes, ns='fl'):
    """A jigsaw structure of its own: pools, a processor list, a template and a biome tag."""
    for i in (1, 2, 3):
        p.raw('%s/structure/huts/hut_%d.nbt' % (ns, i), p.z.read('data/minecraft/structure/village/plains/houses/plains_small_house_%d.nbt' % i))
    p.put(ns + '/worldgen/processor_list/golden', {'processors': [{'processor_type': 'minecraft:rule', 'rules': [
        {'input_predicate': {'predicate_type': 'minecraft:random_block_match', 'block': 'minecraft:cobblestone', 'probability': 0.5}, 'location_predicate': {'predicate_type': 'minecraft:always_true'}, 'output_state': 'minecraft:gold_block'}]}]})
    p.put(ns + '/worldgen/template_pool/huts', {'fallback': 'minecraft:empty', 'elements': [
        {'weight': i, 'element': {'element_type': 'minecraft:single_pool_element', 'location': '%s:huts/hut_%d' % (ns, i), 'processors': ns + ':golden', 'projection': 'rigid'}} for i in (1, 2, 3)]})
    s = p.van('worldgen/structure/village_plains')
    s.update({'biomes': '#%s:has_huts' % ns, 'start_pool': ns + ':huts', 'size': 3})
    p.put(ns + '/worldgen/structure/huts', s)
    p.put(ns + '/worldgen/structure_set/huts', {'placement': {'type': 'minecraft:random_spread', 'salt': 77, 'separation': 2, 'spacing': 5}, 'structures': [{'structure': ns + ':huts', 'weight': 1}]})
    p.put(ns + '/tags/worldgen/biome/has_huts', {'values': biomes})


def pack_biomes(p):
    """Vanilla's terrain with a biome list of its own, one of the biomes the pack's."""
    b = own_biome(p)
    own_structure(p, [b, '#minecraft:is_savanna'])
    full = (-2.0, 2.0)
    biomes = [{'biome': b, 'parameters': at((-2.0, 0.0), full)}, {'biome': 'minecraft:savanna', 'parameters': at((0.0, 2.0), full)},
              {'biome': 'minecraft:lush_caves', 'parameters': at(full, full, d=(0.2, 0.9))}]
    p.put('minecraft/dimension/overworld', noise_stem('minecraft:overworld', {'type': 'minecraft:multi_noise', 'biomes': biomes}))


def pack_terrain(p):
    """Noise settings, density functions, a noise and surface rules of its own."""
    p.put('fl/worldgen/noise/bumps', {'base_octave': -5, 'octave_count': 2, 'base_amplitude': 1.0})
    p.put('fl/worldgen/density_function/hills', {'type': 'minecraft:add', 'left': 'minecraft:overworld/final_density',
          'right': {'type': 'minecraft:mul', 'left': 0.25, 'right': {'type': 'minecraft:noise', 'noise': 'fl:bumps', 'xz_scale': 1.0, 'y_scale': 0.5}}})
    n = p.van('worldgen/noise_settings/overworld')
    n['noise_router']['final_density'] = 'fl:hills'
    n['sea_level'] = 50
    n['default_block'] = 'minecraft:andesite'
    n['material_rule'] = {'type': 'minecraft:sequence', 'sequence': ['fl:top', 'minecraft:overworld']}
    p.put('fl/worldgen/noise_settings/hills', n)
    p.put('fl/worldgen/material_condition/striped', {'type': 'minecraft:noise_threshold', 'noise': 'fl:bumps', 'min_threshold': 0.1, 'max_threshold': 0.4})
    p.put('fl/worldgen/material_rule/top', {'type': 'minecraft:condition', 'if_true': 'fl:striped', 'then_run': {'type': 'minecraft:condition',
          'if_true': {'type': 'minecraft:stone_depth', 'add_surface_depth': False, 'offset': 0, 'secondary_depth_range': 0, 'surface_type': 'floor'}, 'then_run': {'type': 'minecraft:block', 'result_state': 'minecraft:terracotta'}}})
    p.put('minecraft/dimension/overworld', noise_stem('fl:hills', {'type': 'minecraft:multi_noise', 'preset': 'minecraft:overworld'}))


def pack_replaced(p):
    """Vanilla's own files replaced: the plains' features, a structure set, an ore, a carver."""
    c = p.van('worldgen/carver/canyon')
    c['probability'] = 0.2
    p.put('minecraft/worldgen/carver/canyon', c)
    s = p.van('worldgen/structure_set/villages')
    s['placement'].update({'spacing': 6, 'separation': 3})
    p.put('minecraft/worldgen/structure_set/villages', s)
    p.put('minecraft/worldgen/structure_set/mineshafts', {**p.van('worldgen/structure_set/mineshafts'), 'structures': []})
    o = p.van('worldgen/placed_feature/ore_diamond')
    o['placement'][0] = {'type': 'minecraft:count', 'count': 30}
    p.put('minecraft/worldgen/placed_feature/ore_diamond', o)
    p.put('minecraft/tags/worldgen/biome/has_structure/village_plains', {'values': ['#minecraft:is_forest', '#minecraft:is_ocean', '#minecraft:is_taiga']})


def pack_nether(p):
    """The Nether and the End made by the pack: a checkerboard and a superflat one."""
    b = own_biome(p)
    p.put('minecraft/dimension/the_nether', noise_stem('minecraft:nether', {'type': 'minecraft:checkerboard', 'scale': 1, 'biomes': ['minecraft:warped_forest', 'minecraft:basalt_deltas', 'minecraft:soul_sand_valley']}, 'minecraft:the_nether'))
    p.put('minecraft/dimension/the_end', {'type': 'minecraft:the_end', 'generator': {'type': 'minecraft:flat', 'settings': {
        'biome': b, 'features': True, 'lakes': False, 'layers': [{'block': 'minecraft:end_stone', 'height': 40}, {'block': 'minecraft:grass_block', 'height': 1}], 'structure_overrides': []}}})


def pack_entries(p):
    """One new entry in most registries players are told of, a changed vanilla one, tags, and
    a dimension type of its own for the overworld."""
    own_biome(p)
    text = lambda s: {'text': s}
    e = p.van('enchantment/sharpness')
    e.update({'description': text('Zap'), 'max_level': 3, 'exclusive_set': 'minecraft:smite'})
    p.put('fl/enchantment/zap', e)
    e = p.van('enchantment/sharpness')
    e['max_level'] = 7
    p.put('minecraft/enchantment/sharpness', e)
    p.put('minecraft/tags/enchantment/non_treasure', {'values': ['fl:zap']})
    p.put('fl/painting_variant/big', {'asset_id': 'fl:big', 'width': 3, 'height': 2, 'title': text('Big')})
    p.put('minecraft/tags/painting_variant/placeable', {'replace': True, 'values': ['fl:big']})
    p.put('fl/jukebox_song/hum', {'comparator_output': 9, 'description': text('Hum'), 'length_in_seconds': 12.5, 'sound_event': {'sound_id': 'fl:hum', 'range': 20.0}})
    p.put('fl/banner_pattern/eye', {'asset_id': 'fl:eye', 'translation_key': 'block.fl.eye'})
    p.put('fl/trim_pattern/edge', {'asset_id': 'fl:edge', 'decal': True, 'description': text('Edge')})
    p.put('fl/trim_material/slime', {'palette_id': 'fl:trim/slime', 'description': text('Slime')})
    p.put('fl/instrument/kazoo', {'description': text('Kazoo'), 'range': 64.0, 'sound_event': 'minecraft:item.goat_horn.sound.0', 'use_duration': 3.0})
    p.put('fl/damage_type/zapped', {'exhaustion': 0.1, 'message_id': 'zapped', 'scaling': 'never'})
    p.put('minecraft/tags/damage_type/bypasses_armor', {'values': ['fl:zapped']})
    p.put('fl/chat_type/shout', {'chat': {'parameters': ['sender', 'content'], 'translation_key': 'chat.type.text'}, 'narration': {'parameters': ['sender', 'content'], 'translation_key': 'chat.type.text.narrate'}})
    p.put('fl/dialog/hello', {'type': 'minecraft:notice', 'title': text('Hello')})
    for reg, src in (('wolf_variant', 'ashen'), ('pig_variant', 'cold'), ('cat_variant', 'black'), ('frog_variant', 'cold'), ('wolf_sound_variant', 'classic'), ('zombie_nautilus_variant', 'temperate')):
        v = p.van('%s/%s' % (reg, src))
        if 'spawn_conditions' in v:
            v['spawn_conditions'] = [{'priority': 9}]
        p.put('fl/%s/odd' % reg, v)
    d = p.van('dimension_type/overworld')
    d['attributes'].update({'minecraft:gameplay/water_evaporates': True, 'minecraft:gameplay/respawn_anchor_works': True, 'minecraft:visual/sky_color': '#ff5500'})
    d.update({'ambient_light': 0.5, 'coordinate_scale': 4.0, 'has_ceiling': True})
    p.put('fl/dimension_type/dusk', d)
    p.put('minecraft/dimension/overworld', noise_stem('minecraft:overworld', {'type': 'minecraft:fixed', 'biome': 'fl:glow'}, 'fl:dusk'))


def pack_preset(p):
    """A world type of its own, chosen by level-type."""
    p.put('fl/worldgen/world_preset/islands', {'dimensions': {
        'minecraft:overworld': noise_stem('minecraft:floating_islands', {'type': 'minecraft:fixed', 'biome': 'minecraft:flower_forest'}),
        'minecraft:the_nether': noise_stem('minecraft:nether', {'type': 'minecraft:multi_noise', 'preset': 'minecraft:nether'}, 'minecraft:the_nether'),
        'minecraft:the_end': noise_stem('minecraft:end', {'type': 'minecraft:the_end'}, 'minecraft:the_end')}})


def pack_dimensions(p):
    """Dimensions besides vanilla's three, some with types (and heights) of their own."""
    b = own_biome(p)
    own_structure(p, [b, 'minecraft:desert'])
    sky = p.van('dimension_type/overworld')
    sky.update({'min_y': 0, 'height': 256, 'logical_height': 256, 'coordinate_scale': 2.0})
    p.put('fl/dimension_type/sky', sky)
    p.put('fl/dimension/sky', noise_stem('minecraft:floating_islands', {'type': 'minecraft:checkerboard', 'scale': 1, 'biomes': [b, 'minecraft:desert']}, 'fl:sky'))
    caves = p.van('dimension_type/the_nether')
    caves.update({'min_y': -64, 'height': 192, 'logical_height': 192, 'has_ceiling': True, 'coordinate_scale': 1.0})
    p.put('fl/dimension_type/caves', caves)
    p.put('fl/dimension/deep/caves', noise_stem('minecraft:caves', {'type': 'minecraft:multi_noise', 'preset': 'minecraft:overworld'}, 'fl:caves'))
    p.put('fl/dimension/plain', {'type': 'minecraft:overworld', 'generator': {'type': 'minecraft:flat', 'settings': {
        'biome': 'minecraft:plains', 'features': False, 'lakes': False, 'layers': [{'block': 'minecraft:bedrock', 'height': 1}, {'block': 'minecraft:stone', 'height': 80}], 'structure_overrides': ['minecraft:villages']}}})
    p.put('fl/dimension/hell', noise_stem('minecraft:nether', {'type': 'minecraft:multi_noise', 'preset': 'minecraft:nether'}, 'minecraft:the_nether'))


def pack_tall(p):
    """Worlds that reach below -64 and above 320: the overworld with more room (and noise to
    fill some of it), terrain from -512 to 512, and layers as tall as a world can be."""
    t = p.van('dimension_type/overworld')
    t.update({'min_y': -128, 'height': 1024, 'logical_height': 1024})
    p.put('minecraft/dimension_type/overworld', t)
    n = p.van('worldgen/noise_settings/overworld')
    n['noise'].update({'min_y': -128, 'height': 640})
    p.put('minecraft/worldgen/noise_settings/overworld', n)
    p.put('fl/dimension_type/deep', {**t, 'min_y': -512, 'height': 1024})
    n = p.van('worldgen/noise_settings/overworld')
    n['noise'].update({'min_y': -512, 'height': 1024})
    n['sea_level'] = -100
    n['noise_router']['final_density'] = {'type': 'minecraft:add', 'left': {'type': 'minecraft:gradient', 'axis': 'y', 'from_coordinate': -500, 'to_coordinate': 500, 'from_value': 0.4, 'to_value': -0.4},
          'right': {'type': 'minecraft:noise', 'noise': 'minecraft:cave_cheese', 'xz_scale': 1.0, 'y_scale': 0.5}}
    p.put('fl/worldgen/noise_settings/deep', n)
    p.put('fl/dimension/deep', noise_stem('fl:deep', {'type': 'minecraft:multi_noise', 'preset': 'minecraft:overworld'}, 'fl:deep'))
    p.put('fl/dimension_type/layers', {**t, 'min_y': -2032, 'height': 4064, 'logical_height': 4064})
    p.put('fl/dimension/layers', {'type': 'fl:layers', 'generator': {'type': 'minecraft:flat', 'settings': {
        'biome': 'minecraft:plains', 'features': False, 'lakes': False, 'layers': [{'block': 'minecraft:bedrock', 'height': 1}, {'block': 'minecraft:stone', 'height': 3000}, {'block': 'minecraft:grass_block', 'height': 1}], 'structure_overrides': []}}})


# name: (level type, pack, [(dimension, first chunk x, z)])
OW, NETHER, END = 'minecraft:overworld', 'minecraft:the_nether', 'minecraft:the_end'
CASES = {
    'normal': ('minecraft:normal', None, [(OW, 20, 20), (NETHER, 10, 10), (END, -5, -5)]),
    'amplified': ('minecraft:amplified', None, [(OW, 20, 20)]),
    'large_biomes': ('minecraft:large_biomes', None, [(OW, 20, 20)]),
    'single_biome': ('minecraft:single_biome_surface', None, [(OW, 20, 20)]),
    'debug': ('minecraft:debug_all_block_states', None, [(OW, -2, -2), (OW, 7, 7)]),
    'flat_all': ('minecraft:flat_all_dimensions', None, [(OW, 20, 20), (NETHER, 10, 10), (END, -5, -5)]),
    'biomes': ('minecraft:normal', pack_biomes, [(OW, 20, 20), (OW, -200, 100)]),
    'terrain': ('minecraft:normal', pack_terrain, [(OW, 20, 20)]),
    'replaced': ('minecraft:normal', pack_replaced, [(OW, 20, 20)]),
    'nether': ('minecraft:normal', pack_nether, [(NETHER, 10, 10), (END, 5, 5)]),
    'entries': ('minecraft:normal', pack_entries, [(OW, 20, 20)]),
    'dimensions': ('minecraft:normal', pack_dimensions, [('fl:sky', 5, 5), ('fl:deep/caves', -20, 0), ('fl:plain', 0, 0), ('fl:hell', 10, 10), (OW, 20, 20)]),
    'preset': ('fl:islands', pack_preset, [(OW, 20, 20)]),
    'tall': ('minecraft:normal', pack_tall, [(OW, 20, 20), ('fl:deep', 5, 5), ('fl:layers', 0, 0)]),
}
SIZE = 10  # chunks along each side of a compared area


# ---------------------------------------------------------------- the servers

def inner_jar(vdir):
    for root, _, names in os.walk(os.path.join(vdir, 'versions')):
        for n in names:
            if n.endswith('.jar'):
                return os.path.join(root, n)
    raise SystemExit('no unpacked server jar below %s/versions' % vdir)


def from_file(case):
    """A case that names a pack's file and places: its name in CASES."""
    path, *places = case.split('@')
    name = os.path.basename(path)[:-4]
    areas = [(d.rsplit('/', 2)[0], *map(int, d.rsplit('/', 2)[1:])) for d in places]
    CASES[name] = ('minecraft:normal', os.path.abspath(path), areas or [(OW, 20, 20)])
    return name


def serve(side, d, case, vdir, flint, port, backwards=False, few=False, touch={}, asks={}):
    """Makes the land and stops again. `backwards`: one chunk after the other from the far corner on, so in another order (-1: from the near one).
    `few`: an area is let go before the next, for many of them. `touch`: the lowest layer of flat dimensions, where each chunk gets
    another block: Flint does not save flat land that nobody changed. `asks`: commands for each dimension; the answers go into answers.json."""
    level, pack, areas = CASES[case]
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(os.path.join(d, 'world'))
    if isinstance(pack, str):
        os.makedirs(os.path.join(d, 'world', 'datapacks'))
        shutil.copy(pack, os.path.join(d, 'world', 'datapacks'))
    elif pack:
        p = Pack(inner_jar(vdir))
        pack(p)
        p.write(os.path.join(d, 'world'))
    env = dict(os.environ)
    if side == 'v':
        for n in ('libraries', 'versions'):
            os.symlink(os.path.join(os.path.abspath(vdir), n), os.path.join(d, n))
        open(d + '/eula.txt', 'w').write('eula=true\n')
        props = ['online-mode=false', 'server-port=%d' % port, 'level-seed=' + SEED, 'level-type=' + level.replace(':', '\\:'), 'enable-rcon=false', 'management-server-enabled=false',
                 'view-distance=3', 'simulation-distance=3', 'sync-chunk-writes=false', 'max-tick-time=-1', 'pause-when-empty-seconds=0', 'white-list=false']
        open(d + '/server.properties', 'w').write('\n'.join(props) + '\n')
        cmd = [JAVA, '-Xmx' + os.environ.get('XMX', '2G'), '-jar', JAR, 'nogui']
    else:
        lines = ['online_mode = false', 'level_type = "%s"' % level, 'seed = "%s"' % SEED, 'view_distance = 3', 'simulation_distance = 3', 'pause_when_empty_seconds = 0',
                 '', '[java]', 'bind = "127.0.0.1:%d"' % port, '', '[bedrock]', 'enabled = false', 'bind = "127.0.0.1:%d"' % (port + 1)]
        open(d + '/flint.toml', 'w').write('\n'.join(lines) + '\n')
        cmd = [flint]
    log, answers = open(d + '/log.txt', 'wb'), {}
    s = subprocess.Popen(cmd, cwd=d, stdin=subprocess.PIPE, stdout=log, stderr=subprocess.STDOUT, env=env)
    text = lambda: open(d + '/log.txt', 'rb').read().decode('utf8', 'replace')

    def say(c):
        s.stdin.write((c + '\n').encode())
        s.stdin.flush()

    def until(what, limit):
        end = time.time() + limit
        while time.time() < end and s.poll() is None:
            if what(text()):
                return True
            if 'Exception generating new chunk' in text():  # (Vanilla waits for ever.)
                return False
            time.sleep(0.3)
        return False
    try:
        if not until(lambda t: 'Done (' in t or 'Flint ready' in t, 400):
            return 'did not start: ' + ' | '.join(text().splitlines()[-6:])[:1500]
        for c in ('gamerule random_tick_speed 0', f'gamerule spawn_mobs {str(few).lower()}', 'tick freeze'):
            say(c)
        def ask(dim, x, z):
            line = [(cx, cz) for cx in range(x - 1, x + SIZE + 1) for cz in range(z - 1, z + SIZE + 1)] if backwards else []
            for k, (cx, cz) in enumerate(line if backwards == -1 else line[::-1]):
                say('execute in %s run forceload add %d %d' % (dim, cx * 16, cz * 16))
                # (Each waits for the one before: water begins to flow chunk by chunk, and whose turn is first decides where to.)
                until(lambda t: 'alone-%s-%d-' % (dim, k) in t or say('execute in %s if loaded %d 64 %d run say alone-%s-%d-' % (dim, cx * 16, cz * 16, dim, k)), 60)
            say('execute in %s run forceload add %d %d %d %d' % (dim, x * 16, z * 16, (x + SIZE - 1) * 16, (z + SIZE - 1) * 16))
        for a in [] if few else areas:
            ask(*a)
        for i, (dim, x, z) in enumerate(areas):
            if few:
                ask(dim, x, z)
            for k, (cx, cz) in enumerate([(cx, cz) for cx in range(x, x + SIZE) for cz in range(z, z + SIZE)]):
                mark = 'loaded-%d-%d-' % (i, k)
                end = time.time() + 180
                while mark not in text() and time.time() < end and s.poll() is None:
                    if 'Exception generating new chunk' in text():
                        return 'cannot make the land'
                    say('execute in %s if loaded %d 64 %d run say %s' % (dim, cx * 16, cz * 16, mark))
                    time.sleep(0.02 if k or few else 0.3)
            if few:
                for cx, cz in [(cx, cz) for cx in range(x, x + SIZE) for cz in range(z, z + SIZE)] if dim in touch else []:
                    say('execute in %s run setblock %d %d %d barrier strict' % (dim, cx * 16, touch[dim], cz * 16))
                # (Chunks tick when those around are there. A command that looks at a block waits for its chunk.)
                for cx, cz in [(cx, cz) for cx in range(x - 2, x + SIZE + 2) for cz in range(z - 2, z + SIZE + 2) if not (x - 1 <= cx <= x + SIZE and z - 1 <= cz <= z + SIZE)]:
                    say('execute in %s if block %d 64 %d stone' % (dim, cx * 16, cz * 16))
                for k in range(2):  # (Water flows once a chunk ticks, which is a little later; a tick with much of it takes long.)
                    say('say ticked-%d-%d-' % (i, k))
                    until(lambda t: 'ticked-%d-%d-' % (i, k) in t, 60)
                    time.sleep(0.1)
                told = []
                for k, c in enumerate(asks.get(dim, [])):
                    say('say ask-%d-%d-' % (i, k))
                    say('execute in %s %s' % (dim, c))
                    say('say answered-%d-%d-' % (i, k))
                for k, c in enumerate(asks.get(dim, [])):
                    until(lambda t: 'answered-%d-%d-' % (i, k) in t, 90)
                    answer = text().split(' ask-%d-%d-' % (i, k), 1)[-1].split('answered-%d-%d-' % (i, k))[0].splitlines()[1:-1]
                    told.append((c, [re.sub(r'^\[[^]]*\] (\[Server thread/[A-Z]*\]: )?(System chat: )?', '', l) for l in answer if 'Locating element' not in l and 'Trying to mark a block for post processing' not in l]))
                answers[dim] = told
                say('execute in %s run forceload remove all' % dim)
        json.dump(answers, open(d + '/answers.json', 'w'))
        say('save-all flush')
        time.sleep(1)
        say('stop')
        s.wait(90)
    finally:
        if s.poll() is None:
            s.kill()
    return None


# ---------------------------------------------------------------- the saved chunks

def tag(f, t):
    if t == 1: return struct.unpack('>b', f.read(1))[0]
    if t == 2: return struct.unpack('>h', f.read(2))[0]
    if t == 3: return struct.unpack('>i', f.read(4))[0]
    if t == 4: return struct.unpack('>q', f.read(8))[0]
    if t == 5: return struct.unpack('>f', f.read(4))[0]
    if t == 6: return struct.unpack('>d', f.read(8))[0]
    if t == 7: return f.read(struct.unpack('>i', f.read(4))[0])
    if t == 8: return f.read(struct.unpack('>H', f.read(2))[0]).decode('utf8', 'replace')
    if t == 9:
        et, n = struct.unpack('>bi', f.read(5))
        return [tag(f, et) for _ in range(n)]
    if t == 10:
        out = {}
        while True:
            tt = f.read(1)[0]
            if tt == 0: return out
            name = f.read(struct.unpack('>H', f.read(2))[0]).decode()
            out[name] = tag(f, tt)
    if t == 11:
        n = struct.unpack('>i', f.read(4))[0]; return list(struct.unpack('>%di' % n, f.read(4 * n)))
    if t == 12:
        n = struct.unpack('>i', f.read(4))[0]; return np.frombuffer(f.read(8 * n), dtype='>u8').astype(np.uint64)


def region_dir(d, dim):
    base = os.path.join(d, 'world', 'dimensions', *dim.split(':'))
    return os.path.join(base, 'region')


def chunk(dirp, cx, cz, cache):
    p = '%s/r.%d.%d.mca' % (dirp, cx >> 5, cz >> 5)
    if p not in cache:
        cache[p] = open(p, 'rb').read() if os.path.exists(p) else b''
    d = cache[p]
    if not d: return None
    i = 4 * ((cx & 31) + (cz & 31) * 32)
    off = struct.unpack('>I', d[i:i + 4])[0] >> 8
    if off == 0: return None
    n, comp = struct.unpack('>IB', d[off * 4096:off * 4096 + 5])
    raw = d[off * 4096 + 5:off * 4096 + 4 + n]
    raw = zlib.decompress(raw) if comp == 2 else gzip.decompress(raw) if comp == 1 else raw
    f = io.BytesIO(raw)
    f.read(1)
    f.read(struct.unpack('>H', f.read(2))[0])
    return tag(f, 10)


NAMES, LIST, LOCK = {}, [], threading.Lock()
def gid(e):
    if isinstance(e, dict):
        name = e.get('Name') or e.get('id') or e.get('') or '?'
        props = e.get('Properties') or e.get('properties')
        if props: name += '[' + ','.join('%s=%s' % kv for kv in sorted(props.items())) + ']'
    else:
        name = e
    name = name.replace('minecraft:', '')
    with LOCK:
        if name not in NAMES:
            NAMES[name] = len(LIST)
            LIST.append(name)
        return NAMES[name]


def paletted(c, count, least):
    pal = np.array([gid(e) for e in c['palette']], dtype=np.int32)
    data = c.get('data')
    if data is None or len(data) == 0:
        return np.full(count, pal[0], dtype=np.int32)
    bits = max(least, (len(pal) - 1).bit_length())
    shifts = np.arange(64 // bits, dtype=np.uint64) * np.uint64(bits)
    idx = ((data[:, None] >> shifts[None, :]) & np.uint64((1 << bits) - 1)).reshape(-1)[:count].astype(np.int64)
    return pal[idx]


def compare(case, dv, df):
    air = gid('air')
    lines = []
    for dim, x, z in CASES[case][2]:
        cv, cf = {}, {}
        blocks = nblocks = biomes = nbiomes = missing = 0
        tops = ntops = 0
        pairs, bpairs, starts = collections.Counter(), collections.Counter(), [collections.Counter(), collections.Counter()]
        for cx in range(x, x + SIZE):
            for cz in range(z, z + SIZE):
                a, b = chunk(region_dir(dv, dim), cx, cz, cv), chunk(region_dir(df, dim), cx, cz, cf)
                if a is None or b is None or 'full' not in str(a.get('Status', a.get('status'))) or 'full' not in str(b.get('Status', b.get('status'))):
                    missing += 1
                    continue
                for side, c in enumerate((a, b)):
                    for k, s in (c.get('structures', {}).get('starts') or {}).items():
                        if s.get('id') != 'INVALID':
                            starts[side][(k, cx, cz, len(s.get('Children', [])))] += 1
                    for k, l in (c.get('structures', {}).get('References') or {}).items():
                        starts[side].update((k, 'reaches', cx, cz, 'from', int(v)) for v in l)
                for k in ('WORLD_SURFACE', 'MOTION_BLOCKING', 'MOTION_BLOCKING_NO_LEAVES', 'OCEAN_FLOOR'):
                    ha, hb = (c.get('Heightmaps', {}).get(k) for c in (a, b))
                    ntops += 1
                    tops += 0 if ha is not None and hb is not None and len(ha) == len(hb) and bool((np.asarray(ha) == np.asarray(hb)).all()) else 1
                sa, sb = ({s['Y']: s for s in c.get('sections', [])} for c in (a, b))
                for y in sorted(set(sa) | set(sb)):
                    get = lambda s, k, n, l, d: paletted(s[y][k], n, l) if y in s and k in s[y] else np.full(n, d, dtype=np.int32)
                    pa, pb = get(sa, 'block_states', 4096, 4, air), get(sb, 'block_states', 4096, 4, air)
                    nblocks += int(((pa != air) | (pb != air)).sum())
                    d = pa != pb
                    blocks += int(d.sum())
                    pairs.update(zip(pa[d].tolist(), pb[d].tolist()))
                    if y in sa and y in sb and 'biomes' in sa[y]:
                        ba, bb = get(sa, 'biomes', 64, 1, 0), get(sb, 'biomes', 64, 1, 0)
                        nbiomes += 64
                        d = ba != bb
                        biomes += int(d.sum())
                        bpairs.update(zip(ba[d].tolist(), bb[d].tolist()))
        same = starts[0] == starts[1]
        lines.append('%-13s %-22s blocks %d of %d differ, biomes %d of %d, structures %s%s' % (
            case, dim, blocks, nblocks, biomes, nbiomes, '%d in %d chunks the same' % (sum('reaches' not in k for k in starts[0]), sum('reaches' in k for k in starts[0])) if same else 'DIFFER', ', %d chunks MISSING' % missing if missing else ''))
        lines.append('    heightmaps: %d of %d differ' % (tops, ntops))
        if not same:
            lines.append('    only vanilla: %s' % sorted((starts[0] - starts[1]), key=str)[:8])
            lines.append('    only Flint:   %s' % sorted((starts[1] - starts[0]), key=str)[:8])
        for what, c in (('block', pairs), ('biome', bpairs)):
            for (p, q), n in c.most_common(8):
                lines.append('    %6d %s %s | %s' % (n, what, LIST[p], LIST[q]))
    return lines


def run(case, work, vdir, flint, out):
    dv, df = (os.path.join(work, '%s_%s' % (case, s)) for s in 'vf')
    err = [None, None]
    if not os.environ.get('KEEP'):
        def go(i, side, d):
            t = time.time()
            err[i] = serve(side, d, case, vdir, flint, 26100 + list(CASES).index(case) * 4 + i * 2)
            out.append('%s: %s took %.0f s' % (case, 'vanilla' if side == 'v' else 'Flint', time.time() - t))
        ts = [threading.Thread(target=go, args=a) for a in ((0, 'v', dv), (1, 'v' if os.environ.get('TWICE') else 'f', df))]
        [t.start() for t in ts]
        [t.join() for t in ts]
    for who, e in zip(('vanilla', 'Flint'), err):
        if e: out.append('%s: %s %s' % (case, who, e))
    if not any(err): out.extend(compare(case, dv, df))


if __name__ == '__main__':
    if len(sys.argv) != 5:
        raise SystemExit(__doc__)
    work, vdir, flint, cases = sys.argv[1:]
    cases = list(CASES) if cases == 'all' else [from_file(c) if '.zip' in c else c for c in cases.split(',')]
    os.makedirs(work, exist_ok=True)
    for i in range(0, len(cases), 2):
        outs = [[] for _ in cases[i:i + 2]]
        ts = [threading.Thread(target=run, args=(c, work, vdir, os.path.abspath(flint), o)) for c, o in zip(cases[i:i + 2], outs)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        for o in outs:
            print('\n'.join(o), flush=True)
