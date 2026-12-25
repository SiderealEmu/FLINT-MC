#!/usr/bin/env python3
"""Clicks at random in every screen that holds items, the same clicks on a vanilla server and on
Flint, and compares what is in each slot and on the cursor after every single click.

  click_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed] [screen ...]

Both servers: a fresh superflat world, offline mode, spawn protection off. A round fills a screen
and the player's inventory with things that go together (what one recipe takes, or anything), makes
about 25 moves (clicks, shift clicks, number keys, throwing, dragging, double clicks, buttons,
names) and ends with closing the screen; what lies on the ground then is compared too. Time stands
still (`/tick freeze`), so that furnaces and hoppers wait. A round is the same for the same seed.

Every click carries a wrong state number, which both servers answer with the whole screen.
"""
import json
import os
import random
import re
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from javabot import rvi, st, vi
from java_diff import Bot
from vanilla_run import Rcon

AT = (2, -60, 2)
# A screen: how it is made, its own slots, the slots the items of the block are in, and the
# families of things that belong into it.
ANY = ['dirt', 'stone', 'ender_pearl', 'diamond_sword', 'iron_helmet', 'oak_log', 'coal', 'stick', 'snowball', 'elytra', 'shulker_box',
       'dirt[max_stack_size=5]', 'stick[max_stack_size=99]', 'stone[custom_name="Rock"]', 'diamond_sword[damage=100]', 'potion[potion_contents="minecraft:water"]',
       'shield', 'bundle[bundle_contents=[{id:"minecraft:dirt",count:10}]]', 'bundle', 'carved_pumpkin', 'arrow', 'iron_boots[enchantments={"minecraft:binding_curse":1}]',
       'shulker_box[container=[{slot:0,item:{id:"minecraft:dirt",count:3}}]]', 'egg', 'white_banner']
FUEL = ['coal', 'lava_bucket', 'stick', 'bucket', 'beef', 'raw_iron', 'wet_sponge', 'sand', 'iron_ingot', 'oak_log', 'charcoal', 'blaze_rod', 'dirt']
BREW = ['glass_bottle', 'potion[potion_contents="minecraft:water"]', 'splash_potion[potion_contents="minecraft:awkward"]', 'nether_wart', 'blaze_powder', 'gunpowder', 'dragon_breath', 'redstone', 'dirt']
CRAFTS = [
    ['oak_log', 'oak_planks', 'stick', 'coal', 'cobblestone'], ['iron_ingot', 'stick', 'gold_ingot', 'iron_nugget'], ['honey_bottle', 'sugar', 'milk_bucket', 'wheat', 'egg'],
    ['paper', 'gunpowder', 'blue_dye', 'firework_star', 'diamond', 'glowstone_dust'], ['leather_helmet', 'red_dye', 'blue_dye', 'leather_boots[dyed_color=255]', 'white_wool'],
    ['written_book[written_book_content={title:"T",author:"A",pages:["x"]}]', 'writable_book', 'written_book[written_book_content={title:"T",author:"A",generation:2,pages:["x"]}]', 'book'],
    ['iron_sword[damage=100]', 'iron_sword[damage=30]', 'iron_helmet[damage=20]', 'iron_sword[enchantments={"minecraft:sharpness":2,"minecraft:vanishing_curse":1},damage=90]', 'fishing_rod[damage=9]'],
    ['white_banner[banner_patterns=[{pattern:"minecraft:cross",color:"red"}]]', 'white_banner', 'shield', 'red_banner', 'shield[damage=30]'],
    ['arrow', 'lingering_potion[potion_contents="minecraft:swiftness"]', 'spectral_arrow', 'glowstone_dust'],
    ['shulker_box[container=[{slot:0,item:{id:"minecraft:dirt",count:3}}]]', 'red_dye', 'blue_shulker_box', 'bundle[bundle_contents=[{id:"minecraft:dirt",count:10}]]', 'green_dye'],
    ['brick', 'arms_up_pottery_sherd', 'prize_pottery_sherd', 'decorated_pot'], ['brown_mushroom', 'red_mushroom', 'bowl', 'poppy', 'dandelion', 'allium'],
    ['filled_map[map_id=0]', 'map', 'paper', 'compass'], ['oak_planks', 'oak_planks', 'crafting_table', 'iron_ingot', 'redstone', 'stick'],
    ['iron_block', 'gold_block', 'diamond_block', 'slime_block', 'hay_block', 'honeycomb_block'], ['goat_horn', 'tipped_arrow[potion_contents="minecraft:poison"]', 'bamboo', 'bamboo_block'],
]
ANVIL = [['iron_sword[damage=100]', 'iron_ingot', 'iron_sword[damage=30]', 'enchanted_book[stored_enchantments={"minecraft:sharpness":3}]', 'enchanted_book[stored_enchantments={"minecraft:smite":5}]'],
         ['diamond_pickaxe[damage=500,repair_cost=7]', 'diamond', 'enchanted_book[stored_enchantments={"minecraft:mending":1,"minecraft:fortune":2}]', 'diamond_pickaxe[enchantments={"minecraft:silk_touch":1}]', 'name_tag'],
         ['elytra[damage=300]', 'phantom_membrane', 'enchanted_book[stored_enchantments={"minecraft:unbreaking":3}]', 'dirt', 'dirt[custom_name="Dust"]'],
         ['enchanted_book[stored_enchantments={"minecraft:protection":2}]', 'enchanted_book[stored_enchantments={"minecraft:protection":2,"minecraft:thorns":1}]', 'wolf_armor[damage=9]', 'armadillo_scute', 'turtle_helmet[damage=9]', 'turtle_scute']]
GRIND = [['iron_sword[damage=100]', 'iron_sword[damage=30]', 'enchanted_book[stored_enchantments={"minecraft:sharpness":3}]', 'iron_sword[enchantments={"minecraft:sharpness":3,"minecraft:vanishing_curse":1}]', 'dirt'],
         ['bow[enchantments={"minecraft:power":3}]', 'bow', 'bow[damage=50,repair_cost=3,custom_name="B"]', 'enchanted_book[stored_enchantments={"minecraft:binding_curse":1}]', 'carved_pumpkin[enchantments={"minecraft:binding_curse":1}]']]
LOOM = [['white_banner', 'red_banner[banner_patterns=[{pattern:"minecraft:cross",color:"white"}]]', 'red_dye', 'blue_dye', 'creeper_banner_pattern', 'flower_banner_pattern', 'dirt']]
STONE = [['stone', 'cobblestone', 'copper_block', 'sandstone', 'dirt', 'quartz_block', 'oxidized_copper']]
SMITH = [['netherite_upgrade_smithing_template', 'diamond_sword[damage=5]', 'netherite_ingot', 'diamond_chestplate[enchantments={"minecraft:protection":1}]', 'coast_armor_trim_smithing_template', 'iron_ingot', 'redstone', 'iron_boots', 'dirt'],
         ['coast_armor_trim_smithing_template', 'iron_boots', 'iron_boots[trim={pattern:"minecraft:coast",material:"minecraft:iron"}]', 'iron_ingot', 'leather_helmet', 'emerald']]
CARTO = [['filled_map[map_id=0]', 'map', 'paper', 'glass_pane', 'dirt', 'filled_map']]
ENCH = [['book', 'lapis_lazuli', 'iron_sword', 'dirt', 'iron_boots', 'enchanted_book']]
SCREENS = {
    'inventory': (None, 46, 0, CRAFTS), 'chest': ('chest', 27, 27, [ANY]), 'double chest': ('chest[facing=north,type=left]', 54, 27, [ANY]), 'barrel': ('barrel', 27, 27, [ANY]),
    'shulker box': ('shulker_box', 27, 27, [ANY]), 'ender chest': ('ender_chest', 27, 0, [ANY]), 'dispenser': ('dispenser', 9, 9, [ANY]), 'hopper': ('hopper', 5, 5, [ANY]),
    'furnace': ('furnace', 3, 3, [FUEL]), 'blast furnace': ('blast_furnace', 3, 3, [FUEL]), 'smoker': ('smoker', 3, 3, [FUEL]), 'brewing stand': ('brewing_stand', 5, 5, [BREW]),
    'crafting table': ('crafting_table', 10, 0, CRAFTS), 'crafter': ('crafter', 9, 9, CRAFTS), 'anvil': ('anvil', 3, 0, ANVIL), 'grindstone': ('grindstone[face=floor]', 3, 0, GRIND),
    'loom': ('loom', 4, 0, LOOM), 'stonecutter': ('stonecutter', 2, 0, STONE), 'smithing table': ('smithing_table', 4, 0, SMITH), 'cartography table': ('cartography_table', 3, 0, CARTO),
    'enchanting table': ('enchanting_table', 2, 0, ENCH), 'beacon': ('beacon', 1, 0, [['iron_ingot', 'emerald', 'dirt', 'netherite_ingot']]),
    'chest cart': ('@chest_minecart', 27, 27, [ANY]), 'hopper cart': ('@hopper_minecart', 5, 5, [ANY]), 'chest boat': ('@oak_chest_boat', 27, 27, [ANY]),
    'donkey': ('@donkey', 17, 15, [ANY + ['saddle', 'iron_horse_armor']]), 'llama': ('@llama', 17, 15, [ANY + ['white_carpet', 'red_carpet', 'saddle']]),
    'horse': ('@horse', 2, 0, [['saddle', 'iron_horse_armor', 'diamond_horse_armor', 'dirt', 'leather_horse_armor']]),
    'villager': ('@villager', 3, 0, [['emerald', 'wheat', 'bread', 'book', 'iron_sword[damage=3]', 'dirt']]),
}
OFFERS = ('Offers:{Recipes:[{buy:{id:"wheat",count:5},sell:{id:"emerald",count:1},maxUses:6},{buy:{id:"emerald",count:3},buyB:{id:"book",count:1},sell:{id:"bread",count:2},maxUses:4},'
          '{buy:{id:"emerald",count:1},sell:{id:"iron_sword",count:1},maxUses:1}]},VillagerData:{type:"plains",profession:"farmer",level:5}')
WRONG = 31234


def count_for(rnd, item):
    stack = re.search(r'max_stack_size=(\d+)', item)
    base = item.split('[')[0]
    most = int(stack[1]) if stack else MOST.get('minecraft:' + base, 64)
    return rnd.choice([1, 1, 2, most, most, rnd.randint(1, most)]) if most > 1 else 1


def plan(seed, wanted):
    """What a round does: (screen, commands before it, moves)."""
    rnd = random.Random(seed)
    name = rnd.choice(wanted)
    what, own, inside, families = SCREENS[name]
    pool = rnd.choice(families)
    if len(pool) > 6:
        pool = rnd.sample(pool, rnd.randint(4, 7))
    if rnd.random() < 0.25:
        pool = pool + rnd.sample(ANY, 2)
    full = rnd.random() < 0.2
    cmds = ['clear Actor', f'gamemode {rnd.choice(["survival"] * 3 + ["creative"])} Actor', 'setblock 2 -60 2 air', 'setblock 3 -60 2 air', 'kill @e[type=!player]', 'kill @e[type=item]', 'xp set Actor 100 levels',
            'item fill entity Actor enderchest.* with air', 'item replace entity Actor enderchest.3 with dirt 9']
    for slot in range(36):
        if full or rnd.random() < 0.45:
            i = rnd.choice(pool)
            cmds.append(f'item replace entity Actor container.{slot} with {i} {count_for(rnd, i)}')
    if rnd.random() < 0.3:
        cmds.append(f'item replace entity Actor weapon.offhand with {rnd.choice(["shield", "dirt 40", "stick"])}')
    if rnd.random() < 0.3:
        cmds.append(f'item replace entity Actor armor.{rnd.choice(["head", "feet"])} with {rnd.choice(["iron_helmet", "dirt", "iron_boots"])}')
    if what and what[0] == '@':
        extra = {'villager': OFFERS, 'donkey': 'Tame:1b,ChestedHorse:1b', 'llama': 'Tame:1b,ChestedHorse:1b,Strength:5,Variant:0', 'horse': 'Tame:1b,Variant:0'}.get(name, '')
        cmds.append(f'summon {what[1:]} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,Tags:["it"],{extra}}}')
    elif what:
        cmds.append(f'setblock 2 -60 2 {what}')
        if name == 'double chest':
            cmds.append('setblock 3 -60 2 chest[facing=north,type=right]')
    for slot in range(inside):
        if full or rnd.random() < 0.4:
            i = rnd.choice(pool)
            if what[0] == '@':
                cmds.append(f'item replace entity @e[tag=it,limit=1] {"horse" if name in ("donkey", "llama") else "container"}.{slot} with {i} {count_for(rnd, i)}')
            else:
                cmds.append(f'item replace block 2 -60 2 container.{slot} with {i} {count_for(rnd, i)}')
    slots = own + 36 if name != 'inventory' else 46
    near = lambda: rnd.randrange(own) if rnd.random() < 0.55 else rnd.randrange(slots)
    moves = []
    for _ in range(rnd.randint(10, 30)):
        r = rnd.random()
        if r < 0.40:
            moves.append(('click', near(), rnd.choice((0, 0, 1)), 0))
        elif r < 0.56:
            moves.append(('click', near(), rnd.choice((0, 0, 1)), 1))
        elif r < 0.68:
            moves.append(('click', near(), rnd.choice((0, 1, 2, 3, 4, 5, 6, 7, 8, 40)), 2))
        elif r < 0.73:
            moves.append(('click', near(), rnd.choice((0, 1)), 4))
        elif r < 0.76:
            moves.append(('click', -999, rnd.choice((0, 1)), 0))
        elif r < 0.78:
            moves.append(('click', near(), 2, 3))
        elif r < 0.86:
            kind = rnd.choice((0, 0, 1, 1, 2))
            moves.append(('click', -999, kind * 4, 5))
            for s in rnd.sample(range(slots), rnd.randint(1, 5)) if rnd.random() < 0.5 else [near() for _ in range(rnd.randint(1, 5))]:
                moves.append(('click', s, kind * 4 + 1, 5))
            if rnd.random() < 0.95:
                moves.append(('click', -999, kind * 4 + 2, 5))
        elif r < 0.94 or name not in ('stonecutter', 'loom', 'anvil', 'crafter', 'villager'):
            s = near()
            if rnd.random() < 0.7:
                moves.append(('click', s, 0, 0))
            moves.append(('click', s, rnd.choice((0, 0, 0, 1)), 6))
        if rnd.random() < 0.3:
            if name in ('stonecutter', 'loom'):
                moves.append(('button', rnd.randrange(30)))
            elif name == 'anvil':
                moves.append(('name', rnd.choice(['', 'Abc', 'x' * 50, 'y' * 51, 'a§b', 'Dust', '  '])))
            elif name == 'crafter':
                moves.append(('toggle', rnd.randrange(9), rnd.random() < 0.4))
            elif name == 'villager':
                moves.append(('trade', rnd.randrange(3)))
    return name, cmds, moves


def in_order(d):
    """A screen's bytes with the enchantments of each item in order (vanilla's order is that of
    a hash map, another one on every start)."""
    d = bytearray(d)
    for i in range(len(d) - 1):
        n = d[i + 1]
        if d[i] in (13, 46) and 2 <= n <= 8 and i + 2 + 2 * n <= len(d):
            pairs = [bytes(d[k:k + 2]) for k in range(i + 2, i + 2 + 2 * n, 2)]
            if all(e < 64 and 0 < level <= 5 for e, level in pairs):
                d[i + 2:i + 2 + 2 * n] = b''.join(sorted(pairs))
    return d.hex()


class Clicker(Bot):
    def __init__(self, name):
        self.shown, self.extra, self.closed = [], {}, 0
        super().__init__(name)

    def on_packet(self, pid, data):
        if self.state == 'play':
            if pid == 19:
                _, j = rvi(data, 0)
                _, j = rvi(data, j)
                self.shown.append(in_order(data[j:]))
            elif pid == 20:
                _, j = rvi(data, 0)
                k, v = struct.unpack('>hh', data[j:j + 4])
                self.extra[k] = v
            elif pid in (61, 43):
                self.extra = {}
                self.window = rvi(data, 0)[0]
            elif pid == 18:
                self.closed += 1
        if pid not in (61, 19) or self.state != 'play':
            super().on_packet(pid, data)

    def norm(self, name, d):
        return [super().norm(name, d)] if name == 'add_entity' else []


class Side:
    def __init__(self, ports, password):
        self.port, rcon = map(int, ports.split(':'))
        self.rc = Rcon(rcon, password)
        javabot.PORT = self.port
        self.bot = Clicker('Actor')
        for _ in range(200):
            self.bot.pump(0.05)
            if self.bot.pos and self.bot.id:
                break
        self.bot.send(44)
        self.bot.pump(0.5)
        for c in ('op Actor', 'gamerule advance_time false', 'gamerule send_command_feedback false', 'gamerule spawn_mobs false', 'fill -4 -60 -4 8 -56 8 air', 'tp Actor 0.5 -60 0.5 0 0', 'give Actor map', 'tick freeze'):
            self.rc.cmd(c)
        self.bot.pump(0.3)

    def play(self, round_):
        name, cmds, moves = round_
        b = self.bot
        for c in cmds:
            self.rc.cmd(c)
        b.window, b.closed = 0, 0
        b.pump(0.1)
        b.shown.clear()
        if name != 'inventory':
            if cmds and any(c.startswith('summon') for c in cmds):
                mob = [i for i, n in b.ents.items() if n in ALL_MOBS][-1]
                b.send(26, vi(mob) + vi(0) + b'\0\1')
                b.send(43, bytes([0]))
            else:
                b.use_on(*AT)
            for _ in range(40):
                b.pump(0.025)
                if b.window and b.shown:
                    break
        b.pump(0.03)
        b.shown.clear()
        due = 0
        for m in moves:
            due += self.move(m)
        for _ in range(40):
            b.pump(0.025)
            if len(b.shown) >= due:
                break
        b.pump(0.06)
        shown, numbers = b.shown[:], dict(b.extra)
        window, b.shown = b.window, []
        # The screen closes; the own inventory as it is then, and what was thrown.
        b.send(19, vi(b.window))
        b.window = 0
        b.pump(0.03)
        self.move(('click', 45, 2, 3))
        for _ in range(20):
            b.pump(0.025)
            if b.shown:
                break
        thrown = self.rc.cmd('execute as @e[type=item] run data get entity @s Item')
        thrown = sorted(re.findall(r'\{.*?\}(?=[A-Z]|$)', thrown.replace('\n', ''))) if thrown else []
        rest = self.rc.cmd('data get block 2 -60 2 Items') if not name.endswith(('cart', 'boat')) and SCREENS[name][2] else ''
        return window != 0 or name == 'inventory', shown, b.shown[-1] if b.shown else '', thrown, rest, numbers

    def move(self, m):
        b = self.bot
        if m[0] == 'click':
            _, slot, button, mode = m
            b.send(18, vi(b.window) + vi(WRONG) + struct.pack('>h', slot) + bytes([button]) + vi(mode) + vi(0) + b'\0')
            return 1
        if m[0] == 'button':
            b.send(17, vi(b.window) + vi(m[1]))
        elif m[0] == 'name':
            b.send(49, st(m[1]))
        elif m[0] == 'toggle':
            b.send(20, vi(m[1]) + vi(b.window) + bytes([m[2]]))
        elif m[0] == 'trade':
            b.send(52, vi(m[1]))
        return 0


def stacks(h, names):
    """The slots of a container_set_content as words, as far as stacks without components go."""
    d = bytes.fromhex(h)
    n, j = rvi(d, 0)
    out = []
    try:
        for _ in range(n + 1):
            c, j = rvi(d, j)
            if not c:
                out.append('-')
                continue
            i, j = rvi(d, j)
            a, j = rvi(d, j)
            b, j = rvi(d, j)
            out.append(f'{c} {names[i][10:]}')
            if a or b:
                out.append('... ' + d[j:].hex())
                break
    except IndexError:
        pass
    return out


def differ(v, f, names):
    a, b = stacks(v, names), stacks(f, names)
    def apart(x, y):
        # (From a little before the place where they part.)
        at = max(next((k for k, (p, q) in enumerate(zip(x, y)) if p != q), 0) - 40, 0)
        return ('... ' if at else '') + f'{x[at:at + 300]} / {y[at:at + 300]}'
    said = [f'slot {i}: {apart(x, y)}' for i, (x, y) in enumerate(zip(a, b)) if x != y]
    return '; '.join(said) or f'{v}\n      {f}'


def main():
    global MOST, ALL_MOBS
    vanilla, flint, password, reports, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 100, int(rest[1]) if len(rest) > 1 else 1
    wanted = rest[2:] or list(SCREENS)
    packets = json.load(open(f'{reports}/packets.json'))
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for r, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    MOST = {}
    for n in Bot.kinds['item'].values():
        with open(f'{reports}/minecraft/components/item/{n[10:]}.json') as f:
            MOST[n] = json.load(f)['components'].get('minecraft:max_stack_size', 1)
    ALL_MOBS = {s[0][1:] for s in SCREENS.values() if s[0] and s[0][0] == '@'}
    javabot.HOST = '127.0.0.1'
    sides = [Side(vanilla, password), Side(flint, password)]
    bad = 0
    began, clicks = time.time(), 0
    for seed in range(first, first + rounds):
        r = plan(seed, wanted)
        got = [None, None]

        def run(i):
            got[i] = sides[i].play(r)
        ts = [threading.Thread(target=run, args=(i,)) for i in (0, 1)]
        for t in ts:
            t.start()
        for t in ts:
            t.join()
        if None in got:
            print(f'seed {seed} {r[0]}: a client was thrown out')
            return
        (ov, sv, cv, tv, rv, nv), (of, sf, cf, tf, rf, nf) = got
        clicks += len(sv)
        said = None
        if ov != of:
            said = f'opened: vanilla {ov}, flint {of}'
        else:
            moves = [m for m in r[2] if m[0] == 'click']
            for i, (x, y) in enumerate(zip(sv, sf)):
                if x != y:
                    m = moves[i] if len(sv) == len(moves) else '?'
                    k = r[2].index(m) if m != '?' else 0
                    said = f'after click {i} {m} (moves {r[2][max(0, k - 3):k + 1]}): {differ(x, y, Bot.kinds["item"])}\n      before: {stacks(sv[i - 1], Bot.kinds["item"]) if i else "-"}'[:2500]
                    break
            else:
                if len(sv) != len(sf):
                    said = f'{len(sv)} answers from vanilla, {len(sf)} from flint'
                elif cv != cf:
                    said = f'closed: {differ(cv, cf, Bot.kinds["item"])[:1500]}'
                elif tv != tf:
                    said = f'thrown:\n      {tv}\n      {tf}'[:1500]
                elif rv != rf:
                    said = f'left:\n      {rv}\n      {rf}'[:1500]
                elif nv != nf and r[0] in ('anvil', 'loom', 'stonecutter', 'crafter', 'smithing table', 'grindstone'):
                    said = f'numbers at the end: {nv} / {nf}'
        if said:
            bad += 1
            print(f'== seed {seed} {r[0]} {r[1][1]}: {said}', flush=True)
            if len(sv) != len(sf) or '-v' in sys.argv:
                print(f'   {len([m for m in r[2] if m[0] == "click"])} clicks, {len(sv)} answers from vanilla, {len(sf)} from flint')
    print(f'{rounds} rounds, {clicks} clicks in {time.time() - began:.0f} s: {bad} rounds differ')


if __name__ == '__main__':
    main()
