#!/usr/bin/env python3
"""Do villagers offer the same when a data pack makes up all their trades?

  trades_fuzz.py pack SEED OUT.zip                      a pack with random trades for every profession and level
  trades_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD       asks two servers that were started with it

Trades are read when a world starts, so the pack has to be there by then (`initial_enabled_packs`). Every
set has a random sequence of its own, so that both servers draw the same. A villager of each kind is turned
by a zombie, which keeps its offers, and those are compared.
"""
import json
import os
import random
import re
import sys
import time
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from loot_fuzz import ENCHANT_TAGS, ENCHANTS, ITEMS, SMELTS, Tables, in_order, stacks
from vanilla_run import Rcon

JOBS = 'armorer butcher cartographer cleric farmer fisherman fletcher leatherworker librarian mason shepherd toolsmith weaponsmith'.split()
TYPES = ['desert', 'jungle', 'plains', 'savanna', 'snow', 'swamp', 'taiga']
# (More than a stack gives nothing at all: vanilla then cannot even write the offers down.)
SINGLE = re.compile('on_a_stick|sword|pickaxe|axe|hoe|shovel|spear|bow|trident|mace|rod|shears|enchanted_book|helmet|chestplate|leggings|boots|potion|stew|soup|shulker_box|bundle|horn|disc|elytra|shield|armor|bucket|saddle|boat|minecart|cake|_bed|steel|totem|writable|brush|spyglass|harness|written')
PIECES = [{'potion_contents': {'potion': 'water'}}, {'custom_data': {'a': 1}}, {'custom_name': 'x'}, {'enchantments': {'mending': 1}}, {'damage': 3}, {'dyed_color': 255}, {'max_stack_size': 3}]


def cost(r, t):
    out = {'id': 'minecraft:' + r.choice(['emerald'] * 6 + ITEMS + SMELTS)}
    if r.random() < 0.9: out['count'] = t.whole(*r.choice([(1, 20), (1, 20), (-1, 3), (40, 90)]))
    if r.random() < 0.15: out['components'] = r.choice(PIECES)
    return out


def trade(r):
    t = Tables(r, 'trade')
    gives = {'id': 'minecraft:' + r.choice(ITEMS + SMELTS + ['enchanted_book', 'book', 'potion', 'suspicious_stew'])}
    if r.random() < 0.5 and not SINGLE.search(gives['id']): gives['count'] = r.randint(1, 16)
    if r.random() < 0.2: gives['components'] = r.choice(PIECES[:-1])
    out = {'wants': cost(r, t), 'gives': gives}
    if r.random() < 0.3: out['additional_wants'] = cost(r, t)
    if r.random() < 0.6: out['max_uses'] = t.whole(-1, 20)
    if r.random() < 0.6: out['xp'] = t.whole(-2, 30)
    if r.random() < 0.6: out['reputation_discount'] = t.broken(-0.2, 1)
    if r.random() < 0.3:
        kinds = r.sample(TYPES, r.randint(1, 5))
        out['merchant_predicate'] = r.choice([t.condition(), {'type': 'entity_properties', 'entity': 'this', 'predicate': {'predicates': {'villager/variant': r.choice([kinds, kinds[0]])}}}])
    if r.random() < 0.6: out['given_item_modifier'] = t.modifier() if r.random() < 0.6 else [t.modifier() for _ in range(r.randint(1, 3))]
    if gives['id'].endswith('book') and r.random() < 0.8:
        out['given_item_modifier'] = {'type': 'enchant_randomly', 'options': t.enchantments(), 'include_additional_cost_component': r.random() < 0.8, 'only_compatible': False}
    if r.random() < 0.4: out['double_trade_price_enchantments'] = r.choice(['#minecraft:double_trade_price', '#minecraft:' + r.choice(ENCHANT_TAGS), r.sample(ENCHANTS, 4), r.choice(ENCHANTS)])
    return out


def pack(seed, path):
    z = zipfile.ZipFile(path, 'w')
    z.writestr('pack.mcmeta', json.dumps({'pack': {'description': 'trades_fuzz.py', 'min_format': 100, 'max_format': 9999}}))
    for job in JOBS:
        for level in range(1, 6):
            names = []
            for i in range(8):
                name = f'{job}_{level}_{i}'
                r = random.Random(f'{seed} {name}')
                t = trade(r)
                # (There are no loot tables yet when trades are read.)
                while 'loot_table' in json.dumps(t): t = trade(r)
                names.append('t:' + name)
                z.writestr(f'data/t/villager_trade/{name}.json', json.dumps(t))
            r = random.Random(f'{seed} {job} {level}')
            trades = names if r.random() < 0.5 else '#t:' + f'{job}_{level}'
            if r.random() < 0.05: trades = names[0]
            z.writestr(f'data/t/tags/villager_trade/{job}_{level}.json', json.dumps({'values': names}))
            some = {'trades': trades, 'amount': Tables(r, 'trade').whole(2, 9, 1) if r.random() < 0.5 else 8, 'random_sequence': f't:{job}_{level}'}
            if r.random() < 0.3: some['allow_duplicates'] = True
            z.writestr(f'data/minecraft/trade_set/{job}/level_{level}.json', json.dumps(some))
    z.close()


def ask(con):
    for c in ('forceload add 0 0', 'gamerule spawn_mobs false', 'difficulty hard', 'gamerule advance_time false', 'time set midnight', 'gamerule mob_drops false', 'gamerule advance_weather false',
              'weather clear', 'tick freeze', 'random reset *', 'scoreboard objectives add lf dummy', 'scoreboard players set #x lf 3', "data merge storage lootfuzz:s {n:5,f:2.5f,l:[1,2,3],o:{n:7b,m:1},text:'t'}"):
        con.cmd(c)
    time.sleep(1)
    con.cmd('kill @e[type=!player]')
    con.cmd('summon zombie 0 100 4 {NoAI:1b,NoGravity:1b,Tags:["turner"],PersistenceRequired:1b}')
    out = {}
    for job in JOBS:
        for level in range(1, 6):
            kind = random.Random(f'{job} {level}').choice(TYPES)
            con.cmd(f'summon villager 0 100 0 {{NoAI:1b,NoGravity:1b,Tags:["tr"],CustomName:"who",VillagerData:{{profession:{job},type:{kind},level:{level}}}}}')
            con.cmd('damage @e[tag=tr,limit=1] 1000 mob_attack by @e[tag=turner,limit=1]')
            said = con.cmd('data get entity @e[type=zombie_villager,limit=1] Offers.Recipes')
            con.cmd('kill @e[type=zombie_villager]')
            con.cmd('kill @e[type=villager]')
            out[job, level] = stacks(in_order(said.split('entity data: ', 1)[-1]))
    return out


def main():
    if sys.argv[1] == 'pack':
        return pack(sys.argv[2], sys.argv[3])
    a, b = (ask(Rcon(int(p), sys.argv[3])) for p in sys.argv[1:3])
    differ = offers = 0
    for k in a:
        offers += len(a[k])
        if a[k] == b[k]: continue
        differ += 1
        print(*k, f'({len(a[k])} offers, {len(b[k])} on Flint)')
        for x, y in [(x, y) for x, y in zip(a[k], b[k]) if x != y][:2]: print(f'   vanilla {x[:700]}\n   flint   {y[:700]}')
    print(f'{len(a)} kinds of villagers, {offers} offers, {differ} kinds differ')


if __name__ == '__main__':
    main()
