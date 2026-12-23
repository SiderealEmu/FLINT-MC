#!/usr/bin/env python3
"""Beds at random on vanilla and on Flint: who may lie down, what is said, where one wakes up and is born again.

  bed_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

A round is one bed on a small island, with blocks and maybe a mob around it, at any time of the day, in any
weather and game mode; the player clicks it from anywhere near, sleeps a little or through the night (or has the
bed broken or buried meanwhile), gets up, dies and is born again. After each of these the player's place and data
and all packets it brought are compared. SEED=n SHOW=1 prints everything of one round. 2 s a round.
"""
import json
import os
import random
import re
import struct
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from java_diff import Bot, heard
from javabot import pos_long, vi
from vanilla_run import Rcon

ME = 'Sleeper'
X, Y, Z = 8, 100, 8  # (The bed's foot stands on this block's top.)
FACES = {'south': (0, 1), 'west': (-1, 0), 'north': (0, -1), 'east': (1, 0)}
AROUND = '''stone stone stone oak_slab[type=bottom] oak_slab[type=top] oak_slab[type=double] white_carpet water lava[level=3] oak_fence cobblestone_wall cactus magma_block oak_trapdoor[open=false]
oak_trapdoor[open=true] oak_door[half=lower] wither_rose sweet_berry_bush[age=2] powder_snow campfire cobweb ladder oak_leaves snow[layers=5] snow[layers=2] short_grass scaffolding soul_sand
glass honey_block slime_block chest oak_stairs torch farmland dirt_path end_rod bamboo white_bed iron_bars barrier light big_dripleaf azalea lily_pad'''.split()
MOBS = 'zombie zombie skeleton zombified_piglin enderman piglin piglin_brute slime creeper pillager spider phantom witch endermite cow villager wolf warden hoglin zoglin ghast magma_cube vindicator'.split()
CLEAN = ['worldborder center 0 0', 'worldborder warning time 300', 'gamerule advance_time false', 'gamerule advance_weather false', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule respawn_radius 0', 'tick unfreeze', 'gamerule fire_spread_radius_around_player 0',
         'gamerule fall_damage false', 'gamerule natural_health_regeneration false', 'gamerule players_sleeping_percentage 100', 'gamerule immediate_respawn false', 'gamerule keep_inventory true',
         'setworldspawn 0 -60 0', 'tick unfreeze', 'tick rate 100', 'forceload add -16 -16 31 31']
# Steps: what is done, and how long everything it brings is waited for (in seconds, at 100 ticks each).
SKIP = {'level_event', 'level_particles', 'set_chunk_cache_radius', 'chunk_batch_start', 'ticking_state', 'ticking_step', 'debug/event', 'waypoint', 'update_attributes', 'update_advancements', 'set_time', 'recipe_book_add', 'add_entity', 'remove_entities', 'entity_event', 'animate', 'take_item_entity'}


class Scene:
    def __init__(self, seed):
        r = self.r = random.Random(seed)
        self.face = r.choice(list(FACES))
        dx, dz = FACES[self.face]
        self.bed = r.choice(['white_bed', 'red_bed', 'white_bed', 'straw_bed'])
        self.foot, self.head = (X, Y + 1, Z), (X + dx, Y + 1, Z + dz)
        taken = {self.foot, self.head}
        self.blocks = []
        thick = r.choice([0, 0.05, 0.2, 0.5, 0.9])
        near = [(X + a, Y + 1 + h, Z + b) for h in (0, 1, 2) for a in range(-2, 3) for b in range(-2, 3)]
        for p in near:
            above = p[1] > Y + 1 and (p[0], Y + 1, p[2]) in taken
            if p not in taken and r.random() < (thick * 0.2 if above else thick): self.blocks.append((p, r.choice(AROUND)))
        # Holes in the ground, and other ground.
        for _ in range(r.choice([0, 0, 3, 12])): self.blocks.append(((X + r.randint(-2, 2), Y, Z + r.randint(-2, 2)), r.choice(['air', 'air'] + AROUND)))
        self.time = r.choice([18000, 18000, 18000, 13000, 12542, 12541, 12000, 23459, 23460, 6000, 0, 23999])
        self.weather = r.choice(['clear', 'clear', 'clear', 'rain', 'thunder'])
        self.mode = r.choice(['survival', 'survival', 'survival', 'creative', 'adventure'])
        self.mob = None
        if r.random() < 0.4:
            self.mob = (r.choice(MOBS), round(X + r.uniform(-10, 11), 2), Y + r.choice([1, 1, 3, 5, 6.5, -4, -6]), round(Z + r.uniform(-10, 11), 2), r.choice(['', '', '', ',CustomName:Bob', ',Tame:1b', ',PersistenceRequired:1b']))
        far = r.choice([1.2, 2.4, 3.3, 4])
        self.at = (round(X + 0.5 + r.uniform(-far, far), 2), Y + r.choice([1, 1, 1, 2, 3, 3.2]), round(Z + 0.5 + r.uniform(-far, far), 2))
        self.click = r.choice([self.foot, self.head])
        self.side, self.spot = r.choice([1, 1, 1, 0, 2, 3, 4, 5]), [r.choice([0.1, 0.5, 0.9]) for _ in range(3)]
        self.item = r.choice(['air', 'air', 'stone', 'apple', 'shield', 'white_wool'])
        self.sneak = r.random() < 0.15
        self.look = (round(r.uniform(-180, 180), 1), round(r.uniform(-60, 60), 1))
        self.percent = r.choice([100, 100, 100, 0, 101])
        # What happens while asleep.
        b = r.choice(self.blocks)[0] if self.blocks else (X, Y + 2, Z)
        self.then = r.choice(['up', 'up', 'up', 'night', 'night', 'hurt', 'broken', 'buried', 'moved', 'mob'])
        self.does = {'hurt': [f'damage {ME} 1'], 'broken': [f'setblock {X} {Y + 1} {Z} air destroy'], 'moved': [f'tp {ME} {X - 5} {Y + 1} {Z}'], 'mob': [f'summon zombie {X + 3} {Y + 1} {Z} {{NoAI:1b,Silent:1b,Tags:[scene]}}'],
                     'buried': [f'fill {X - 1} {Y + 1} {Z - 1} {X + 1} {Y + 3} {Z + 1} stone keep']}.get(self.then, [])
        # What happens to the bed before the player is born again.
        self.gone = r.choice([[], [], [], [f'fill {X} {Y + 1} {Z} {X + dx} {Y + 1} {Z + dz} air'], [f'fill {X - 2} {Y + 1} {Z - 2} {X + 2} {Y + 3} {Z + 2} stone keep'],
                              [f'setblock {b[0]} {b[1]} {b[2]} {r.choice(AROUND)}'], [f'fill {X - 2} {Y} {Z - 2} {X + 2} {Y} {Z + 2} lava']])

    def build(self):
        out = [f'kill @e[tag=scene]', 'kill @e[type=item]', f'gamemode spectator {ME}', f'tp {ME} {X} {Y + 9} {Z}', f'fill {X - 8} {Y - 7} {Z - 8} {X + 8} {Y + 8} {Z + 8} air strict', f'fill {X - 6} {Y - 1} {Z - 6} {X + 6} {Y} {Z + 6} smooth_stone strict',
               f'time set {self.time}', f'weather {self.weather} 1000000', f'gamerule players_sleeping_percentage {self.percent}']
        out += [f'setblock {" ".join(map(str, p))} {b} strict' for p, b in self.blocks]
        out += [f'setblock {" ".join(map(str, self.foot))} {self.bed}[facing={self.face},part=foot] strict', f'setblock {" ".join(map(str, self.head))} {self.bed}[facing={self.face},part=head] strict']
        if self.mob: out.append(f'summon {self.mob[0]} {self.mob[1]} {self.mob[2]} {self.mob[3]} {{NoAI:1b,NoGravity:1b,Invulnerable:1b,Silent:1b,Tags:[scene]{self.mob[4]}}}')
        out += [f'effect clear {ME}', f'clear {ME}', 'fill -12 -60 -12 28 -56 28 air strict', f'spawnpoint {ME} 3 -60 3', f'item replace entity {ME} weapon.mainhand with {self.item}']
        # (Nothing may push or burn the player before the click.)
        return out

    def __str__(self):
        return f'{self.bed} to the {self.face} at {self.time} {self.weather} {self.mode}, {self.then}; ' + '; '.join(self.build()[6:-4] + [f'click {self.click} side {self.side} from {self.at} looking {self.look} with {self.item}{" sneaking" if self.sneak else ""}'] + self.does + self.gone)


class Side:
    def __init__(self, ports, password):
        port, rcon = map(int, ports.split(':'))
        self.cmd = Rcon(rcon, password).cmd
        for c in CLEAN: self.cmd(c)
        javabot.HOST, javabot.PORT = '127.0.0.1', port
        self.bot = Bot(ME)
        self.bot.sock.settimeout(0.002)
        self.bot.pump(1)
        self.weather = None

    def told(self, step, secs):
        self.bot.pump(secs)
        # (An effect's particles, 10, are told anew by vanilla each time, though nothing changed; frost, 7, by the tick.)
        out = {f'{n}: {x}' for n, x in heard(self.bot.log, step) if not re.match(r'me (10|7)[:=]', x) and n not in SKIP and not (n in ('set_entity_data', 'damage_event') and x[:3] != 'me ') and not re.search('Rcon|commands\\.', x)}
        data = {k: self.cmd(f'data get entity {ME} {k}').split('entity data: ')[-1] for k in ('Pos', 'Rotation', 'sleeping_pos', 'SleepTimer', 'respawn', 'Health')}
        # (Hurt by the blocks around, in vanilla's order of ticks and packets.)
        return out, {k: re.sub(r'(\.\d{4})\d+', r'\1', v) for k, v in data.items()}

    def play(self, s):
        bot, cmd = self.bot, self.cmd
        bot.log.clear()
        bot.step = 'build'
        for c in s.build(): cmd(c)
        bot.pump(1.2 if self.weather != s.weather else 0.05)  # (The sky takes a while.)
        self.weather = s.weather
        bot.sneak(s.sneak)
        cmd(f'gamemode {s.mode} {ME}')
        cmd(f'tp {ME} {s.at[0]} {s.at[1]} {s.at[2]} {s.look[0]} {s.look[1]}')
        bot.pump(0.05)
        out = {}
        bot.step = 'click'
        bot.dig_seq += 1
        bot.send(66, vi(0) + pos_long(*s.click) + vi(s.side) + struct.pack('>fff', *s.spot) + b'\0\0' + vi(bot.dig_seq))
        bot.send(13)
        out['click'] = self.told('click', 0.12)
        bot.step = 'then'
        for c in s.does: cmd(c)
        out['then'] = self.told('then', 1.3 if s.then == 'night' else 0.12)
        bot.step = 'up'
        bot.send(42, vi(bot.id) + vi(0) + vi(0))
        bot.sneak(False)
        out['up'] = self.told('up', 0.12)
        bot.step = 'die'
        cmd(f'kill {ME}')
        bot.pump(0.05)
        for c in s.gone: cmd(c)
        bot.pump(0.05)
        bot.step = 'born'
        bot.send(12, b'\0')
        out['born'] = self.told('born', 0.2)
        return out


def main():
    vanilla, flint, password, reports, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 25, int(rest[1]) if len(rest) > 1 else 1
    if 'SEED' in os.environ: rounds, first = 1, int(os.environ['SEED'])
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in json.load(open(f'{reports}/packets.json'))['play']['clientbound'].items()}
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    sides = [Side(vanilla, password), Side(flint, password)]
    bad = 0
    with ThreadPoolExecutor(2) as pool:
        for seed in range(first, first + rounds):
            left = None
            if seed == first:  # (The first journey to the island brings its chunks.)
                for _ in pool.map(lambda s: s.play(Scene(seed)), sides): pass
            for _ in range(int(os.environ.get('AGAIN', 2)) + 1):
                a, b = pool.map(lambda s: s.play(Scene(seed)), sides)
                now = {}
                for step in a:
                    for who, only in (('vanilla', a[step][0] - b[step][0]), ('flint  ', b[step][0] - a[step][0])):
                        for x in only: now[step, who, x] = 1
                    for k in a[step][1]:
                        if a[step][1][k] != b[step][1][k]: now[step, 'data', f'{k} {a[step][1][k]} / {b[step][1][k]}'] = 1
                left = now if left is None else {x: 1 for x in left if x in now}
                if not left: break
            if 'SHOW' in os.environ:
                for who, w in ('vanilla', a), ('flint', b):
                    for step in w: print(f'{who} {step}', w[step][1], *sorted(w[step][0]), sep='\n   ')
            if left:
                bad += 1
                print(f'== {seed}: {Scene(seed)}')
                for step, who, x in left: print(f'   {step} {who} {x[:240]}')
            sys.stdout.flush()
    print(f'{rounds} beds, {bad} differ')


if __name__ == '__main__':
    main()
