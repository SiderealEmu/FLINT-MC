#!/usr/bin/env python3
# Writes src/assets/bedrock_creative.bin: the Bedrock creative inventory (groups and items, in the
# order Mojang's Bedrock Dedicated Server sends them) as Java items, so that a creative pick
# becomes an ordinary Java item stack.
#
#   cd tools/bedrock_diff && ./bedrock_diff run -bds <bds dir> -only join -out /tmp/ref
#   python3 tools/gen_bedrock_creative.py /tmp/ref/join.bds.Joiner.jsonl
#
# Run it again when the Bedrock version changes, after gen_items.py (it reads the Bedrock id of
# each Java item from src/data/items_gen.rs). The join script of bedrock_diff compares the list
# Flint sends with Mojang's.
#
# Format (little-endian, s8 = length byte + text), read by `creative()` in src/bedrock/item.rs:
#   u16 groups, each: u8 tab, s8 name, u16 icon (a Java item, 0xffff for none)
#   u16 items, each: u16 Java item, u16 group, u8 kind, then by kind:
#     0 nothing                      5 u8 dye, a rocket with one star of it (255: without a star)
#     1 s8 enchantment, u8 level     6 u8 dye, a firework star
#     2 s8 potion                    7 u8 Bedrock meta, a suspicious stew
#     3 s8 goat horn instrument      8 nothing, the ominous banner
#     4 u8 ominous bottle level      9 u16 the meta Bedrock lists it with (it has two of an
#                                      item Java has one of)
#   Dyes are Java's (0 white).
import json, os, re, struct, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ITEM_RS = open(os.path.join(ROOT, 'src/bedrock/item.rs')).read()


def packet(path, name):
    for line in open(path):
        d = json.loads(line)
        if d.get('packet') == name and d.get('from') != 'client':
            return d['data']
    sys.exit(f'{path}: no {name} packet')


def entries(v):
    """In the order they were sent."""
    return sorted(v.values() if isinstance(v, dict) else v, key=lambda e: e['Place'])


def names(const):
    """A list of names in src/bedrock/item.rs."""
    body = re.search(rf'const {const}: \[&str; \d+\] = \[(.*?)\];', ITEM_RS, re.S).group(1)
    return re.findall(r'"([^"]*)"', body)


def java_items(ids):
    """(Bedrock name, meta) -> Java item id."""
    out = {}
    src = open(os.path.join(ROOT, 'src/data/items_gen.rs')).read()
    table = src[src.index('ItemInfo {'):]
    by_id = {v: k for k, v in ids.items()}
    found = re.findall(r'ItemInfo \{ name: "([^"]+)".*?bedrock_id: (-?\d+), bedrock_meta: (\d+)', table)
    java = {}
    for i, (name, bid, meta) in enumerate(found):
        java[name] = i
        if int(bid) in by_id:
            out.setdefault((by_id[int(bid)], int(meta)), i)
    return out, java


def s8(s):
    b = s.encode()
    return bytes([len(b)]) + b


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: gen_bedrock_creative.py <join.bds.Joiner.jsonl>')
    ids = {e['Name']: e['RuntimeID'] for e in (lambda v: v.values() if isinstance(v, dict) else v)(packet(sys.argv[1], 'ItemRegistry')['Items'])}
    items, java = java_items(ids)
    content = packet(sys.argv[1], 'CreativeContent')
    potions, enchantments, horns = names('POTIONS'), names('ENCHANTMENTS'), names('GOAT_HORNS')

    def entry(e):
        """Java item id, kind and the kind's bytes; None when Java has no such item."""
        name, meta, nbt = e['NetworkID'], e['MetadataValue'], e['NBTData'] or {}
        short = str(name).removeprefix('minecraft:')
        if short in ('potion', 'splash_potion', 'lingering_potion'):
            return java[short], 2, s8(potions[meta])
        if short == 'arrow' and meta:
            return java['tipped_arrow'], 2, s8(potions[meta - 1])
        if short == 'enchanted_book':
            (ench,) = nbt['ench']
            return java[short], 1, s8(enchantments[ench['id']]) + bytes([ench['lvl']])
        if short == 'goat_horn':
            return java[short], 3, s8(horns[meta])
        if short == 'ominous_bottle':
            return java[short], 4, bytes([meta])
        if short == 'firework_rocket':
            stars = nbt['Fireworks']['Explosions']
            return java[short], 5, bytes([15 - int(stars[0]['FireworkColor'], 16) if stars else 255])
        if short == 'firework_star':
            return java[short], 6, bytes([15 - int(nbt['FireworksItem']['FireworkColor'], 16)])
        if short == 'suspicious_stew':
            return java[short], 7, bytes([meta])
        if short == 'banner' and nbt.get('Type') == 1:
            return java['white_banner'], 8, b''
        if short == 'empty_map' and meta == 0:
            return java['map'], 9, struct.pack('<H', meta)
        if short == 'empty_map':
            return java['map'], 0, b''
        if nbt and nbt != {'Type': 0}:
            return None
        found = items.get((name, meta))
        return None if found is None else (found, 0, b'')

    out, skipped = bytearray(), []
    groups = entries(content['Groups'])
    out += struct.pack('<H', len(groups))
    for g in groups:
        icon = items[g['Icon']['NetworkID'], 0] if g['Icon']['Count'] else 0xFFFF
        out += bytes([g['Category']]) + s8(g['Name']) + struct.pack('<H', icon)
    listed = []
    for e in entries(content['Items']):
        found = entry(e['Item'])
        if found is None:
            skipped.append((e['Item']['NetworkID'], e['Item']['MetadataValue'], e['Item']['NBTData']))
        else:
            listed.append((e['GroupIndex'], *found))
    out += struct.pack('<H', len(listed))
    for group, item, kind, extra in listed:
        out += struct.pack('<HHB', item, group, kind) + extra
    path = os.path.join(ROOT, 'src', 'assets', 'bedrock_creative.bin')
    open(path, 'wb').write(out)
    print(f'{path}: {len(groups)} groups, {len(listed)} items, {len(out)} bytes; Java has no {skipped}')


if __name__ == '__main__':
    main()
