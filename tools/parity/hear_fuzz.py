#!/usr/bin/env python3
"""What two players are told of right clicks at random (or, with DIG=1, of broken blocks): one of them
clicks, the other stands by. Sounds, particles, events, arm swings, items, advancements: every packet
of a click and the two ticks after it, on a vanilla server and on Flint.

  hear_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

The boxes and clicks are those of use_fuzz.py (ONLY, ON, OTHER, CASES, DIG work here too), and the
packets are made alike by java_diff.py. A round is 504 clicks. What differs is played again a few
times: only what is told every time on one server and never on the other counts.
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
import block_fuzz
import dispense_fuzz as boxes
import java_diff
import javabot
import use_fuzz
from block_fuzz import Blocks, Side
from java_diff import Bot, harmless, heard

boxes.CHUNKS = 4
use_fuzz.CELLS = CELLS = 4 * 9 * 14
AGAIN = int(os.environ.get('AGAIN', 3))
SHOW = 'SHOW' in os.environ  # everything said, as it was said
DEFAULTS = {'cat 23=14', 'pig 19=1', 'painting 8=3', 'item_frame 8=3', 'glow_item_frame 8=3', 'goat 19=1', 'goat 20=1', 'dolphin 1=4800', 'sulfur_cube 19=-1', 'creaking 16=1', 'bee 19=18446744069414584319'}
NAMES = (use_fuzz.ME, 'Watcher')


class Ear(Bot):
    reads = 0

    def until(self, word):
        """Reads up to a word said to everybody."""
        end = time.time() + 20
        while time.time() < end:
            for i in range(self.reads, len(self.log)):
                if self.log[i][1] == 'system_chat' and word in self.log[i][2]:
                    said = self.log[self.reads:i]
                    self.reads = i + 1
                    return said
            self.pump(0.0005)
        raise RuntimeError(f'{self.name} never heard {word}')


def alike(said, last):
    """The things said of a click, without what is up to chance or to the clock."""
    out = set()
    for n, x in heard([('', n, x) for _, n, x in said], ''):
        if n in ('block_changed_ack', 'player_position', 'set_cursor_item', 'ticking_step', 'ticking_state', 'player_rotation'): continue
        x = x.replace(', "align_items_to_bottom": 0.0}', '}')
        if n == 'add_entity': x = x.split(' at ')[0]
        # Block entities with nothing to show, and what every new mob of its kind has anyway.
        if n == 'block_entity_data' and x.endswith((' {}', ' {"components": {}}', ' {"Items": []}')): continue
        if n == 'update_attributes' and not x.endswith(']') and not x.startswith(('me', 'player')): continue
        # Values an entity has anyway, which only one of the two spells out; where something fell from.
        if n == 'set_entity_data' and (x in DEFAULTS or x.startswith(('falling_block 8:', 'armor_stand 18:t9=c12'))): continue
        # The fuse of TNT, which clients count down themselves; a blow at the air, which no game sends.
        if n == 'set_entity_data' and x.startswith('tnt ') or n == 'block_destruction' or n == 'level_event' and x.endswith('data 0 0'): continue
        # Sneaking, which Flint tells a moment later.
        if n == 'waypoint' or n == 'set_entity_data' and x.startswith(('me 0=', 'player 0=', 'me 6=', 'player 6=')): continue
        # Vanilla tells again what is in the hand of who begins to use it, and what a tool does when it wears.
        if n in ('set_equipment', 'update_attributes') and x.startswith(('me', 'player')):
            what = (n, x.split(': ')[0].split('=')[0])
            if last.get(what) == x: continue
            last[what] = x
        out.add((n, x))
    return out


def play(side, clicks):
    """What each of the two was told of each click."""
    first = []
    for k, c in enumerate(clicks):
        if c is None: continue
        at = boxes.corner(k)
        first.append(f'fill {" ".join(map(str, at))} {at[0] + 4} {at[1] + 4} {at[2] + 4} bedrock strict')
        first.append(f'fill {at[0] + 1} {at[1] + 1} {at[2] + 1} {at[0] + 3} {at[1] + 3} {at[2] + 3} air strict')
        first += c.build(at)
        there = [f'tp @a {at[0] + 2.5} {at[1] + 1} 14.5']
        with open(os.path.join(side.pack, f'u{k}.mcfunction'), 'w') as f: f.write('\n'.join(there + c.hold()) + '\n')
    with open(os.path.join(side.pack, 'd0.mcfunction'), 'w') as f: f.write('\n'.join(first) + '\n')
    r = side.rcon.cmd
    r('reload')
    r('kill @e[type=!player]')
    r('function b:d0')
    r('kill @e[type=!player]')
    out = {}
    actor, watcher = side.ears
    last = [{}, {}]
    for k, c in enumerate(clicks):
        if c is None: continue
        r(f'function b:u{k}')
        r(f'tellraw @a "put {k}."')
        for e, l in zip(side.ears, last): alike(e.until(f'put {k}.'), l)
        actor.sneak(c.sneak)
        actor.look(c.yaw, c.pitch)
        actor.send(13)
        time.sleep(0.02)
        r(f'tellraw @a "ready {k}."')
        for e, l in zip(side.ears, last): alike(e.until(f'ready {k}.'), l)
        use_fuzz.Player.press(actor, boxes.corner(k), c)
        actor.send(13)
        while not any(n == 'block_changed_ack' for _, n, _ in actor.log[actor.reads:]): actor.pump(0.0005)
        r('tick step 2')
        time.sleep(0.012)
        r(f'tellraw @a "done {k}."')
        # (Screens do not stay open till the next box.)
        actor.send(19, javabot.vi(actor.window))
        said = [e.until(f'done {k}.') for e in side.ears]
        if SHOW: print(f'{side.name} {k}:', *[f'\n    {who} {n} {x[:150]}' for who, l in zip(('actor  ', 'watcher'), said) for _, n, x in l])
        out[k] = [alike(l, m) for l, m in zip(said, last)]
    r('kill @e[type=!player]')
    return out


def main():
    ports, password, reports, worlds = [p.split(':') for p in sys.argv[1:3]], sys.argv[3], sys.argv[4], sys.argv[5:7]
    rounds, seed = (int(sys.argv[i]) if len(sys.argv) > i else d for i, d in ((7, 1), (8, 1)))
    with open(f'{reports}/packets.json') as f: packets = json.load(f)
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    with open(f'{reports}/registries.json') as f:
        for r, v in json.load(f).items(): Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    javabot.HOST = '127.0.0.1'
    use_fuzz.items_of(reports)
    block_fuzz.OUT = use_fuzz.OUT
    blocks = Blocks(reports)
    only = [int(k) for k in os.environ.get('CASES', '').split(',') if k]
    sides = [Side(p[1], password, w) for p, w in zip(ports, worlds)]
    for s, p, s.name in zip(sides, ports, ('vanilla', 'flint')):
        r = s.rcon.cmd
        r('tick unfreeze')
        r('tick rate 20')
        r(f'forceload add 0 0 {boxes.CHUNKS * 16 + 15} 31')
        s.ears = []
        for name in NAMES:
            javabot.PORT = int(p[0])
            e = Ear(name)
            e.sock.settimeout(0.002)
            for _ in range(200):
                e.pump(0.05)
                if e.pos and e.id: break
            e.send(44)
            s.ears.append(e)
            r(f'gamemode survival {name}')
            r(f'attribute {name} gravity base set 0')
            r(f'effect give {name} resistance infinite 4 true')
        r(f'tp @a 32 120 14.5')
        for _ in range(60):
            for e in s.ears: e.pump(0.05)
        for a, v in (('block_interaction_range', 64), ('block_break_speed', 1024 if use_fuzz.DIG else 1)): r(f'attribute {NAMES[0]} {a} base set {v}')
        r(f'effect give {NAMES[0]} haste infinite 255 true' if use_fuzz.DIG else f'effect clear {NAMES[0]} haste')
        r('tick rate 1000')
        r('tick freeze')
    total, counts = 0, {}
    with ThreadPoolExecutor(2) as pool:
        for n in range(seed, seed + rounds):
            clicks = [use_fuzz.Click(blocks, random.Random(n * 100000 + k)) for k in range(CELLS)]
            # (No game hits air, water or lava.)
            if use_fuzz.DIG: clicks = [None if re.match('(void_|cave_)?air|water|lava|bubble', c.blocks[c.target]) else c for c in clicks]
            if only: clicks = [c if k in only else None for k, c in enumerate(clicks)]
            got = list(pool.map(lambda s: play(s, clicks), sides))
            # What was always said, and what was ever said, on each server.
            always = [{k: [set(x) for x in v] for k, v in g.items()} for g in got]
            ever = [{k: [set(x) for x in v] for k, v in g.items()} for g in got]

            def odd(k):
                out = []
                for who in (0, 1):
                    for here, there in ((0, 1), (1, 0)):
                        for x in sorted(always[here][k][who] - ever[there][k][who]):
                            if here == 0 or not harmless(*x): out.append((who, here, x))
                return out
            left = [k for k in got[0] if odd(k)]
            for _ in range(AGAIN):
                if not left: break
                again = list(pool.map(lambda s: play(s, [c if k in left else None for k, c in enumerate(clicks)]), sides))
                for i, g in enumerate(again):
                    for k in left:
                        for who in (0, 1):
                            always[i][k][who] &= g[k][who]
                            ever[i][k][who] |= g[k][who]
                left = [k for k in left if odd(k)]
            for k in left:
                total += 1
                print(f'{n}/{k}: {clicks[k]}')
                for who, here, (name, x) in odd(k):
                    print(f'    {("actor  ", "watcher")[who]} only {("vanilla", "flint  ")[here]} {name} {x[:220]}')
                    counts[who, here, name] = counts.get((who, here, name), 0) + 1
            sys.stdout.flush()
    for s in sides:
        s.rcon.cmd('kill @e[type=!player]')
        s.rcon.cmd('tick rate 20')
    for (who, here, name), n in sorted(counts.items(), key=lambda x: -x[1]): print(f'{n:5} {("actor  ", "watcher")[who]} only {("vanilla", "flint  ")[here]} {name}')
    print(f'{rounds * CELLS} clicks, {total} differ')


if __name__ == '__main__':
    main()
