# Writes assets/recipe_unlocks.txt from vanilla's recipe advancements (data/minecraft/advancement/
# recipes/**): which recipes a player learns, and when.
#
#   python3 tools/gen_recipe_unlocks.py <extracted data pack: .../data/minecraft> assets/recipe_unlocks.txt
#
# One line per advancement: the reward recipes, then tab-separated criteria, any one of which
# unlocks them (every recipe advancement has a single requirement group):
#   inv:<pred>;<pred>   inventory_changed: each predicate matched by some inventory item;
#                       a predicate is "#tag" or "item|item|..."
#   slots:<n>           inventory_changed: at least n occupied slots
#   water               enter_block water (boats)
#   tick                every tick (unlocked at once)
import json, glob, os, sys

src, out = sys.argv[1], sys.argv[2]
strip = lambda s: s[10:] if s.startswith('minecraft:') else s
lines = []
for f in sorted(glob.glob(os.path.join(src, 'advancement/recipes/**/*.json'), recursive=True)):
    d = json.load(open(f))
    rewards = [strip(r) for r in d.get('rewards', {}).get('recipes', [])]
    if not rewards:
        continue
    crits = []
    for c in d['criteria'].values():
        t, cond = c['trigger'], c.get('conditions', {})
        if t == 'minecraft:inventory_changed':
            if 'slots' in cond:
                crits.append('slots:%d' % cond['slots']['occupied']['min'])
            preds = []
            for p in cond.get('items', []):
                it = p['items']
                if isinstance(it, str):
                    preds.append('#' + strip(it[1:]) if it.startswith('#') else strip(it))
                else:
                    preds.append('|'.join(strip(x) for x in it))
            if preds:
                crits.append('inv:' + ';'.join(preds))
        elif t == 'minecraft:enter_block':
            assert strip(cond['blocks']) == 'water', f
            crits.append('water')
        elif t == 'minecraft:tick':
            crits.append('tick')
    lines.append(' '.join(rewards) + '\t' + '\t'.join(crits))
open(out, 'w').write('\n'.join(lines) + '\n')
print(len(lines), 'recipe advancements')
