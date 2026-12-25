"""Where an item stack ends in a Java packet: `end(packet, place, names)`, `names` being the component types by number.

Nothing is made of the components, they are only stepped over. A component that is not known here raises KeyError.
"""
import os
import sys

sys.path[:0] = [os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')]
import chunk_compare
from javabot import rvi


def fixed(n): return lambda d, j: j + n


def var(d, j): return rvi(d, j)[1]


def string(d, j):
    n, j = rvi(d, j)
    return j + n


def nbt(d, j): return chunk_compare.skip_nbt_payload(d, j + 1, d[j]) if d[j] else j + 1


def rec(*parts):
    def go(d, j):
        for p in parts: j = p(d, j)
        return j
    return go


def many(of):
    def go(d, j):
        n, j = rvi(d, j)
        for _ in range(n): j = of(d, j)
        return j
    return go


def may(of): return lambda d, j: of(d, j + 1) if d[j] else j + 1


def holder(full):
    """An entry's number and 1, or 0 and the entry itself."""
    def go(d, j):
        n, j = rvi(d, j)
        return j if n else full(d, j)
    return go


def entries(d, j):
    """A tag, or entries by their numbers."""
    n, j = rvi(d, j)
    if n == 0: return string(d, j)
    for _ in range(n - 1): j = var(d, j)
    return j


def one_of(*kinds):
    """A number, and what comes with that kind."""
    def go(d, j):
        n, j = rvi(d, j)
        return kinds[n](d, j)
    return go


def effect_more(d, j):
    j = rec(var, var, flag, flag, flag)(d, j)
    return effect_more(d, j + 1) if d[j] else j + 1


flag, four, eight, unit = fixed(1), fixed(4), fixed(8), fixed(0)
sound = holder(rec(string, may(four)))
effect = rec(var, effect_more)
effects = many(one_of(rec(many(effect), four), entries, unit, rec(four, flag), sound))
burst = rec(var, many(four), many(four), flag, flag)
speeds = rec(var, four, four)
provider = lambda d, j: string(d, j + 1) if d[j] else j + 5
material, pattern = holder(rec(string, nbt)), holder(rec(string, nbt, flag))
names = {}


def profile(d, j):
    j = string(d, j + 17) if d[j] else rec(may(string), may(fixed(16)))(d, j + 1)
    j = many(rec(string, string, may(string)))(d, j)
    return rec(may(string), may(string), may(string), may(flag))(d, j)


def patch(d, j):
    n, j = rvi(d, j)
    gone, j = rvi(d, j)
    for _ in range(n):
        kind, j = rvi(d, j)
        j = COMPONENTS[names[kind]](d, j)
    for _ in range(gone): j = var(d, j)
    return j


item = rec(var, var, patch)
COMPONENTS = {
    'use_effects': rec(flag, flag, four), 'attribute_modifiers': many(rec(var, string, eight, var, var, one_of(unit, unit, nbt))),
    'custom_model_data': rec(many(four), many(flag), many(string), many(four)), 'tooltip_display': rec(flag, flag, many(var)), 'lore': many(nbt),
    'food': rec(var, four, flag), 'consumable': rec(four, var, may(sound), flag, effects), 'use_cooldown': rec(four, may(string)),
    'damage_resistant': entries, 'tool': rec(many(rec(entries, may(four), may(flag))), four, var, flag), 'weapon': rec(var, four),
    'attack_range': fixed(24), 'repairable': entries, 'death_protection': effects,
    'equippable': rec(var, may(sound), may(string), may(string), may(entries), fixed(5), may(sound)),
    'blocks_attacks': rec(four, four, many(rec(four, may(entries), four, four)), fixed(12), may(entries), may(sound), may(sound)),
    'piercing_weapon': rec(flag, flag, may(sound), may(sound)),
    'kinetic_weapon': rec(var, var, may(speeds), may(speeds), may(speeds), four, four, may(sound), may(sound)),
    'potion_contents': rec(may(var), may(four), many(effect), may(string)), 'suspicious_stew_effects': many(rec(var, var)),
    'writable_book_content': many(rec(string, may(string))),
    'written_book_content': rec(string, may(string), string, var, many(rec(nbt, may(nbt))), flag),
    'trim': rec(material, pattern), 'provides_trim_material': material, 'banner_patterns': many(rec(holder(rec(string, string)), var)),
    'instrument': holder(rec(sound, four, four, var, nbt)), 'lodestone_tracker': rec(may(rec(string, eight)), flag),
    'firework_explosion': burst, 'fireworks': rec(var, many(burst)), 'container': many(may(item)), 'block_state': many(rec(string, string)),
    'bees': many(rec(var, nbt, var, var)), 'compostable': provider, 'cooking_fuel': rec(provider, provider), 'brewing_fuel': rec(provider, provider),
    'mob_visibility': rec(entries, four), 'break_sound': sound, 'pot_decorations': rec(*[may(item)] * 4), 'jukebox_playable': holder(rec(sound, nbt, four, var)),
    'enchantments': many(rec(var, var)), 'stored_enchantments': many(rec(var, var)), 'dyed_color': four, 'enchantment_glint_override': flag,
    'minimum_attack_charge': four, 'profile': profile, 'potion_duration_scale': four, 'provides_banner_patterns': entries,
}
COMPONENTS.update({k: var for k in '''max_stack_size max_damage damage damage_type rarity repair_cost enchantable attack_animation interact_animation
additional_trade_cost block_transformer villager_food dye map_id map_post_processing ominous_bottle_amplifier base_color'''.split()})
COMPONENTS.update({k: rec(var, var) for k in ('attack_animation', 'interact_animation')})
COMPONENTS.update({k: unit for k in 'unbreakable creative_slot_lock intangible_projectile glider waxed'.split()})
COMPONENTS.update({k: string for k in 'item_model tooltip_style note_block_sound'.split()})
COMPONENTS.update({k: item for k in ('use_remainder', 'sulfur_cube_content')})
COMPONENTS.update({k: many(item) for k in ('charged_projectiles', 'bundle_contents')})
COMPONENTS.update({k: rec(var, nbt) for k in ('entity_data', 'block_entity_data')})
COMPONENTS.update({k: nbt for k in 'custom_data custom_name item_name map_decorations debug_stick_state recipes bucket_entity_data lock container_loot dispense_behavior'.split()})


def parts(d, j, by_number):
    """The stack that begins there, whatever order its components are in."""
    end(d, j, by_number)
    n, j = rvi(d, j)
    if n == 0: return 'nothing'
    kind, j = rvi(d, j)
    has, j = rvi(d, j)
    gone, j = rvi(d, j)
    out = []
    for _ in range(has):
        c, k = rvi(d, j)
        j = COMPONENTS[names[c]](d, k)
        out.append(f'{names[c]}={d[k:j].hex()}')
    for _ in range(gone):
        c, j = rvi(d, j)
        out.append(f'no {names[c]}')
    return ' '.join([f'{n} of #{kind}', *sorted(out)])


def end(d, j, by_number):
    if not names: names.update({i: n.removeprefix('minecraft:') for i, n in by_number.items()})
    n, j = rvi(d, j)
    return patch(d, var(d, j)) if n else j
