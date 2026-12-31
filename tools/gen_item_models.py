#!/usr/bin/env python3
# Writes src/assets/item_models.txt: with which of the game's models a Java client draws each item, for
# the places of screens that plugins draw (src/plugin/item_boards.rs). Only names of models and the
# numbers beside them are written down, no model is copied.
#
#   <look> | <item> <item>:<word> ...
#
# The look is the name of a model (`i` for item/<item>, `b` for block/<item>), or what an item's
# definition says, as JSON, for what is not one model; `$` in it stands for the word behind an item's
# colon, or for its name if there is none. An item that looks different as it is used, worn or loaded is listed as it is when nothing
# was done to it.
#
#   python3 tools/gen_item_models.py <Minecraft's client.jar>
import collections, json, os, re, sys, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
jar = zipfile.ZipFile(sys.argv[1])
HERE = 'assets/minecraft/items/'


def kind(node):
    return node['type'].split(':')[-1]


def first(node):
    """What of a definition an item has that nothing was done to."""
    k = kind(node)
    if k == 'condition':
        return first(node['on_false'])
    if k == 'select':
        return first(node.get('fallback') or node['cases'][0]['model'])
    if k == 'range_dispatch':
        return first(node.get('fallback') or node['entries'][0]['model'])
    if k == 'composite':
        return {**node, 'models': [first(m) for m in node['models']]}
    if k == 'model' and node.get('tints'):
        # (What a colour is if the stack says nothing of it.)
        return {**node, 'tints': [{'type': 'constant', 'value': t['default']} if 'default' in t else t for t in node['tints']]}
    return node


def short(v):
    """Without what goes without saying."""
    if isinstance(v, dict):
        return {k: short(o) for k, o in v.items()}
    if isinstance(v, list):
        return [short(o) for o in v]
    if isinstance(v, float) and v == int(v):
        return int(v)
    return v[10:] if isinstance(v, str) and v.startswith('minecraft:') else v


looks = collections.defaultdict(list)
for path in sorted(jar.namelist()):
    if not path.startswith(HERE) or not path.endswith('.json'):
        continue
    item = path[len(HERE):-5]
    look = short(first(json.loads(jar.read(path))['model']))
    if set(look) == {'type', 'model'} and look['type'] == 'model':
        name = {f'item/{item}': 'i', f'block/{item}': 'b'}.get(look['model'], look['model'])
        looks[name].append(item)
        continue
    text = json.dumps(look, separators=(',', ':'))
    assert '$' not in text and ' | ' not in text
    # The longest beginning of the item's name that is said in it: black_banner is `black`.
    words = item.split('_')
    word = next((w for n in range(len(words), 0, -1) if (w := '_'.join(words[:n])) in text), None)
    looks[text.replace(word, '$') if word else text].append(item if word in (None, item) else f'{item}:{word}')

with open(f'{ROOT}/src/assets/item_models.txt', 'w') as f:
    for look, items in sorted(looks.items(), key=lambda l: (len(l[0]) > 1, l[0])):
        f.write(f'{look} | {" ".join(items)}\n')
print(sum(map(len, looks.values())), 'items,', len(looks), 'looks')
