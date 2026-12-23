#!/usr/bin/env python3
"""Beacons and conduits at random, on a vanilla server and on Flint: pyramids with holes and wrong
blocks, things in the way of the beam, frames of prismarine with gaps, a player somewhere near the
edge of their reach; then blocks are broken, put back and swapped while they work.

  power_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

Both servers: a fresh superflat world, offline mode. Compared after every step: what the block says
of itself, the effects a player has and every sound, effect and block a client is told of. Each
case has a player of its own; the clocks of both worlds are brought into step first. CASES=seed/k
plays only these, SHOW=1 prints what was seen, ONLY=beacon or conduit. Cases that differ are played
again (AGAIN=1 time) and told only if they differ in the same way.
"""
import json
import os
import random
import re
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from java_diff import Bot
from vanilla_run import Rcon

RESPAWN = {}  # client_command's number
LANES = 6
PLAYERS = 6  # (Those past the lanes are guests, for `spawner_fuzz.py`.)
TOP = -52  # where the beacon or the conduit stands
BASE = ['iron_block', 'gold_block', 'emerald_block', 'diamond_block', 'netherite_block']
WRONG = ['copper_block', 'air', 'stone', 'raw_iron_block', 'glass']
ABOVE = ['air'] * 12 + ['glass', 'red_stained_glass', 'blue_stained_glass_pane', 'red_stained_glass', 'lime_stained_glass', 'tinted_glass', 'bedrock', 'stone', 'oak_leaves[persistent=true]', 'white_wool', 'oak_slab',
                         'iron_bars', 'beacon', 'glowstone', 'ice', 'slime_block', 'honey_block', 'cobweb', 'copper_grate', 'barrier', 'obsidian', 'end_portal_frame', 'snow[layers=3]', 'sea_lantern', 'chest', 'shulker_box', 'dirt_path']
POWERS = ['speed', 'haste', 'resistance', 'jump_boost', 'strength', 'regeneration', 'poison', None]
FRAME = ['prismarine', 'prismarine_bricks', 'dark_prismarine', 'sea_lantern']
NOT_FRAME = ['water', 'stone', 'prismarine_slab', 'glass', 'prismarine_wall']
MOBS = ['zombie', 'drowned', 'cow', 'guardian', 'creeper', 'cod', 'phantom', 'enderman']
STEPS = [1, 39, 41, 80, 80, 81]
HEARD = {'sound', 'sound_entity', 'update_mob_effect', 'remove_mob_effect', 'block_entity_data', 'damage_event', 'set_health', 'entity_event', 'level_event', 'block_event', 'update_attributes'}


def beacon(r, x):
    levels = r.choice([0, 1, 1, 2, 3, 4, 4])
    out = []
    for k in range(1, levels + 1):
        out.append(f'fill {x - k} {TOP - k} {-k} {x + k} {TOP - k} {k} {r.choice(BASE)}')

    def spot():
        k = r.randint(1, max(levels, 1))
        return f'{x + r.randint(-k, k)} {TOP - k} {r.randint(-k, k)}'
    for _ in range(r.choice([0, 0, 0, 1, 2])):
        out.append(f'setblock {spot()} {r.choice(WRONG + BASE)}')
    covers = [r.choice(ABOVE) for _ in range(r.choice([0, 0, 2, 4]))]
    out += [f'setblock {x} {TOP + 1 + i} 0 {b}' for i, b in enumerate(covers) if b != 'air']
    a, b = r.choice(POWERS), r.choice(POWERS + ['regeneration'] * 3)
    b = r.choice([a, b])
    data = ','.join(f'{n}:"minecraft:{p}"' for n, p in (('primary_effect', a), ('secondary_effect', b)) if p)
    out.append(f'setblock {x} {TOP} 0 beacon{{{data}}}')

    def change():
        how = r.randrange(6)
        if how == 0: return f'setblock {spot()} {r.choice(WRONG)}'
        if how == 1: return f'setblock {spot()} {r.choice(BASE)}'
        if how == 2: return f'setblock {x} {TOP + r.randint(1, 6)} 0 {r.choice(ABOVE)}'
        if how == 3: return f'fill {x} {TOP + 1} 0 {x} {TOP + 8} 0 air'
        if how == 4: return f'data merge block {x} {TOP} 0 {{{r.choice(["primary_effect", "secondary_effect"])}:"minecraft:{r.choice(POWERS[:7])}"}}'
        return f'setblock {x} {TOP} 0 {r.choice(["air", "beacon"])}'
    reach = levels * 10 + 10
    return out, change, reach


def conduit(r, x):
    out = [f'fill {x - 3} {TOP - 3} -3 {x + 3} {TOP + 3} 3 glass', f'fill {x - 2} {TOP - 2} -2 {x + 2} {TOP + 2} 2 water']
    whole = r.choice([1, 1, 1, .9, .6, .4])
    frame = [(i, j, k) for i in range(-2, 3) for j in range(-2, 3) for k in range(-2, 3) if 0 in (i, j, k) and 2 in map(abs, (i, j, k)) and not (sorted(map(abs, (i, j, k))) == [0, 0, 2] and False)]
    frame = [(i, j, k) for i, j, k in frame if (i == 0 and 2 in (abs(j), abs(k))) or (j == 0 and 2 in (abs(i), abs(k))) or (k == 0 and 2 in (abs(i), abs(j)))]
    for i, j, k in frame:
        out.append(f'setblock {x + i} {TOP + j} {k} {r.choice(FRAME) if r.random() < whole else r.choice(NOT_FRAME)}')
    if r.random() < .2: out.append(f'setblock {x + r.randint(-1, 1)} {TOP + r.randint(-1, 1)} {r.randint(-1, 1)} {r.choice(["glass", "seagrass", "oak_slab[waterlogged=true]", "air"])}')
    out.append(f'setblock {x} {TOP} 0 conduit[waterlogged={r.choice(["true", "true", "true", "false"])}]')
    if r.random() < .6: out.append(f'summon {r.choice(MOBS)} {x + r.choice([1.5, -0.5])} {TOP - 1} {r.choice([1.5, -0.5])} {{NoAI:1b,Silent:1b,PersistenceRequired:1b,NoGravity:1b}}')

    def change():
        i, j, k = r.choice(frame)
        return r.choice([f'setblock {x + i} {TOP + j} {k} {r.choice(FRAME + NOT_FRAME)}', f'setblock {x} {TOP} 0 {r.choice(["air", "conduit[waterlogged=true]", "water"])}', f'setblock {x + 1} {TOP + 1} 1 {r.choice(["glass", "water"])}'])
    return out, change, 32 * (sum(1 for _ in frame) // 7) // 2


def case(seed, k):
    r = random.Random(f'{seed}/{k}')
    x = 400 * k
    kind = os.environ.get('ONLY') or r.choice(['beacon', 'beacon', 'conduit'])
    build, change, reach = (beacon if kind == 'beacon' else conduit)(r, x)
    if kind == 'conduit' and r.random() < .5:
        at = (x + 1.5, TOP + 1, 1.5)
    else:
        far = r.choice([0, 0, reach - 3, reach, reach + .2, reach + .4, reach + .8, reach + 1.2, reach + 1.4, reach + 3])
        at = (x + r.choice([-1, 1]) * far + .5, TOP + r.choice([0, 2, -8, 20]), r.choice([0, 0, -1, 1]) * r.choice([3, far]) + .5)
    events = {}
    for i in range(1, len(STEPS)):
        if r.random() < .5: events[i] = [change() for _ in range(r.choice([1, 1, 2]))]
    # (A beam is followed ten blocks a tick, so what is high above is noticed late.)
    if kind == 'beacon' and r.random() < .5:
        high = [f'setblock {x} {r.randrange(-40, 200)} 0 {r.choice(["glass", "stone", "red_stained_glass", "air", "bedrock", "tinted_glass"])}' for _ in range(3)]
        build.append(high[0])
        for h in high[1:]: events.setdefault(r.randrange(1, len(STEPS)), []).append(h)
    mode = r.choice(['survival'] * 4 + ['creative', 'spectator'])
    if r.random() < .3: events.setdefault(r.randrange(1, len(STEPS)), []).append(f'effect give P{k} {r.choice(["speed", "conduit_power", "haste"])} {r.choice([3, 1000])} {r.choice([0, 1, 2])}')
    return {'kind': kind, 'x': x, 'build': build, 'at': at, 'events': events, 'mode': mode}


class Side:
    def __init__(self, ports, password):
        port, rcon = map(int, ports.split(':'))
        self.cmd = Rcon(rcon, password).cmd
        for c in ('tick unfreeze', 'tick rate 20', 'gamerule spawn_mobs false', 'gamerule advance_time false', 'gamerule advance_weather false', 'gamerule random_tick_speed 0', 'gamerule respawn_radius 0', 'gamerule fall_damage false', 'gamerule natural_health_regeneration false',
                  'weather clear 1000000', 'time set 6000', 'difficulty easy', 'kill @e[type=!player]'): self.cmd(c)
        javabot.HOST, javabot.PORT = '127.0.0.1', port
        self.bots = [Bot(f'P{k}') for k in range(PLAYERS)]
        for b in self.bots:
            b.sock.settimeout(0.002)
            self.pump(0.3)
        for k in range(PLAYERS): self.cmd(f'tp P{k} {400 * (k % LANES)} -52 0')
        self.pump(4)
        self.cmd('tick freeze')

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            for b in self.bots: b.pump(0.004)

    def now(self): return int(re.search(r'(\d+)', self.cmd('time query gametime'))[1])

    def unchanged(self, bot):
        """Leaves out attributes told again with the value they had (vanilla does with every new hour of an effect)."""
        told = bot.__dict__.setdefault('told', {})
        kept = []
        for entry in bot.log:
            _, n, x = entry
            if n == 'update_attributes':
                who, what = x.split(' ', 1)
                what = what.strip()
                if told.get((who, what.split('=')[0])) == what: continue
                told[who, what.split('=')[0]] = what
            kept.append(entry)
        bot.log[:] = kept

    def step(self, n):
        to = self.now() + n
        self.cmd('tick rate 200')
        self.cmd(f'tick step {n}')
        while self.now() < to: self.pump(0.02)
        self.cmd('tick rate 20')
        self.pump(0.15)

    def effects(self, name):
        said = self.cmd(f'data get entity {name} active_effects')
        return f'effects {sorted(re.findall(r"id: .minecraft:(\w+)", said))} {sorted(re.findall(r"amplifier: (\d+)b", said))}'

    def look(self, k, c):
        return [f'block {self.cmd("data get block {} {} 0".format(c["x"], TOP))}', self.effects(f'P{k}')]

    def guests(self, cases): pass

    def play(self, cases):
        # (Mobs and bad air kill some: they come back at once, or their place would never load.)
        for b in self.bots: b.send(RESPAWN['id'], b'\0')
        self.pump(0.2)
        for k, c in cases.items():
            for s in (f'gamemode creative P{k}', f'tp P{k} {c["x"] + .5} {TOP + 6} 0.5', f'effect clear P{k}', f'attribute P{k} max_health base set 20', f'effect give P{k} instant_health 1 9'): self.cmd(s)
        # (The places are far apart: wait until every one is there.)
        for c in cases.values():
            for _ in range(60):
                if all('not loaded' not in self.cmd(f'data get block {c["x"] + dx} {TOP} {dz}') for dx in (-5, 5) for dz in (-5, 5)): break
                self.pump(0.1)
        self.cmd('kill @e[type=!player]')
        for c in cases.values(): self.cmd(f'fill {c["x"] - 5} -60 -5 {c["x"] + 5} -44 5 air strict'), self.cmd(f'fill {c["x"]} -43 0 {c["x"]} 200 0 air strict')
        self.guests(cases)
        self.pump(0.2)
        # (Both clocks at the same place, and no moment for beacons or conduits until all is built.)
        self.step((44 - self.now()) % 80 + 1)
        for k, c in cases.items():
            x, y, z = c['at']
            for s in c['build']:
                said = self.cmd(s)
                if 'rror' in said or '<--' in said: print(s, said)
            # (Nobody falls while they are looked at.)
            self.cmd(f'attribute P{k} gravity base set 0')
            self.cmd(f'gamemode {c["mode"]} P{k}')
            self.cmd(f'tp P{k} {x} {y} {z}')
        self.pump(0.2)
        self.step(79 - self.now() % 80)
        out = {k: [] for k in cases}
        for i, n in enumerate(STEPS):
            for b in self.bots:
                self.unchanged(b)
                b.log.clear()
            for k, c in cases.items():
                for s in c['events'].get(i, []): s(self) if callable(s) else self.cmd(s)
            self.step(n)
            for k, c in cases.items():
                notes = [f'{i} {x}' for x in self.look(k, c)]
                self.unchanged(self.bots[k])
                heard = sorted(f'{i} {n} {x}' for _, n, x in self.bots[k].log if n in HEARD and 'ambient.short' not in x)  # (that one rolls dice for its time)
                out[k].append(notes + heard)
        # (Dead before anybody leaves: what is put away with its place comes back later, on one server sooner than on the other.)
        self.cmd('kill @e[type=!player]')
        self.step(21)
        return out


def same(line):
    """What of a line must be the same."""
    # (Whom a conduit hunts is told by its number.)
    line = re.sub(r'"?Target"?: \[[^\]]*\]', 'Target', line)
    return line


SIDE = Side


def main():
    vanilla, flint, password, reports, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 3, int(rest[1]) if len(rest) > 1 else 1
    packets = json.load(open(f'{reports}/packets.json'))['play']
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    RESPAWN['id'] = packets['serverbound']['minecraft:client_command']['protocol_id']
    only = [tuple(map(int, c.split('/'))) for c in os.environ.get('CASES', '').split(',') if c]
    pool = ThreadPoolExecutor(2)
    sides = [SIDE(vanilla, password), SIDE(flint, password)]
    differ = total = 0
    try:
        for seed in sorted({s for s, _ in only}) or range(first, first + rounds):
            cases = {k: case(seed, k) for k in range(LANES) if not only or (seed, k) in only}
            found = {}
            for turn in range(int(os.environ.get('AGAIN', 1)) + 1):
                if turn: cases = {k: case(seed, k) for k in found}
                if not cases: break
                a, b = pool.map(lambda s: s.play(cases), sides)
                for k in cases:
                    bad, before = [], set()
                    for i in range(len(STEPS)):
                        va, fl = [[same(x) for x in s[k][i]] for s in (a, b)]
                        if 'SHOW' in os.environ: print(*(f'  vanilla {x[:260]}' for x in va), *(f'  flint   {x[:260]}' for x in fl), sep='\n')
                        now = [('vanilla', x) for x in va if va.count(x) > fl.count(x)] + [('flint  ', x) for x in fl if fl.count(x) > va.count(x)]
                        # (What differs still is told once.)
                        bad += [f'    only {who} {x}' for who, x in now if (who, x.split(' ', 1)[1]) not in before]
                        before = {(who, x.split(' ', 1)[1]) for who, x in now}
                    # (What differs only now and then is chance.)
                    found[k] = [x for x in bad if not turn or x in found[k]]
                found = {k: v for k, v in found.items() if v}
            total += LANES if not only else sum(s == seed for s, _ in only)
            for k, bad in found.items():
                c = case(seed, k)
                differ += 1
                print(f'{seed}/{k}: {c["kind"]}, {c["mode"]} at {c["at"]}: {"; ".join(x for x in c["build"] if "fill" not in x or c["kind"] == "beacon")[:700]} {c["events"]}')
                print(*(x[:300] for x in dict.fromkeys(bad)), sep='\n')
            sys.stdout.flush()
    finally:
        for s in sides: s.cmd('tick unfreeze')
    print(f'{total} cases, {differ} differ')


if __name__ == '__main__':
    main()
