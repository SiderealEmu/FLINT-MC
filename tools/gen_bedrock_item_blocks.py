#!/usr/bin/env python3
# Writes src/assets/bedrock_item_blocks.txt: the block runtime id Mojang's Bedrock Dedicated Server
# puts on each item, one "item id" pair per line (0 for items that are not block items).
#
# A Bedrock item stack carries the runtime id (the state hash) of the block it places. The game
# only shows a recipe when its result carries the very id Mojang's server uses for that item,
# and that id cannot be worked out from Java's data: it is the chest facing north, the furnace
# facing south, the barrel facing down, and 0 for doors, signs and beds, which are plain items
# on Bedrock. So the ids are read from what Mojang's server sends: its creative inventory and
# its recipe results.
#
#   cd tools/bedrock_diff && ./bedrock_diff run -bds <bds dir> -only join -out /tmp/ref
#   python3 tools/gen_bedrock_item_blocks.py /tmp/ref/join.bds.Joiner.jsonl
#
# Run it again when the Bedrock version changes (the join script of bedrock_diff fails on
# "ItemBlocks" differences when the table is out of date).
import json, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def packet(path, name):
    for line in open(path):
        d = json.loads(line)
        if d.get('packet') == name and d.get('from') != 'client':
            return d['data']
    sys.exit(f'{path}: no {name} packet')


def entries(v):
    return v.values() if isinstance(v, dict) else v


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: gen_bedrock_item_blocks.py <join.bds.Joiner.jsonl>')
    src = sys.argv[1]
    blocks = {}

    def add(item):
        name, block = item['NetworkID'], item['BlockRuntimeID']
        if not isinstance(name, str) or not name.startswith('minecraft:'):
            return
        if blocks.setdefault(name, block) != block:
            sys.exit(f'{name} has two block ids: {blocks[name]} and {block}')

    for e in entries(packet(src, 'CreativeContent')['Items']):
        add(e['Item'])
    crafting = packet(src, 'CraftingData')
    for kind in ('ShapedRecipes', 'ShapelessRecipes', 'UserDataShapelessRecipes'):
        for r in entries(crafting[kind]):
            for item in r['Output']:
                add(item)
    for r in entries(crafting['SmithingTransformRecipes']):
        add(r['Result'])

    out = os.path.join(ROOT, 'src', 'assets', 'bedrock_item_blocks.txt')
    with open(out, 'w') as f:
        for name in sorted(blocks):
            f.write(f"{name.removeprefix('minecraft:')} {blocks[name] & 0xffffffff}\n")
    print(f'{out}: {len(blocks)} items, {sum(1 for b in blocks.values() if b)} with a block')


if __name__ == '__main__':
    main()
