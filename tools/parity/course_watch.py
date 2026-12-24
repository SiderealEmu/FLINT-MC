#!/usr/bin/env python3
"""The tracks, streams and pistons of course_fuzz.py, and what a player who watches them is told, tick by tick.

  course_watch.py WORK_DIR VANILLA_DIR FLINT_BINARY [SEED] [COUNT] REPORTS

A Java client hangs between every four lanes (so 80 lanes at most) and notes each packet about what is in them: where a
cart is said to be and how fast, what it looks like, who sits in it, blocks, sounds and particles. A second vanilla runs
beside, and lanes in which those two disagree are left out. ONLY=zoo stands every kind of entity there instead (40 lanes
show all), ONLY=deeds has commands move, hurt, dress and mount them as well, ONLY=traits has
`/data merge` change what is their own, ONLY=shots shoots at mobs and blocks with all that flies. LANE, ONLY and NEW_CARTS=1 as in course_fuzz.py,
SHOW=1 prints all that was said of the lane, LINES=n how much of each lane is shown, BUT=regex leaves out lines, DICE=1 shows
where the two vanillas differ instead (the second as `flint`).
"""
import collections
import os
import re
import shutil
import struct
import sys
import threading
import time

import course_fuzz as cf
import world_swap as ws
import java_diff
import json
import math
import shots
import traits
import javabot
from javabot import rvi

LANE, SHOW, LINES = os.environ.get('LANE'), os.environ.get('SHOW'), int(os.environ.get('LINES', 6))
TICKS = 112
BUT = os.environ.get('BUT')
# What a player starts with, which vanilla tells all the same.
USUAL = {f'player? minecraft:{k}': v for k, v in (('movement_speed', '0.1'), ('block_interaction_range', '4.5'), ('entity_interaction_range', '3'), ('scale', '1'))} | {'player? 6': '0'}
REPEATS = os.environ.get('REPEATS')  # values told again as they were count too
# (Chunks are chunk_compare.py's; the rest is told by the clock.)
SKIP = set('''set_time keep_alive level_chunk_with_light light_update chunk_batch_start chunk_batch_finished forget_level_chunk bundle_delimiter
set_chunk_cache_center set_chunk_cache_radius chunks_biomes commands server_data player_info_update ticking_state ticking_step'''.split())
# (Flint tells of the motion of these only when the game does something with it, which its own test holds to.)
FELT = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../src/game/mob/felt.rs')).read()
UNFELT = {f'minecraft:{k.lower()}' for k in re.findall(r'\bid::([A-Z_]+)', FELT[FELT.index('fn by_kind'):])}


def zoo(r, n):
    """Four kinds of entity side by side on a floor, without a will."""
    kinds = ZOO[n * 4 % len(ZOO):][:4]
    blocks = [((x, y, z), 'stone') for x in range(cf.W) for z in range(cf.W) for y in ((0, 1, 2) if x in (3, 7, 10) or z in (0, 6) else (0,))]
    return blocks, [cf.thing(r, f't{n}x{k}', kind, (1.5 + 3.5 * k, 1, 3.5), (r.choice((0, 0.1)), 0, r.choice((0, 0.1)))) for k, kind in enumerate(kinds)], []


DEEDS = ['tp {w} ~{a} ~{b} ~{c}', 'tp {w} ~ ~{b} ~ {yaw} {pitch}', 'rotate {w} {yaw} {pitch}', 'tp {w} {o}', 'data merge entity {w} {{Motion:[{x}d,{y}d,{z}d]}}', 'damage {w} {hurt}',
         'damage {w} {hurt} player_attack at ~5 ~2 ~5', 'effect give {w} {effect} {long} {n}', 'effect clear {w}', 'ride {w} mount {o}', 'ride {w} dismount', 'attribute {w} scale base set {scale}',
         'attribute {w} movement_speed base set {scale}', 'attribute {w} max_health base set {hearts}', 'item replace entity {w} {slot} with {item}', 'data merge entity {w} {{CustomName:"{long}",CustomNameVisible:{bit}b}}',
         'data merge entity {w} {{Glowing:{bit}b}}', 'data merge entity {w} {{Fire:{long}s}}', 'data merge entity {w} {{HasVisualFire:{bit}b}}', 'data merge entity {w} {{NoGravity:{bit}b}}', 'data merge entity {w} {{Silent:{bit}b}}',
         'data merge entity {w} {{Invulnerable:0b}}', 'data merge entity {w} {{Air:{long}s}}', 'data merge entity {w} {{Health:{hearts}f}}', 'data merge entity {w} {{TicksFrozen:{long}}}', 'data merge entity {w} {{NoAI:{bit}b}}',
         'summon tnt ~{far} ~2 ~{far} {{fuse:0,explosion_power:{scale}f}}', 'kill {w}', 'data merge entity {w} {{Tags:["{w1}","t"]}}', 'data merge entity {w} {{Rotation:[{yaw}f,{pitch}f]}}', 'data merge entity {w} {{Age:-{long},IsBaby:{bit}b}}',
         'data merge entity {w} {{fall_distance:{hearts}d}}', 'enchant {w} sharpness', 'data merge entity {w} {{OnGround:{bit}b}}', 'data merge entity {w} {{Pos:[0d,0d,0d]}}', 'summon creeper ~7 ~1 ~4 {{Fuse:0s,ExplosionRadius:1b,ignited:1b}}']
EFFECTS, SLOTS = 'speed slowness invisibility glowing levitation slow_falling poison regeneration absorption wither instant_health instant_damage fire_resistance health_boost infested oozing'.split(), 'armor.head armor.chest armor.legs armor.feet weapon.mainhand weapon.offhand armor.body saddle contents'.split()


def deeds(r, n):
    """The same, and what commands do to them, one after the other."""
    r.shuffle(LOT := list(range(len(ZOO))))
    names, clock = [f't{n}x{k}' for k in range(4)], []
    kinds = [ZOO[(n * 4 + k) % len(ZOO)] for k in range(2)] + [ZOO[k] for k in LOT[:2]]
    things = [cf.thing(r, w, kind, (1.5 + 3.5 * k, 1, 3.5), (0, 0, 0)) for k, (w, kind) in enumerate(zip(names, kinds))]
    for t in range(4, 100, 4):
        w, o = r.sample(names, 2)
        cmd = r.choice(DEEDS)
        if cmd.startswith('kill') and r.random() < 0.7: continue
        if 'Pos:' in cmd: cmd = 'data get entity {w} Pos'
        some = lambda k: round(r.uniform(-k, k), 3)
        cmd = cmd.format(w=f'@e[tag={w},limit=1]', o=f'@e[tag={o},limit=1]', w1=w, a=some(3), b=round(r.uniform(0, 2), 3), c=some(3), yaw=some(180), pitch=some(80), x=some(.5), y=some(.5), z=some(.5), hurt=r.choice((0.5, 1, 3)),
                         effect=r.choice(EFFECTS), long=r.randrange(1, 300), n=r.randrange(3), scale=r.choice((0.5, 1, 1.5, 0.3)), hearts=r.randrange(1, 30), slot=r.choice(SLOTS),
                         item=r.choice(('stone', 'iron_helmet', 'elytra', 'bow', 'iron_sword', 'saddle', 'wolf_armor', 'air', 'diamond_horse_armor', 'carved_pumpkin')), bit=r.randrange(2), far=r.choice((3, 5, 7)))
        clock.append((t, None, f'execute at @e[tag={w},limit=1] run {cmd}'))
    blocks, _, _ = zoo(r, 0)
    return blocks, things, clock


def its_own(r, n):
    """The same, and `/data merge` changes what is each one's own."""
    blocks, things, _ = zoo(r, n)
    kinds, clock = ZOO[n * 4 % len(ZOO):][:4], []
    for t in range(4, 100, 2):
        k = r.randrange(len(things))
        clock.append((t, None, f'data merge entity @e[tag=t{n}x{k},limit=1] {{{traits.merge(r, kinds[k])}}}'))
    return blocks, things, clock


ZOO = []
cf.SCENE_OF['zoo'] = zoo
cf.SCENE_OF['deeds'] = deeds
cf.SCENE_OF['traits'] = its_own
cf.SCENE_OF['shots'] = shots.scene


def corner(n): return n % 8 * cf.APART + 1, cf.BASE, n // 8 * cf.APART + 1


def lane_at(x, z):
    n = int(z // cf.APART) * 8 + int(x // cf.APART)
    return n if x >= 0 and z >= 0 and x < 8 * cf.APART else None


class Stands:
    """Where a client has a thing after what it was told: places in 1/4096 of a block and angles in 1/256 of a turn, as
    moves say them. (Flint tells the living that leave or touch the ground by a relative move where vanilla sends an
    absolute place, and the last bits of it once they rest: a client ends up with the same.)"""

    def __init__(self, at, turned, head): self.at, self.turned, self.head, self.ground = self.units(at), turned, head, None

    @staticmethod
    def units(p): return tuple(math.floor(v * 4096 + 0.5) for v in p)

    @staticmethod
    def angle(v): return math.floor(v * 256 / 360) & 255

    def go(self, name, d, usual):
        """Takes in a packet that moves it: what that says, as text, and whether its head turned as well. A step that took as long
        as clients give it anyway is the same as none."""
        was, head, now, steps, j = (self.at, self.turned, self.ground), self.head, 0, [], 0
        if name == 'entity_position_sync':
            if d[0]:
                n, j = rvi(d, 1)
                for _ in range(n):
                    p = self.units(struct.unpack_from('>ddd', d, j))
                    t, j = rvi(d, j + 24)
                    steps.append((p, t))
                now, j = d[j], j + 1
            else: steps, j = [(self.units(struct.unpack_from('>ddd', d, 1)), usual)], 25
            yaw, pitch, head = (self.angle(v) for v in struct.unpack_from('>fff', d, j))
            self.turned, self.ground = (yaw, pitch), d[j + 12]
        else:
            props, j = rvi(d, 0)
            if props >> 1: now, j = d[j], j + 1
            p = self.at
            for _ in range(max(props >> 1, 1)):
                t = usual
                if props >> 1: t, j = rvi(d, j)
                p = tuple(a + b for a, b in zip(p, struct.unpack_from('>hhh', d, j)))
                steps.append((p, t))
                j += 6
            if name == 'move_entity_pos_rot': self.turned = d[j], d[j + 1]
            self.ground = props & 1
        self.at, turned, self.head = steps[-1][0], self.head is not None and head != self.head, head
        # (An absolute place where it stands already says nothing.)
        if name == 'entity_position_sync' and was == (self.at, self.turned, self.ground) and not now: return None, turned
        said = ', '.join(' '.join(f'{v / 4096:.4f}' for v in p) + (f' in {t}' if now or len(steps) > 1 or t != usual else '') for p, t in steps)
        return said + (' at once' if now else '') + f' turned {self.turned[0]} {self.turned[1]} ground {self.ground}', turned


def pieces(d):
    """The pieces of a text one after the other."""
    return ''.join(d[m.end():m.end() + int.from_bytes(m[1], 'big')].decode() for m in re.finditer(rb'\x04text(..)', d, re.S))


class Watcher(java_diff.Bot):
    """Notes (tick, lane, of whom, packet, what it says)."""

    def __init__(self, name):
        self.tick, self.notes, self.lane_of, self.told, self.usual, self.stands, self.unfelt = 0, [], {}, {}, {}, {}, set()
        super().__init__(name)

    def note(self, lane, who, name, said):
        # (Vanilla tells values again that are what they were.)
        if name in ('set_entity_data', 'update_attributes') and '=' in said and not REPEATS:
            what, value = said.split('=', 1)
            if self.told.get((lane, who, name, what), USUAL.get(re.sub(r'^[WV]\d+ ', 'player? ', what))) == value: return
            self.told[lane, who, name, what] = value
        if name == 'entity_event' and said.endswith(' 55'):
            # (What was in one hand is in the other.)
            hands = [(lane, who, 'set_equipment', f'{said[:-3]} slot {i}') for i in (0, 1)]
            self.told[hands[0]], self.told[hands[1]] = self.told.get(hands[1]), self.told.get(hands[0])
        # (And a horn that was blown is still the horn it was.)
        if name == 'set_equipment' and not REPEATS:
            what, value = said.split(':', 1)
            if self.told.get((lane, who, name, what)) == value: return
            self.told[lane, who, name, what] = value
        # (They make sounds whenever they feel like it, things fly anywhere, and what blasts reach is a throw of dice.)
        if name.startswith('sound') and '.ambient' in said or 'shots' in cf.SCENES and who in ('item?', 'experience_orb?'): return
        if name == 'explode' and 'shots' in cf.SCENES: said = said[:48]
        # (Nor is the same push told twice in a tick news.)
        if name == 'set_entity_motion' and not REPEATS and (self.tick, lane, who, name, said) in self.notes[-40:]: return
        # (The colours of effects come in no order.)
        said = re.sub(r'(?<=t17=0[2-9])(1cff[0-9a-f]{6})+', lambda m: ''.join(sorted(re.findall('.{10}', m[0]))), said)
        # (A new one with an old one's name: nothing was said of it yet.)
        if name == 'add_entity': self.told = {k: v for k, v in self.told.items() if k[:2] != (lane, who)}
        if self.tick and lane is not None: self.notes.append((self.tick, lane, who, name, said))

    def ent(self, i):
        # (Who rides is told before the rider is: `run` puts the name in.)
        return super().ent(i) if i == self.id or i in self.ents else f'<{i}>'

    def norm(self, name, d):
        if name == 'system_chat':
            if b'a tick' in d: self.tick += 1
            elif re.search(rb'speed [WVR]', d):
                text = pieces(d)
                n, speed, ground = re.search(r'[WVR](\d+)', text), re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', text), re.search(r'([01])b', text)
                self.note(int(n[1]), n[0], 'speed', ' '.join(f'{float(v) + 0:.3f}' for v in speed) + f' ground {ground[1]}')
        elif name == 'add_entity':
            i, j = rvi(d, 0)
            a, b, c, mark = struct.unpack_from('>iiii', d, j)
            kind, k = rvi(d, j + 16)
            x, y, z = struct.unpack_from('>ddd', d, k)
            named, old = mark == 7 and 0 <= a < 999, self.ents.get(i)
            self.ents[i] = f't{a}x{b}' + 'p' * c if named else self.one_of('entity_type', kind).removeprefix('minecraft:') + '?'
            if self.one_of('entity_type', kind) in ('minecraft:mannequin', 'minecraft:player'): self.usual[i] = 2
            (self.unfelt.add if self.one_of('entity_type', kind) in UNFELT else self.unfelt.discard)(i)
            if old and self.one_of('entity_type', kind) == 'minecraft:player': self.ents[i] = old
            self.lane_of[i] = a if named else lane_at(x, z)
            # (Its motion is one byte, or six and perhaps more of the scale.)
            m = k + 24
            m = m + 1 if not d[m] else rvi(d, m + 6)[1] if d[m] & 4 else m + 6
            # (Vanilla's players have their heads anywhere at first.)
            self.stands[i] = Stands((x, y, z), (d[m + 1], d[m]), None if self.one_of('entity_type', kind) == 'minecraft:player' else d[m + 2])
            self.note(self.lane_of[i], self.ents[i], name, f'at {x:.4f} {y:.4f} {z:.4f} {d[k + 24:].hex()}')
        elif name == 'remove_entities':
            n, j = rvi(d, 0)
            for _ in range(n):
                e, j = rvi(d, j)
                self.note(self.lane_of.get(e), self.ent(e), name, '')
        elif name in ('entity_position_sync', 'move_entity_pos', 'move_entity_pos_rot'):
            e, j = rvi(d, 0)
            if e not in self.stands: return []
            said, turned = self.stands[e].go(name, d[j:], self.usual.get(e, 3))
            if said: self.note(self.lane_of.get(e), self.ent(e), 'moved', said)
            if turned: self.note(self.lane_of.get(e), self.ent(e), 'rotate_head', f'{self.stands[e].head:02x}')
        elif name == 'teleport_entity':
            e, j = rvi(d, 0)
            self.note(self.lane_of.get(e), self.ent(e), name, d[j:].hex())
            if e in self.stands: self.stands[e].at = Stands.units(struct.unpack_from('>ddd', d, j))
        elif name in ('entity_event', 'set_entity_link'):
            e = struct.unpack_from('>i', d)[0]
            self.note(self.lane_of.get(e), self.ent(e), name, super().norm(name, d))
        elif name in ('move_entity_rot', 'rotate_head', 'set_entity_motion', 'move_minecart_along_track') or name in java_diff.BY_ENTITY:
            e, j = rvi(d, 0)
            if name == 'set_entity_motion' and e in self.unfelt: return []
            if name == 'move_entity_rot' and e in self.stands: self.stands[e].ground, self.stands[e].turned = d[j], (d[j + 1], d[j + 2])
            if name == 'rotate_head' and e in self.stands: self.stands[e].head = d[j]
            said = super().norm(name, d) if name in java_diff.BY_ENTITY else d[j:].hex()
            for one in said if isinstance(said, list) else [said]: self.note(self.lane_of.get(e), self.ent(e), name, one)
        elif name == 'sound_entity':
            said = super().norm(name, d)
            _, j = self.sound(d)
            e, _ = rvi(d, rvi(d, j)[1])
            self.note(self.lane_of.get(e), self.ent(e), name, said)
        else:
            said = super().norm(name, d)
            for one in said if isinstance(said, list) else [said]:
                at = re.search(r'at \(?(-?[\d.]+),? (-?[\d.]+),? (-?[\d.]+)|^\((-?\d+), (-?\d+), (-?\d+)\)', one)
                if at:
                    x, z = float(at[1] or at[4]), float(at[3] or at[6])
                elif name == 'level_particles' and len(d) > 26:
                    x, z = struct.unpack_from('>d', d, 2)[0], struct.unpack_from('>d', d, 18)[0]
                elif name == 'explode':
                    x, z = struct.unpack_from('>d', d, 0)[0], struct.unpack_from('>d', d, 16)[0]
                else: continue
                self.note(lane_at(x, z), '-', name, one)
        return []


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    pack = f'{folder}/world/datapacks/s'
    os.makedirs(f'{pack}/data/s/function')
    os.makedirs(f'{pack}/data/minecraft/tags/function')
    open(f'{pack}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 1, "max_format": 999}}')
    build, go, clock = [], [], {}
    for n, ((blocks, things, beats), _) in enumerate(cf.plan()):
        if LANE and n != int(LANE): continue
        x, y, z = corner(n)
        build += [f'fill {x - 1} {y - 1} {z - 1} {x + cf.W} {y + cf.H} {z + cf.W} barrier', f'fill {x} {y} {z} {x + cf.W - 1} {y + cf.H - 1} {z + cf.W - 1} air']
        put = lambda p, b: f'setblock {x + p[0]} {y + p[1]} {z + p[2]} {b}'
        build += [put(p, b) for p, b in blocks if 0 <= p[0] < cf.W and 0 <= p[1] < cf.H and 0 <= p[2] < cf.W]
        for _, s in things:
            s = re.sub(r'Tags:\[t(\d+)x(\d+)(p?),t\]', lambda m: f'{m[0]},UUID:[I;{m[1]},{m[2]},{len(m[3])},7]', s)
            go.append(f'execute positioned {x}.0 {y}.0 {z}.0 run ' + re.sub(r'(summon \w+) (\S+) (\S+) (\S+)', r'\1 ~\2 ~\3 ~\4', s))
        for t, p, b in beats: clock.setdefault(t, []).append(put(p, b) if p else b)
    # What a tick holds stands behind its mark.
    clock[1] = go + clock.get(1, [])
    start = [f'schedule function s:at{t} {t + 1}t append' for t in range(1, TICKS + 2)]
    files = [('build', build), ('start', start)] + [(f'at{t}', ['tellraw @a "a tick"'] + clock.get(t, [])) for t in range(1, TICKS + 2)]
    for name, lines in files: open(f'{pack}/data/s/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
    s = ws.Server(kind, folder, where, 'flat', 'false', packs='vanilla,minecart_improvements' if os.environ.get('NEW_CARTS') else 'vanilla')
    for c in ('spawn_mobs false', 'random_tick_speed 0', 'advance_time false', 'max_block_modifications 100000', 'max_entity_cramming 0', 'command_block_output false', 'spectators_generate_chunks true', *(('block_drops false', 'mob_drops false', 'entity_drops false') if 'shots' in cf.SCENES else ())): s.cmd(f'gamerule {c}')
    s.cmd('time set midnight')  # (Nobody burns.)
    s.cmd('tick unfreeze')
    rows = (cf.COUNT + 7) // 8
    for row in range(rows): s.cmd(f'forceload add 0 {row * cf.APART} 255 {row * cf.APART + 31}')
    for i in range(16 * rows * 2):
        for _ in range(200):
            if 'passed' in s.cmd(f'execute if loaded {i % 16 * 16} 0 {i // 16 * 16}'): break
            time.sleep(0.1)
    # One watcher to four lanes: a row of two and the two behind them.
    groups = sorted({(n % 8 // 2, n // 8 // 2) for n in range(cf.COUNT) if not LANE or n == int(LANE)})
    bots = []

    def pump(secs):
        end = time.time() + secs
        while time.time() < end:
            for b in bots: b.pump(0.002)
    for i, (a, b) in enumerate(groups):
        with ws.JOIN:
            javabot.HOST, javabot.PORT = '127.0.0.1', ws.PORTS[kind][0]
            bots.append(Watcher(f'P{i}'))
        bots[-1].sock.settimeout(0.002)
        while not bots[-1].pos: pump(0.1)
        pump(0.3)
        s.cmd(f'gamemode spectator P{i}')
        s.cmd(f'tp P{i} {(a * 2 + 1) * cf.APART - 0.5} {cf.BASE + 3} {(b * 2 + 1) * cf.APART - 0.5}')
    pump(5)
    s.cmd('tick freeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])

    def step(n):
        end = now() + n
        s.cmd(f'tick step {n}')
        while now() < end: pump(0.05)
        pump(0.4)
    if 'Failed to load function' in open(f'{folder}/server.log').read():
        s.stop()
        sys.exit(f'a function is wrong: {folder}/server.log')
    s.cmd('function s:build')
    step(60)
    s.cmd('function s:start')
    step(TICKS + 4)
    for (a, b), bot in zip(groups, bots):
        mine = {b * 16 + a * 2, b * 16 + a * 2 + 1, b * 16 + 8 + a * 2, b * 16 + 9 + a * 2}
        for t, lane, who, name, said in bot.notes:
            said = re.sub(r'<(\d+)>', lambda m: bot.ents.get(int(m[1]), '?'), said)
            if lane in mine and t <= TICKS and not (BUT and re.search(BUT, f'{who} {name} {said}')): out[lane].append((t, who, name, said))
    s.stop()


def compare(said, title, kind_of):
    """What vanilla and Flint said of each lane, where a second vanilla said the same as the first."""
    differ, dice, kinds = 0, 0, collections.Counter()
    a, twin, b = said
    if os.environ.get('DICE'): b, twin = twin, a
    for n in range(cf.COUNT):
        if LANE and n != int(LANE): continue
        if sorted(a[n]) != sorted(twin[n]): dice += 1
        va, vt, vb = (collections.Counter(x[n]) for x in (a, twin, b))
        apart = sorted(((va - vt) + (vt - va)).elements())
        # (From where chance had its say, nothing can be said.)
        chance = apart[0][0] if apart else 9999
        if not LANE: va, vb = (collections.Counter({l: k for l, k in c.items() if l[0] < chance}) for c in (va, vb))
        lines = [(l, 'only vanilla') for l in (va - vb).elements()] + [(l, 'only flint  ') for l in (vb - va).elements()]
        if SHOW: lines += [(l, 'both        ') for l in (va & vb).elements()]
        if apart: print(f'  dice in lane {n} from {chance}: {" ".join(map(str, apart[0][1:]))[:130]}')
        if not lines: continue
        differ += 1
        lines.sort()
        kinds.update({(l[2], side) for l, side in lines})
        print(f'lane {n} ({title(n)}), {len(lines)} lines')
        for (t, who, name, x), side in lines[:None if SHOW else LINES]: print(f'  {t:3} {side} {who} {kind_of(n, who)} {name} {x[:150]}')
    for (name, side), c in kinds.most_common(): print(f'{c:4} lanes: {side} {name}')
    print(f'seed {cf.SEED}: {differ} of {cf.COUNT} lanes differ, dice in {dice}, {sum(len(v) for v in a.values())} things said')


def read_reports(reports):
    packets = json.load(open(f'{reports}/packets.json'))
    Watcher.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for r, v in json.load(open(f'{reports}/registries.json')).items():
        Watcher.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    ZOO.extend(sorted(k.removeprefix('minecraft:') for k in Watcher.kinds['entity_type'].values() if k not in ('minecraft:player', 'minecraft:fishing_bobber', 'minecraft:lightning_bolt')))
    java_diff.SKIP.clear()
    java_diff.SKIP.update(SKIP)


def main():
    work, vanilla, flint = sys.argv[1:4]
    read_reports(sys.argv[6])
    said = [collections.defaultdict(list) for _ in range(3)]
    jobs = [threading.Thread(target=run, args=j) for j in ((k, f'{work}/{k}', w, o) for k, w, o in zip(('vanilla', 'twin', 'flint'), (vanilla, vanilla, flint), said))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    plans = cf.plan()
    kinds = [{w: s.split()[1] for w, s in things} for (_, things, _), _ in plans]
    compare(said, lambda n: plans[n][1], lambda n, who: kinds[n].get(who.rstrip('p'), ''))


if __name__ == '__main__':
    main()
