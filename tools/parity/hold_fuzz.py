#!/usr/bin/env python3
"""Items used at nothing and held for a while, at random: food, drinks, bows, tridents, horns, armour,
buckets before water and made up items (with components for eating, cooldowns, what is left over), by
players who are hungry, wounded or under effects; let go, dropped or put into the other hand halfway.

  hold_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

Both servers: flat worlds, offline mode, `pause_when_empty_seconds = 0`. Six players use something at a
time, each with somebody watching; they are born anew for each use. A data pack counts the ticks aloud, so
that every packet leaves in the same tick on both servers, and writes down each tick what the player holds,
wears, how hungry and healthy they are. Those notes are compared tick by tick, and what the two players were
sent (as in hear_fuzz.py) as a whole. What differs is played again: only what always differs counts.
ONLY=item,item uses some items only, CASES=3/7,... plays these uses only, SHOW=1 prints everything.
"""
import json
import os
import random
import re
import select
import struct
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import hear_fuzz
import java_diff
import javabot
from java_diff import harmless
from javabot import vi
from machine_fuzz import split
from player_fuzz import Player
from vanilla_run import Rcon

N = 6
AGAIN = int(os.environ.get('AGAIN', 3))
SHOW = 'SHOW' in os.environ
RATE = int(os.environ.get('RATE', 100))
START, LENGTH = 90, 130  # the tick of the first click after the player's birth, and how many are watched after it
PART = 20
FIELDS = ['Health', 'AbsorptionAmount', 'foodLevel', 'foodSaturationLevel', 'foodExhaustionLevel', 'active_effects', 'equipment', 'Inventory', 'HurtTime', 'Fire', 'XpTotal']
EFFECTS = 'absorption bad_omen blindness fire_resistance glowing haste hunger invisibility jump_boost luck nausea night_vision poison regeneration resistance slowness speed strength water_breathing weakness wither'.split()
POTIONS = 'water mundane awkward night_vision long_invisibility strong_leaping fire_resistance strong_swiftness turtle_master water_breathing healing strong_healing harming poison strong_regeneration strength weakness luck slow_falling wind_charged infested'.split()
HORNS = 'ponder sing seek feel admire call yearn dream'.split()
# (Not among them: ender pearls, which leave the player in mid air, and eyes of ender, which vanilla shows as in use for a tick.)
TOOLS = '''bow bow bow crossbow crossbow crossbow trident trident shield spyglass goat_horn goat_horn brush iron_spear fishing_rod fishing_rod snowball egg blue_egg wind_charge experience_bottle
splash_potion lingering_potion firework_rocket map writable_book written_book knowledge_book bundle bundle bucket bucket water_bucket lava_bucket powder_snow_bucket cod_bucket axolotl_bucket glass_bottle glass_bottle
lily_pad frogspawn oak_boat bamboo_raft oak_chest_boat iron_helmet diamond_chestplate leather_leggings golden_boots elytra carved_pumpkin skeleton_skull turtle_helmet white_carpet saddle wolf_armor pig_spawn_egg
milk_bucket honey_bottle ominous_bottle suspicious_stew potion potion potion golden_apple enchanted_golden_apple totem_of_undying carrot_on_a_stick debug_stick stick stick stick stick stone'''.split()
ACTS = {'drop all': 4, 'drop': 5, 'release': 6, 'cancel': 7, 'swap': 8}
LEFT_OVER = ['bowl', 'glass_bottle', 'stick', 'apple', 'diamond_sword']


def made_up(r):
    """An item that is used by its components alone."""
    out = []
    if r.random() < 0.75:
        c = [f'consume_seconds:{r.choice([0, 0.05, 0.3, 0.8, 1.6, 2.5])}f', f'animation:"{r.choice("none eat drink block bow trident crossbow spyglass toot_horn brush bundle spear".split())}"', f'has_consume_particles:{r.choice(["true", "false"])}']
        if r.random() < 0.4: c.append(f'sound:"{r.choice(["block.note_block.harp", "entity.generic.drink", "item.honey_bottle.drink"])}"')
        does = []
        for _ in range(r.choice([0, 0, 1, 2])):
            does.append(r.choice([lambda: f'{{type:apply_effects,effects:[{{id:{r.choice(EFFECTS)},amplifier:{r.randint(0, 3)},duration:{r.choice([1, 7, 100, 600])}}}]}}', lambda: '{type:clear_all_effects}',
                                  lambda: f'{{type:remove_effects,effects:[{r.choice(EFFECTS)},{r.choice(EFFECTS)}]}}', lambda: '{type:play_sound,sound:"block.anvil.land"}'])())
        if does: c.append(f'on_consume_effects:[{",".join(does)}]')
        out.append('consumable={' + ','.join(c) + '}')
    if r.random() < 0.6: out.append(f'food={{nutrition:{r.choice([0, 1, 4, 20, 30])},saturation:{r.choice([0, 0.5, 6, 30])}f,can_always_eat:{r.choice(["true", "false"])}}}')
    if r.random() < 0.3: out.append(r.choice([f'equippable={{slot:{r.choice(["head", "chest", "legs", "feet", "offhand", "mainhand", "body"])},swappable:{r.choice(["true", "true", "false"])}}}', 'blocks_attacks={block_delay_seconds:0.2f}',
                                              f'instrument={r.choice(HORNS)}_goat_horn']))
    return out


class Case:
    """Somebody's state, what they hold, and what they do with it."""
    def __init__(self, r, foods):
        only = os.environ.get('ONLY')
        item = r.choice(only.split(',')) if only else r.choice(TOOLS) if r.random() < 0.8 else r.choice(foods)
        self.sneak = r.random() < 0.15
        self.mode = r.choice(['survival'] * 6 + ['creative', 'adventure'])
        self.front = r.choice(['air', 'air', 'air', 'water', 'lava', 'powder_snow', 'stone', 'oak_slab[type=bottom,waterlogged=true]', 'cauldron', 'water[level=3]'])
        if item in ('bucket', 'glass_bottle', 'lily_pad', 'frogspawn', 'oak_boat', 'bamboo_raft', 'oak_chest_boat', 'pig_spawn_egg') and r.random() < 0.7: self.front = r.choice(['water', 'water', 'lava', 'powder_snow', 'water[level=3]'])
        self.pitch = r.choice([29.2, 29.2, 0, -60, 88]) if self.front == 'air' or r.random() < 0.3 else 29.2
        # What it holds, in the hand it uses and in the other.
        self.hand = 1 if r.random() < 0.2 else 0
        self.item = self.make(r, item)
        self.other = r.choice(['air', 'air', 'air', 'air', 'stick', 'shield', 'arrow 5', 'spectral_arrow 3', 'firework_rocket[fireworks={flight_duration:1}] 2', 'apple 2', 'bow'])
        self.bag = []
        for _ in range(r.choice([0, 1, 1, 2, 3])):
            self.bag.append((r.choice(['hotbar.3', 'inventory.0', 'inventory.7', 'inventory.26']), r.choice(['arrow 1', 'arrow 12', 'tipped_arrow[potion_contents={potion:poison}] 4', 'spectral_arrow 6', 'glass_bottle 3', 'bucket 2', 'stone 64', 'cod 2'])))
        if r.random() < 0.06: self.bag += [(f'inventory.{i}', 'stone 64') for i in range(27)] + [(f'hotbar.{i}', 'dirt 64') for i in range(1, 9)]  # (No room.)
        self.worn = []
        for slot, some in (('head', ['iron_helmet', 'carved_pumpkin', 'iron_helmet[enchantments={binding_curse:1}]']), ('chest', ['iron_chestplate', 'elytra']), ('legs', ['iron_leggings']), ('feet', ['iron_boots[enchantments={binding_curse:1}]', 'iron_boots'])):
            if r.random() < 0.15: self.worn.append((slot, r.choice(some)))
        self.before = []
        hungry = r.choice([0, 0, 1, 2]) if item not in foods else r.choice([0, 1, 1, 2])
        if hungry: self.before.append(f'effect give @s hunger {hungry} 255 true')
        if r.random() < 0.2: self.before.append(f'damage @s {r.choice([3, 11, 17])} generic')
        self.effects = [f'effect give @s {r.choice(EFFECTS)} {r.choice([2, 5, 30, 1000])} {r.choice([0, 0, 1, 3])}' + r.choice(['', ' true']) for _ in range(r.choice([0, 0, 0, 1, 2, 3]))]
        # What it does: [(tick, act)].
        hold = r.choice([1, 2, 5, 9, 12, 20, 21, 25, 31, 32, 33, 45, 61, 90])
        self.acts = [(0, 'use')]
        end = r.choice(['release'] * 5 + ['slot', 'swap', 'drop', 'drop all', 'use', 'both', 'nothing', 'nothing', 'cancel'])
        self.acts.append((hold, end))
        for _ in range(r.choice([0, 0, 1, 2])): self.acts.append((hold + r.choice([1, 2, 5, 11, 20, 24]), r.choice(['use', 'use', 'release', 'slot', 'swap', 'both'])))
        self.acts.sort(key=lambda a: a[0])

    def make(self, r, item):
        extra, count = [], 1
        some = lambda p, x: extra.append(x) if r.random() < p else None
        if item == 'stick' and 'ONLY' not in os.environ: extra += made_up(r)
        elif item in ('potion', 'splash_potion', 'lingering_potion'): extra.append(f'potion_contents={{potion:{r.choice(POTIONS)}}}' if r.random() < 0.7 else f'potion_contents={{custom_effects:[{{id:{r.choice(EFFECTS)},duration:{r.choice([1, 50, 400])},amplifier:{r.choice([0, 2])}}}]}}')
        elif item == 'suspicious_stew': extra.append(f'suspicious_stew_effects=[{{id:{r.choice(EFFECTS)},duration:{r.choice([1, 60, 200])}}}]')
        elif item == 'ominous_bottle': some(0.6, f'ominous_bottle_amplifier={r.randint(0, 4)}')
        elif item == 'goat_horn': some(0.8, f'instrument={r.choice(HORNS)}_goat_horn')
        elif item == 'bow':
            for e, p in (('infinity:1', 0.3), ('power:3', 0.2), ('flame:1', 0.2), ('punch:1', 0.1)): some(p, e)
            extra = ['enchantments={' + ','.join(extra) + '}'] if extra else []
            some(0.2, 'damage=383')
        elif item == 'crossbow':
            for e, p in (('multishot:1', 0.3), (f'quick_charge:{r.randint(1, 5)}', 0.4), ('piercing:2', 0.2)): some(p, e)
            extra = ['enchantments={' + ','.join(extra) + '}'] if extra else []
            some(0.4, r.choice(['charged_projectiles=[{id:arrow}]', 'charged_projectiles=[{id:arrow},{id:spectral_arrow},{id:arrow}]', 'charged_projectiles=[{id:firework_rocket}]']))
            some(0.15, 'damage=464')
        elif item == 'trident':
            some(0.5, 'enchantments={' + r.choice(['riptide:3', 'loyalty:2', 'channeling:1']) + '}')
            some(0.15, f'damage={r.choice([249, 248])}')
        elif item == 'bundle': some(0.8, f'bundle_contents=[{r.choice(["{id:stone,count:5}", "{id:stick,count:3},{id:apple}", "{id:iron_sword}"])}]')
        elif item == 'firework_rocket': some(0.6, 'fireworks={flight_duration:1,explosions:[{shape:star,colors:[I;255]}]}')
        elif item == 'shield': some(0.2, 'damage=335')
        elif item == 'debug_stick' or item == 'written_book': pass
        # Anything may have these.
        if item != 'stick' or r.random() < 0.6:
            some(0.12, f'use_cooldown={{seconds:{r.choice([0.05, 0.5, 2])}f' + r.choice(['', ',cooldown_group:"a:b"']) + '}')
            some(0.12, f'use_remainder={{id:{r.choice(LEFT_OVER)},count:{r.choice([1, 1, 2])}}}'.replace('sword,count:2', 'sword,count:1'))
            some(0.05, 'use_effects={can_sprint:true,interact_vibrations:true,speed_multiplier:1f}')
        if item not in SINGLE and r.random() < 0.6: count = r.choice([2, 3, 16])
        if count == 16 and item in SIXTEEN: count = 15
        return item + (f'[{",".join(extra)}]' if extra else '') + f' {count}'

    def setup(self, k):
        """The functions that make the player ready: (tick, commands)."""
        x, y, z = place(k)
        who = f'execute as H{k} at @s run '
        room = [f'fill {x - 5} {y} {z - 5} {x + 5} {y + 8} {z + 12} air', f'fill {x - 5} {y - 1} {z - 5} {x + 5} {y - 1} {z + 12} barrier', f'fill {x - 5} {y - 2} {z - 5} {x + 5} {y - 2} {z + 12} barrier', f'execute positioned {x} {y} {z} run kill @e[type=!player,distance=..60]']
        if self.front != 'air': room += [f'fill {x - 1} {y} {z + 1} {x + 1} {y} {z + 3} glass', f'setblock {x} {y} {z + 2} {self.front} strict']
        slot = ['weapon.mainhand', 'weapon.offhand']
        things = [f'gamemode {self.mode} H{k}', f'item replace entity H{k} {slot[self.hand]} with {self.item}', f'item replace entity H{k} {slot[1 - self.hand]} with {self.other}']
        things += [f'item replace entity H{k} {s} with {i}' for s, i in self.bag] + [f'item replace entity H{k} armor.{s} with {i}' for s, i in self.worn]
        return [(1, room), (3, [who + c for c in self.before]), (50, [f'effect clear H{k}'] + things), (60, [who + c for c in self.effects])]

    def act(self, bot, what):
        nowhere = javabot.pos_long(0, 0, 0) + bytes([0]) + vi(0)
        if what in ('use', 'both'):
            for hand in (0, 1) if what == 'both' else (self.hand,):
                bot.dig_seq += 1
                bot.send(67, vi(hand) + vi(bot.dig_seq) + struct.pack('>ff', 0.0, self.pitch))
        elif what in ACTS: bot.send(41, vi(ACTS[what]) + nowhere)
        elif what == 'slot':
            bot.held = 3 - getattr(bot, 'held', 0)
            bot.send(54, struct.pack('>h', bot.held))

    def __str__(self):
        parts = [f'{self.mode}{" sneaking" if self.sneak else ""} {self.item}' + (' in the other hand' if self.hand else ''), f'beside {self.other}' if self.other != 'air' else '', 'bag ' + ', '.join(f'{s} {i}' for s, i in self.bag[:4]) if self.bag else '',
                 'wearing ' + ', '.join(i for _, i in self.worn) if self.worn else '', f'before {self.front} looking {self.pitch}', ', '.join(self.before + self.effects), 'does ' + ', '.join(f'{a} at {t}' for t, a in self.acts)]
        return '; '.join(p for p in parts if p)


def place(k):
    return 1000 * (k + 1), 100, 0


class Side:
    def __init__(self, name, ports, password, world):
        self.name = name
        port, rcon = ports.split(':')
        self.rcon = Rcon(int(rcon), password)
        self.pack = os.path.join(world, 'datapacks', 'hold_fuzz')
        os.makedirs(self.pack + '/data/h/function', exist_ok=True)
        os.makedirs(self.pack + '/data/minecraft/tags/function', exist_ok=True)
        with open(self.pack + '/pack.mcmeta', 'w') as f: json.dump({'pack': {'description': 'hold_fuzz', 'min_format': 129, 'max_format': 129}}, f)
        with open(self.pack + '/data/minecraft/tags/function/tick.json', 'w') as f: json.dump({'values': ['h:tick']}, f)
        self.write('tick', ['execute if score go h matches 1 run function h:on'])
        self.write('on', ['scoreboard players add t h 1', 'execute if score t h matches 1.. run function h:each'])
        self.write('each', [])
        r = self.rcon.cmd
        for x in ('tick unfreeze', 'tick rate 20', 'scoreboard objectives add h dummy', 'scoreboard players set go h 0', 'reload', 'datapack enable "file/hold_fuzz"', 'gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule advance_weather false', 'weather clear',
                  'gamerule show_death_messages false', 'gamerule send_command_feedback false', 'time set 1000', 'gamerule advance_time false', 'gamerule show_advancement_messages false', 'difficulty normal'):
            r(x)
        self.bots, self.ears = [], []
        for k in range(N):
            for who, to in ((f'H{k}', self.bots), (f'W{k}', self.ears)):
                javabot.PORT = int(port)
                b = Player(who)
                b.sock.settimeout(0.002)
                to.append(b)
                for _ in range(100):
                    b.pump(0.05)
                    if b.pos and b.id: break
                b.send(44)
        for k in range(N):
            x, y, z = place(k)
            r(f'forceload add {x - 16} {z - 16} {x + 16} {z + 16}')
            r(f'gamemode spectator W{k}')
            r(f'xp set W{k} 0 points')
            r(f'xp set W{k} 0 levels')
            r(f'execute in {os.environ.get("DIM", "overworld")} run tp W{k} {x + 0.5} {y} {z - 3.5} 0 0')
        self.pump(1.5)

    def write(self, name, lines):
        with open(f'{self.pack}/data/h/function/{name}.mcfunction', 'w') as f: f.write('\n'.join(lines) + '\n')

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            for b in self.bots + self.ears: b.pump(0.001)

    def until(self, what, why):
        end = time.time() + 20
        while not what():
            if time.time() > end: raise RuntimeError(f'{self.name}: {why}')
            self.pump(0.02)

    def play(self, cases):
        """Notes of every tick, and what was heard, for each case."""
        r = self.rcon.cmd
        on = [k for k, c in enumerate(cases) if c]
        r('tick rate 20')
        each = []
        for k in on:
            for t, cmds in cases[k].setup(k):
                self.write(f's{k}_{t}', cmds or ['# nothing'])
                if cmds: each.append(f'execute if score t h matches {t} run function h:s{k}_{t}')
            x, y, z = place(k)
            self.write(f'tp{k}', [f'tp H{k} {x + 0.5} {y} {z + 0.5} 0 {cases[k].pitch}'])
            each.append(f'execute if score t h matches 2 run function h:tp{k}')
            # (In parts, for long answers are cut short.)
            for i, t in enumerate(range(START - 1, START + LENGTH + 1, PART)):
                self.write(f'note{k}_{i}', [f'data modify storage h:p{k} s{i} append value {{}}'] + [f'data modify storage h:p{k} s{i}[-1].{x} set from entity H{k} {x}' for x in FIELDS])
                each.append(f'execute if score t h matches {t}..{min(t + PART - 1, START + LENGTH)} run function h:note{k}_{i}')
                r(f'data modify storage h:p{k} s{i} set value []')
        each.append('tellraw @a {"text":"","extra":["t",{"score":{"name":"t","objective":"h"}},"."]}')
        self.write('each', each)
        r('reload')
        self.pump(0.3)
        for k in on:
            self.bots[k].again()
            r(f'gamemode survival H{k}')
        self.pump(0.2)
        for k in on: self.bots[k].dead = False
        # (With empty bags and no experience: something may be left of a run that was broken off.)
        for k in on: r(f'clear H{k}')
        r('gamerule keep_inventory false')
        for k in on: r(f'kill H{k}')
        self.until(lambda: all(self.bots[k].dead for k in on), 'somebody would not die')
        for k in on: self.bots[k].again()
        self.until(lambda: all('20.0f' in r(f'data get entity H{k} Health') for k in on), 'nobody came back')
        r('gamerule keep_inventory true')
        r('kill @e[type=experience_orb]')
        for b in self.bots + self.ears: b.log.clear(); b.at = 0; b.told = []
        for k in on: self.bots[k].held = 0; self.bots[k].send(54, struct.pack('>h', 0))
        r('scoreboard players set t h 0')
        r(f'tick rate {RATE}')
        r('scoreboard players set go h 1')
        end = time.time() + 60
        over = START + LENGTH + 2
        pairs = [(k, self.bots[k], True) for k in on] + [(k, self.ears[k], False) for k in on]
        now = 0
        while now < over:
            if time.time() > end: raise RuntimeError(f'{self.name}: the clock stood still at {now}')
            ready = select.select([b.sock for _, b, _ in pairs], [], [], 0.01)[0]
            for k, b, acts in pairs:
                if b.sock not in ready: continue
                b.pump(0.000001)
                if not b.log: continue
                log, b.log[:] = list(b.log), []
                for _, n, x in log:
                    m = re.search(r'\bt\D{0,40}?(\d+)\D{0,12}\.', x) if n == 'system_chat' else None
                    if not m:
                        b.told.append((b.at, n, x))
                        continue
                    b.at = int(m.group(1))
                    now = max(now, b.at)
                    if not acts: continue
                    c = cases[k]
                    if b.at == START - 20 and c.sneak: b.sneak(True)
                    if b.at == START + LENGTH and c.sneak: b.sneak(False)
                    for t, what in c.acts:
                        if b.at == START + t: c.act(b, what)
        r('scoreboard players set go h 0')
        out = {}
        for k in on:
            notes = [tidy(x) for i in range(-(-(LENGTH + 2) // PART)) for x in split(re.sub(r'^.*?contents: ', '', r(f'data get storage h:p{k} s{i}'), flags=re.S))]
            # (How near a splash lands is a throw of dice.)
            for q in notes if 'splash_potion' in str(cases[k]) else []:
                if 'active_effects' in q: q['active_effects'] = re.sub(r'duration: -?\d+', 'duration: N', q['active_effects'])
            heard = []
            for b in (self.bots[k], self.ears[k]):
                last = {}
                alike([(t, n, x) for t, n, x in b.told if t < START - 1], last)
                heard.append(alike([(t, n, x) for t, n, x in b.told if t >= START - 1], last))
                if SHOW and b is self.bots[k]: print(f'{self.name} {k} notes:', *[f'\n    {i - 1} {f}: {str(q.get(f))[:150]}' for i, (p, q) in enumerate(zip([{}] + notes, notes)) for f in FIELDS if p.get(f) != q.get(f) and f != 'active_effects'])
                if SHOW: print(f'{self.name} {k} {b.name}:', *[f'\n    {t - START} {n} {x[:160]}' for t, n, x in b.told if t >= START - 1])
            out[k] = (notes, heard)
        return out


def alike(told, last):
    out = set()
    # (Vanilla tells again what is in a hand that begins to use it. Event 55 swaps the hands.)
    hands, short = last.setdefault('hands', ['00', '00']), []
    for t, n, x in told:
        # (What the parser cannot read begins with the number of the entity.)
        if n == 'set_equipment' and x.startswith('?'): x = re.sub(r' ([89a-f].)*[0-7].', ' ', x, count=1)
        if n == 'entity_event' and x == 'player 55': hands.reverse()
        # (Several places at once, of things the parser cannot tell apart.)
        if n == 'set_equipment' and x.startswith('?') and t < START - 1: last['worn'] = x
        if n == 'set_equipment' and (m := re.match(r'player slot ([01]): (.*)', x)):
            i = int(m.group(1))
            if hands[i] == m.group(2).strip() or m.group(2).strip() != '00' and m.group(2).strip() in last.get('worn', ''): continue
            hands[i] = m.group(2).strip()
        # The bit that says which hand it was stays with nothing in use.
        if n == 'set_entity_data' and x.strip() in ('me 8=2', 'player 8=2'): x = x.replace('=2', '=0')
        short.append((t, n, x))
    told = short
    for n, x in hear_fuzz.alike(told, last):
        # (The notes say what is in the bag; one server sends all of it where the other sends two places.)
        if n in ('container_set_content', 'container_set_slot', 'set_player_inventory'): continue
        # The end of a cooldown, which clients count themselves.
        if n == 'cooldown' and x.endswith('00'): continue
        # The bubbles of effects, which vanilla tells again when some end that have none.
        # (They come in the order of a Java hash map.)
        if n == 'set_entity_data' and (m := re.match(r'(me|player) 10:', x)):
            # (Behind them in the same packet: faint or not, and golden hearts, which are in the notes.)
            x = re.sub('(0b080.)?(1103[0-9a-f]{8})?$', '', x)
            if last.get(m.group(0)) == x: continue
            x = m.group(0) + ''.join(sorted(x[x.index('=') + 1:]))
        if n == 'set_entity_data' and x in ('experience_orb 5=0', 'arrow 11=-1'): continue
        # Whether the bubbles are faint, when there are none (vanilla leaves it as it was).
        if n == 'set_entity_data' and x.startswith(('me 11=', 'player 11=', 'me 17=', 'player 17=')): continue
        out.add((n, x))
    for _, n, x in told:
        if n == 'set_entity_data' and x[:7] in ('me 10:t', 'player '[:7]) and ' 10:' in x: last[x[:x.index(':') + 1]] = re.sub('(0b080.)?(1103[0-9a-f]{8})?$', '', x)
    return out


def tidy(said):
    out = {}
    for f in split(said):
        k, _, v = f.partition(': ')
        out[k] = ', '.join(sorted(split(v))) if k in ('active_effects', 'equipment', 'Inventory') else v
    if not out.get('equipment'): out.pop('equipment', None)
    if not out.get('active_effects'): out.pop('active_effects', None)
    # Maps are counted by each server for itself.
    if 'Inventory' in out: out['Inventory'] = re.sub(r'"minecraft:map_id": \d+', '"minecraft:map_id": N', out['Inventory'])
    out['Fire'] = 'burns' if int(out.get('Fire', '0s')[:-1]) > 0 else 'no'
    return out


def main():
    global SINGLE, SIXTEEN
    a = sys.argv
    reports = a[4]
    javabot.HOST = '127.0.0.1'
    with open(f'{reports}/packets.json') as f: packets = json.load(f)
    Player.names = java_diff.Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    with open(f'{reports}/registries.json') as f:
        for reg, v in json.load(f).items(): java_diff.Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    folder = os.path.join(reports, 'minecraft', 'components', 'item')
    SINGLE, SIXTEEN, foods = set(), set(), []
    for f in sorted(os.listdir(folder)):
        with open(os.path.join(folder, f)) as file: comps = json.load(file)['components']
        most = comps.get('minecraft:max_stack_size', 1)
        if most == 1: SINGLE.add(f[:-5])
        if most == 16: SIXTEEN.add(f[:-5])
        # (Chorus fruit throws dice, and like pearls leaves players who do not fall by themselves in mid air.)
        if 'minecraft:consumable' in comps and 'chorus' not in f: foods.append(f[:-5])
    rounds, first = int(a[7]) if len(a) > 7 else 1, int(a[8]) if len(a) > 8 else 1
    only = os.environ.get('CASES')
    if only: only = [tuple(map(int, c.split('/'))) for c in only.split(',')]
    differ = total = 0
    with ThreadPoolExecutor(2) as pool:
        sides = list(pool.map(lambda i: Side(('vanilla', 'flint')[i], a[1 + i], a[3], a[5 + i]), (0, 1)))
        for n in sorted({s for s, _ in only}) if only else range(first, first + rounds):
            cases = [Case(random.Random(n * 1000 + k), foods) for k in range(N)]
            if only: cases = [c if (n, k) in only else None for k, c in enumerate(cases)]
            total += sum(c is not None for c in cases)
            got = list(pool.map(lambda s: s.play(cases), sides))
            # For every case: the notes that differ however often it is played, and what is only ever heard on one.
            runs = [{k: [v] for k, v in g.items()} for g in got]
            left = [k for k in runs[0] if odd(runs[0][k], runs[1][k])]
            for _ in range(AGAIN):
                if not left: break
                for i, g in enumerate(pool.map(lambda s: s.play([c if k in left else None for k, c in enumerate(cases)]), sides)):
                    for k in left: runs[i][k].append(g[k])
                left = [k for k in left if odd(runs[0][k], runs[1][k])]
            for k in left:
                differ += 1
                print(f'{n}/{k}: {cases[k]}', *odd(runs[0][k], runs[1][k]), sep='\n    ')
            sys.stdout.flush()
    for s in sides:
        s.rcon.cmd('tick rate 20')
        s.write('each', [])
    print(f'{total} uses, {differ} differ')


def odd(some, others):
    """What always differs between the runs on vanilla and those on Flint, as lines."""
    out = []
    for i in range(LENGTH + 2):
        looks = [[r[0][i] if i < len(r[0]) else {} for r in side] for side in (some, others)]
        diff = [f for f in FIELDS if not {l.get(f) for l in looks[0]} & {l.get(f) for l in looks[1]}]
        if diff:
            out += [f'tick {i - 1}: {f}: vanilla {str(looks[0][0].get(f))[:300]}\n{" " * 11}flint   {str(looks[1][0].get(f))[:300]}' for f in diff]
            break
    for who in (0, 1):
        for here, (one, two) in enumerate(((some, others), (others, some))):
            always, ever = set.intersection(*[r[1][who] for r in one]), set.union(*[r[1][who] for r in two])
            out += [f'{("actor  ", "watcher")[who]} only {("vanilla", "flint  ")[here]} {n} {x[:220]}' for n, x in sorted(always - ever) if here == 0 or not harmless(n, x)]
    return out


if __name__ == '__main__':
    main()
