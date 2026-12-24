"""Bedrock block states the public Java-to-Bedrock tables do not have yet.

Two kinds: blocks new in 26.4 (missing there, so every state showed as the first one), and
states Mojang's server has sent since 1.26.70 for shapes the client used to work out itself
(fence and wire connections, stair corners). Names and values were read from Mojang's server
with tools/bedrock_diff's `blockids` script.
"""

COLOURS = ('white', 'orange', 'magenta', 'light_blue', 'yellow', 'lime', 'pink', 'gray', 'light_gray', 'cyan',
           'purple', 'blue', 'brown', 'green', 'red', 'black')
# New sets of stairs, slabs and walls.
STONES = tuple(f'{c}_{m}' for c in COLOURS for m in ('wool', 'concrete')) + (
    'calcite', 'polished_calcite', 'polished_calcite_brick', 'snow_brick', 'packed_ice_brick')


def sibling(name, props):
    """An older block with the same states: (its Java name, what to replace in the Bedrock
    name, with what), or None."""
    if name.endswith('_poplar_leaves'):
        return 'cherry_leaves', 'cherry_leaves', name
    if 'poplar' in name and not name.startswith('potted_'):
        return name.replace('poplar', 'cherry'), 'cherry', 'poplar'
    if name == 'potted_poplar_sapling':
        return 'potted_cherry_sapling', '', ''
    for s in STONES:
        if name == f'{s}_stairs' or name == f'{s}_slab':
            return name.replace(s, 'oak'), 'oak', s
        if name == f'{s}_wall':
            return 'andesite_wall', 'andesite', s
    if name == 'calcite_pillar':
        return 'purpur_pillar', 'purpur', 'calcite'
    return None


OPPOSITE = {'north': 'south', 'south': 'north', 'west': 'east', 'east': 'west'}


def states(name, props):
    """(Bedrock name or None for the table's, {state: value}) to set over the table's row."""
    p = props
    sides = {f'minecraft:connection_{d}': p.get(d) == 'true' for d in ('north', 'south', 'east', 'west')}
    if name.endswith(('_fence', 'glass_pane', '_bars')) or name == 'tripwire':
        return None, sides
    if name == 'fire':
        return None, {**sides, 'minecraft:connection_up': p['up'] == 'true'}
    if name == 'chorus_plant':
        return None, {f'minecraft:connection_{d}': v == 'true' for d, v in p.items()}
    if name == 'redstone_wire':
        return None, {f'redstone_{d}': p[d] for d in ('north', 'south', 'east', 'west')}
    if name.endswith('_stairs'):
        return None, {'minecraft:corner': 'none' if p['shape'] == 'straight' else p['shape']}
    if name == 'repeater':
        return None, {'locked': p['locked'] == 'true'}
    if name == 'hopper':
        # The table has it the other way round: the bit is set while a signal holds it.
        return None, {'toggle_bit': p['enabled'] == 'false'}
    if name == 'scaffolding':
        return None, {'bottom': p['bottom'] == 'true'}
    if name == 'moving_piston':
        return 'minecraft:moving_block', {}
    if name == 'piston_head':
        # Pistons count the sides the other way round.
        way = {'down': 0, 'up': 1, 'north': 3, 'south': 2, 'west': 5, 'east': 4}[p['facing']]
        sticky = 'sticky_' if p['type'] == 'sticky' else ''
        return f'minecraft:{sticky}piston_arm_collision', {'facing_direction': way}
    if name in ('water_cauldron', 'powder_snow_cauldron') and p['level'] == '1':
        return None, {'fill_level': 2}
    if name == 'mangrove_propagule' and p['hanging'] == 'false':
        # (A planted one is of no age; Java's is a full-grown one.)
        return None, {'propagule_stage': 0}
    if name.endswith('anvil'):
        # (They look the same from both sides; a player's own game puts them down this way round.)
        return None, {'minecraft:cardinal_direction': OPPOSITE[p['facing']]}
    if name == 'grindstone' and p['face'] != 'wall':
        return None, {'direction': {'south': 2, 'west': 3, 'north': 0, 'east': 1}[p['facing']]}
    if name == 'small_dripleaf':
        # (The table has them a quarter turned.)
        return None, {'minecraft:cardinal_direction': p['facing']}
    if name.endswith('_wall_hanging_sign'):
        return None, {'attached_bit': False, 'ground_sign_direction': 0}
    if name == 'brittle_ice':
        return 'minecraft:brittle_ice', {'age': int(p['age'])}
    if name == 'shelf_mushroom':
        return 'minecraft:shelf_mushroom', {'growth': int(p['age']), 'minecraft:cardinal_direction': p['facing']}
    if name == 'straw_bed':
        return 'minecraft:straw_bed', {'minecraft:cardinal_direction': p['facing'], 'head_piece_bit': p['part'] == 'head',
                                       'occupied_bit': p['occupied'] == 'true'}
    if name == 'ice_crystal':
        return 'minecraft:ice_crystal', {'minecraft:block_face': p['facing']}
    if name == 'icicle':
        return 'minecraft:icicle', {'attached_bit': p['attached'] == 'true', 'hanging': p['vertical_direction'] == 'down',
                                    'dripstone_thickness': p['thickness'].replace('tip_merge', 'merge')}
    return None, {}
