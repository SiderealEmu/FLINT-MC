#!/usr/bin/env python3
# Writes src/assets/item_looks.txt: how the Java client draws each item in an item display, which
# Bedrock clients are shown by a fox holding the item (src/bedrock/held.rs).
#
# One line for each way of drawing. The first is the commonest one of flat items and has no
# names (whatever is not listed is drawn that way):
#
#   flat|solid  context=rx,ry,rz/tx,ty,tz/sx,sy,sz ...  | item item:facing ...
#
# "flat" is a picture with a thickness, "solid" a model with depth. A context that is not
# there draws the item as it is. Behind an item's colon: the facing its block would have if
# it stood in the world the way the item is drawn.
#
#   python3 tools/gen_item_looks.py <Minecraft's client.jar>
import collections, json, os, sys, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONTEXTS = ['thirdperson_lefthand', 'thirdperson_righthand', 'firstperson_lefthand', 'firstperson_righthand',
            'head', 'gui', 'ground', 'fixed', 'on_shelf']
# Drawn by code, not by a model: the way their own models stand.
SPECIAL_FACING = {'chest': 'south'}

jar = zipfile.ZipFile(sys.argv[1])


def read(path):
    return json.loads(jar.read(f'assets/minecraft/{path}.json'))


def short(name):
    return name.split(':')[-1]


def parents(model):
    out = []
    while model:
        model = short(model)
        if model.startswith('builtin/'):
            return out, model
        out.append((model, read(f'models/{model}')))
        model = out[-1][1].get('parent')
    return out, None


def first(node):
    """The model of an item that nothing was done to, and the special renderer it has."""
    kind = short(node.get('type', ''))
    if kind == 'model':
        return node['model'], None
    if kind == 'special':
        return node['base'], short(node['model']['type'])
    if kind == 'composite':
        return first(node['models'][0])
    if kind == 'condition':
        return first(node['on_false'])
    if kind == 'select':
        return first(node.get('fallback') or node['cases'][0]['model'])
    if kind == 'range_dispatch':
        return first(node.get('fallback') or node['entries'][0]['model'])
    return None, None


def facing(name, model, special):
    """The facing of the block state drawn with the item's own model, unturned."""
    if special:
        return SPECIAL_FACING.get(special)
    path = f'assets/minecraft/blockstates/{name}.json'
    if path not in jar.namelist():
        return None
    names = {m for m, _ in parents(model)[0]}
    found = None
    for state, variant in json.loads(jar.read(path)).get('variants', {}).items():
        v = variant[0] if isinstance(variant, list) else variant
        props = dict(p.split('=') for p in state.split(',') if p)
        if 'facing' in props and short(v['model']) in names and not v.get('x') and not v.get('y'):
            # A block on the floor, not one on a wall.
            if props.get('face', 'floor') == 'floor':
                found = found or props['facing']
    return found


def number(v):
    return f'{v:g}'


groups = collections.defaultdict(list)
for path in sorted(jar.namelist()):
    if not path.startswith('assets/minecraft/items/') or path.endswith('/'):
        continue
    name = os.path.basename(path)[:-5]
    model, special = first(read(f'items/{name}')['model'])
    if not model:
        continue
    line, root = parents(model)
    shown = {}
    for _, m in line:
        for context, t in m.get('display', {}).items():
            shown.setdefault(context, t)
    parts = []
    for context in CONTEXTS:
        t = shown.get(context)
        if t is None and context.endswith('_lefthand'):
            t = shown.get(context.replace('left', 'right'))
        if t is None:
            continue
        three = [t.get('rotation', [0, 0, 0]), t.get('translation', [0, 0, 0]), t.get('scale', [1, 1, 1])]
        if three == [[0, 0, 0], [0, 0, 0], [1, 1, 1]]:
            continue
        parts.append(f'{context}=' + '/'.join(','.join(number(v) for v in w) for w in three))
    f = facing(name, model, special)
    groups[('flat' if root == 'builtin/generated' else 'solid') + ' ' + ' '.join(parts)].append(name + (f':{f}' if f else ''))

# The commonest way of flat items first.
common = max((k for k in groups if k.startswith('flat')), key=lambda k: len(groups[k]))
rows = sorted(groups.items(), key=lambda g: (g[0] != common, -len(g[1]), g[0]))
with open(os.path.join(ROOT, 'src/assets/item_looks.txt'), 'w', newline='\n') as f:
    for key, names in rows:
        f.write(key + ' | ' + ('' if key == common else ' '.join(names)) + '\n')
print(len(rows), 'ways,', sum(len(n) for _, n in rows), 'items')
