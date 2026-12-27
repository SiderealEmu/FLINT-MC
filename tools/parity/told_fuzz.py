#!/usr/bin/env python3
"""What are players' games told when random commands run? Vanilla, a second vanilla and Flint side by side.

  told_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

The commands and the world they run in are command_fuzz.py's; three clients (Ann and Bob, who the commands know, and
Cid, who watches from the Nether) note every packet. After each command they wait for four ticks and for a mark, so
that each packet belongs to one command. Told is what only one server said, but for commands where the two vanillas
differ (chance). ONLY=title,bossbar: only these commands. LENGTH=40: commands in a batch. FAST=3: ticks to wait. BATCH=3,5: only these
(SHOW=1 prints its commands). TELL=item: all that is said with this in it. NEAR=1: what comes one command sooner or later is the same
(for what happens every so many ticks), and commands with chance in them are looked at too: told is what both vanillas say or neither.
SKIP=slime|silverfish: nothing with this in it is told. COMMANDS=FILE: these commands, one in a line, instead of random ones. PACKS=FOLDER,...: these data packs are in the worlds too (such as deeds.py's).
"""
import collections
import json
import os
import random
import re
import shutil
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import command_fuzz as cz
import course_fuzz  # noqa: F401 (the second vanilla's ports)
import course_watch as cw
import java_diff
import javabot
import world_swap as ws
from javabot import rvi, vi

SEED, BATCHES = int(sys.argv[4]), int(sys.argv[5])
LENGTH, WAIT = int(os.environ.get('LENGTH', 40)), float(os.environ.get('FAST', 4))
RATE = int(os.environ.get('RATE', 60))
NEAR = bool(os.environ.get('NEAR'))
SKIP = set('''keep_alive level_chunk_with_light light_update chunk_batch_start chunk_batch_finished forget_level_chunk bundle_delimiter
set_chunk_cache_center chunks_biomes commands server_data ticking_state ticking_step move_minecart_along_track'''.split())
MARK = 'the mark'
# (Who comes by himself once a command lets mobs come.)
COME = re.compile(r'(entity\.)?(slime|piglin|zombified_piglin|ghast|magma_cube|strider|hoglin|enderman|skeleton|chicken|sheep|horse|donkey|rabbit)\b')
HURTS = re.compile(r'\b(damage|effect|data|attribute|kill)\b')
TURNS = re.compile(r'\b(rotate|tp|teleport|summon|data|function|spreadplayers)\b')
MOVES = ('entity_position_sync', 'move_entity_pos', 'move_entity_pos_rot', 'move_entity_rot', 'rotate_head', 'teleport_entity')


class Ear(java_diff.Bot):
    """Notes (batch, command, packet, what it says)."""

    def __init__(self, name):
        self.at, self.marks, self.notes, self.died, self.stands, self.was, self.held, self.teams, self.turning, self.hurting, self.dots, self.shown = (-1, 0), 0, [], False, {}, {}, {}, {}, False, False, {}, {}
        self.level, self.clocks, self.book, self.blocks = 0, {}, [], {}
        self.on, self.was_on = {}, {}  # who is on which team
        super().__init__(name)

    def back(self):
        self.died = False
        self.send(12, vi(0))

    def place(self):
        """Where everything it can see is now, once per command."""
        for i, s in self.stands.items():
            at, looks = tuple(round(v / 4096, 2) for v in s.at), (s.turned, s.head)
            was, self.was[i] = self.was.get(i, (None, None)), (at, looks)
            if COME.match(self.ent(i)): continue
            # (Mobs look about and things roll by chance.)
            if was != (at, looks) and (self.turning or self.ent(i) not in ('pig', 'cow', 'zombie', 'item', 'experience_orb', 'arrow')):
                self.notes.append((*self.at, 'stands', f'{self.ent(i)} {at} {looks if self.turning else ""}'))
        for who, dot in self.dots.items():
            if self.shown.get(who) != dot: self.notes.append((*self.at, 'waypoint', f'{who} {dot}'))
        self.notes += [(*self.at, 'waypoint', f'{who} gone') for who in self.shown if who not in self.dots]
        self.shown = dict(self.dots)
        if self.book: self.notes.append((*self.at, 'recipe_book_add', f'{len(self.book)} {sum(self.book)}'))
        self.book = []
        for team, said in self.teams.items(): self.notes.append((*self.at, 'set_player_team', f'{team}: {said}'))
        self.teams.clear()
        for who in sorted(self.on.keys() | self.was_on.keys()):
            if self.on.get(who) != self.was_on.get(who): self.notes.append((*self.at, 'set_player_team', f'{who if len(who) < 36 else 'an entity'} on {self.on.get(who)}'))
        self.was_on = dict(self.on)

    def waypoint(self, d):
        """The dots on the locator bar: what is told of one that is there may be said in two ways."""
        # (On vanilla a change of a team shows its members to all levels, wherever they are: left out on purpose.)
        if self.name == 'Cid': return []
        op, j = rvi(d, 0)
        who, j = d[j:j + 17].hex(), j + 17
        i, j = rvi(d, j)
        style, j = d[j:j + i].decode(), j + i
        color = d[j + 1:j + 4].hex() if d[j] else None
        j += 4 if d[j] else 1
        if op == 1: self.dots.pop(who, None)
        elif op == 0: self.dots[who] = (style if ':' in style else f'minecraft:{style}', color), d[j:].hex()
        elif who in self.dots: self.dots[who] = self.dots[who][0], d[j:].hex()
        return []

    def norm(self, name, d):
        said = self.hears(name, d)
        for one in said if isinstance(said, list) else [said]:
            if COME.match(one): continue
            # (What the commands themselves make has any name.)
            one = re.sub(r'(?!00000000-0000-00)[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[0-9a-f]{4}-[0-9a-f]{12}', 'a uuid', one)
            one = re.sub(r'"uuid": \{"extra": \[[^]]*\][^}]*\}', '"uuid": "a uuid"', one)
            # (Mobs make themselves heard by chance.)
            if name == 'sound' and re.search(r'\.(ambient|pant|growl|whine) source [56] ', one): continue
            self.notes.append((*self.at, name, one))
        return []

    def hears(self, name, d):
        if name in ('system_chat', 'set_action_bar_text') and MARK.encode() in d:
            self.place()
            self.marks += 1
            return []
        if name == 'set_health': self.died = struct.unpack_from('>f', d)[0] <= 0
        if name == 'set_time':
            # (The first is the age of the world, told once a second. Vanilla repeats a clock that `/time set` left as it was.)
            n, j = rvi(d, 8)
            out = []
            for _ in range(n):
                clock, i = rvi(d, j)
                j = i
                while d[j] & 128: j += 1
                j += 9
                if self.clocks.get(clock) != d[i:j]:
                    self.clocks[clock] = d[i:j]
                    out.append(f'{clock} {d[i:j].hex()}')
            return out
        # (Lava in the Nether flows once its chunks are there.)
        if self.name == 'Cid' and name in ('block_update', 'section_blocks_update'): return []
        if name == 'sound':
            one = re.sub(r'(pig|cow)_[a-z]+\.', r'\1.', super().norm(name, d))
            # (Mobs make noise when they like, and those that were put into blocks suffocate.)
            return [] if re.match(r'entity\.(pig|cow)\.(ambient|step|hurt)', one) and not self.hurting else one
        if name == 'damage_event':
            one = super().norm(name, d)
            return [] if re.match('(pig|cow) kind 22', one) and not self.hurting else one
        if name == 'disguised_chat':
            # (What is said; which kind of chat; who says it, and to whom.)
            t, j = java_diff.text(d)
            kind, j = rvi(d, j)
            name, j = java_diff.text(d, j)
            return f'{t} kind {kind} by {name} to {java_diff.text(d, j + 1)[0] if d[j] else None}'
        # (Flint leaves out namespaces, and the icons of what moves or goes, which clients don't read.)
        if name == 'waypoint': return self.waypoint(d)
        # (Vanilla tells of a new team and then of its name.)
        # (New recipes come in one packet or in several.)
        if name == 'recipe_book_add':
            n, j = rvi(d, 0)
            self.book += d[j:-1]
            return []
        if name == 'set_player_team':
            i, j = rvi(d, 0)
            team, how = d[j:j + i].decode(), d[j + i]
            if how in (3, 4):
                # (Who joins the team it is on leaves it first on vanilla. Flint says nothing.)
                n, j = rvi(d, j + i + 1)
                for _ in range(n):
                    i, j = rvi(d, j)
                    who, j = d[j:j + i].decode(), j + i
                    if how == 3: self.on[who] = team
                    elif self.on.get(who) == team: del self.on[who]
                return []
            if how in (0, 2):
                j, texts = j + i + 1, []
                for _ in range(3):
                    t, j = java_diff.text(d, j)
                    texts.append(str(t))
                rest = d[j:].hex()
                self.teams[team] = f"{texts} {rest[:-2] if how == 0 and rest.endswith('00') else rest}"
                return []
            self.teams.pop(team, None)
            self.on = {who: t for who, t in self.on.items() if t != team}
        if name == 'container_set_slot' and d[0] == 0 and d[2:] == bytes(3): return []  # (Nothing comes of what they craft.)
        if name == 'block_entity_data':
            # (What clients take for granted Flint leaves out.)
            head, _, data = super().norm(name, d).partition('{')
            data = json.loads('{' + data) if data else {}
            for k in ('front_text', 'back_text'):
                if (side := data.get(k)) and side.get('color') == 'black' and not side.get('has_glowing_text') and not any(side.get('messages', ())): del data[k]
            data = {k: v for k, v in data.items() if v}
            # (Vanilla tells it again with any change of the block.)
            one = f'{head}{json.dumps(data, sort_keys=True)}'
            if not data or self.held.get(('block', head)) == one: return []
            self.held['block', head] = one
            return one
        if name == 'update_advancements': return f'{len(d)} bytes'  # (With the time of day in it.)
        if name == 'game_event' and d[0] in (1, 2): return []  # (Rain sets in by and by.)
        if name == 'respawn':
            for k in [k for k in self.held if k[-1].startswith('me ')]: del self.held[k]
        if name == 'respawn' and self.level != (level := rvi(d, 0)[0]):
            self.level = level
            for known in (self.stands, self.was, self.held, self.dots): known.clear()
        if name in ('block_update', 'section_blocks_update'):
            said = super().norm(name, d)
            for one in said if isinstance(said, list) else [said]:
                # (Vanilla tells of a block again when what belongs to it was changed.)
                where, _, state = one.rpartition(' ')
                if self.blocks.get(where) != state: self.notes.append((*self.at, 'block', one))
                self.blocks[where] = state
            return []
        if name == 'test_instance_block_status':
            # (What is said; which kind of chat; who says it, and to whom.)
            t, j = java_diff.text(d)
            kind, j = rvi(d, j)
            name, j = java_diff.text(d, j)
            return f'{t} kind {kind} by {name} to {java_diff.text(d, j + 1)[0] if d[j] else None}'
        if name == 'add_entity':
            i, j = rvi(d, 0)
            kind, k = rvi(d, j + 16)
            x, y, z = struct.unpack_from('>ddd', d, k)
            m = k + 24
            m = m + 1 if not d[m] else rvi(d, m + 6)[1] if d[m] & 4 else m + 6
            self.stands[i] = cw.Stands((x, y, z), (d[m + 1], d[m]), None if self.one_of('entity_type', kind) == 'minecraft:player' else d[m + 2])
            self.was.pop(i, None)
            for k in [k for k in self.held if k[0] == i]: del self.held[k]
            return super().norm(name, d) + f' data {d[m + 3:].hex()}'
        if name == 'remove_entities':
            said = super().norm(name, d)
            n, j = rvi(d, 0)
            for _ in range(n):
                e, j = rvi(d, j)
                self.stands.pop(e, None)
            return said
        if name in MOVES:
            e, j = rvi(d, 0)
            s = self.stands.get(e)
            if not s: return []
            if name == 'move_entity_rot': s.turned = d[j + 1], d[j + 2]
            elif name == 'rotate_head': s.head = d[j]
            elif name == 'teleport_entity': s.at = cw.Stands.units(struct.unpack_from('>ddd', d, j))
            else: s.go(name, d[j:], 3)
            return []
        if name == 'set_entity_motion': return []
        if name in ('set_entity_data', 'update_attributes'):
            # (Values that are what they were are no news.)
            e, _ = rvi(d, 0)
            out = []
            for one in super().norm(name, d):
                what, _, value = one.partition('=')
                if what.endswith('luck') and value == '0': continue  # (What it is anyway.)
                # (Each server repeats some of what clients start with when they first see somebody.)
                if (e, name, what) not in self.held and not self.hurting and (name == 'update_attributes' and not value.endswith(']') or one in ('me 9=20', 'me 16=127')):
                    self.held[e, name, what] = value
                    continue
                # (Vanilla tells of a mob's speed in its first tick, and which voice it has is chance.)
                if re.fullmatch('(cow|pig) 9', what) and not self.hurting: continue
                if re.fullmatch(r'(cow|pig) (.*movement_speed|19|2\d)', what) and (e, name, what) not in self.held and not value.endswith(']'):
                    self.held[e, name, what] = value
                    continue
                if self.held.get((e, name, what), '0' if name == 'set_entity_data' else None) != value:
                    self.held[e, name, what] = value
                    out.append(one)
            return out
        return super().norm(name, d)


class Side(cz.Side):
    marker = f'tellraw @a "{MARK}"'

    def __init__(self, kind, folder, where):
        shutil.rmtree(folder, ignore_errors=True)
        os.makedirs(f'{folder}/world')
        cz.write_pack(f'{folder}/world')
        for p in filter(None, os.environ.get('PACKS', '').split(',')): shutil.copytree(p, f'{folder}/world/datapacks/{os.path.basename(p)}')
        self.server = s = ws.Server(kind, folder, where, 'flat', 'false')
        self.name, self.bots, self.batch, self.answers = kind, [], 0, []
        self.rcon = s
        s.cmd('tick unfreeze')
        s.cmd(f'tick rate {RATE}')
        for c in ('spawn_mobs false', 'random_tick_speed 0', 'advance_time false', 'block_drops false', 'mob_drops false', 'entity_drops false'): s.cmd(f'gamerule {c}')
        s.cmd('execute in the_nether run forceload add 0 0')
        s.cmd('execute in the_nether run fill 2 99 2 8 103 8 barrier')
        s.cmd('execute in the_nether run fill 3 100 3 7 102 7 air')
        self.over = False
        for name in ('Ann', 'Bob', 'Cid'):
            with ws.JOIN:
                javabot.HOST, javabot.PORT = '127.0.0.1', ws.PORTS[kind][0]
                bot = Ear(name)
            bot.sock.settimeout(0.01)
            while not bot.pos: bot.pump(0.05)
            self.bots.append(bot)
        self.thread = threading.Thread(target=self.listen, daemon=True)
        self.thread.start()
        time.sleep(1)

    def listen(self):
        while not self.over:
            for b in self.bots: b.pump(0.005)

    def begin(self):
        self.server.cmd('execute in the_nether run tp Cid 5.5 100 5.5 0 0')
        time.sleep(1.9)  # (100 ticks must be over before a level can be heard.)
        self.settle()
        self.said, self.n = [], 0
        for b in self.bots: b.at = (self.batch, 1)

    def settle(self):
        time.sleep(WAIT / RATE)
        want = self.bots[0].marks + 1
        # (Commands may set rules, or the crowd elsewhere: everybody hears a tellraw.)
        self.server.cmd(self.marker)
        for _ in range(100):
            if all(b.marks >= want for b in self.bots): break
            time.sleep(0.01)
        for b in self.bots: b.marks = want

    def say(self, c):
        self.n += 1
        for b in self.bots: b.at, b.turning, b.hurting = (self.batch, self.n), bool(TURNS.search(c)), bool(HURTS.search(c))
        out = self.cmd(c)
        if cz.DEADLY.search(c): time.sleep(0.4)  # (Who is back is shown the world again.)
        if steps := re.match(r'tick step (\d+)$', c): time.sleep(int(steps[1]) / RATE)
        self.settle()
        for b in self.bots: b.at = (-1, 0)
        return out


def commands(n):
    if own := os.environ.get('COMMANDS'): return open(own).read().splitlines()
    cz.LEFT_OUT.difference_update(('spectate',))
    m = cz.Maker(random.Random(SEED * 100000 + n), set(filter(None, os.environ.get('ONLY', '').split(','))))
    out = []
    while len(out) < LENGTH:
        c = m.command()
        if '\n' in c or len(c.encode()) > 1300 or c.split(' ')[0].lstrip('/') in cz.LEFT_OUT or re.search(r'random_tick_speed \d{3}|max_command_\w+ \d', c): continue
        # (Mobs that go their ways are chance.)
        c = re.sub(r'^(/?summon (?:minecraft:)?(?:pig|cow|zombie)(?: [-~^.\d]+){3})(?: \{(.*)\})?$', lambda m: f"{m[1]} {{NoAI:1b{',' + m[2] if m[2] else ''}}}", c)
        out.append(c)
    return out


def main(Side=Side, commands=commands, show=str):
    if os.environ.get('SHOW'):
        for i, c in enumerate(commands(int(os.environ['BATCH'])), 1): print(i, show(c))
        return
    cw.read_reports(sys.argv[6])
    Ear.names = cw.Watcher.names
    java_diff.SKIP.clear()
    java_diff.SKIP.update(SKIP)
    work, vanilla, flint = sys.argv[1:4]
    sides = {}

    def each(f):
        failed = []

        def one(k):
            try: f(k)
            except BaseException as e:  # noqa: BLE001
                failed.append(f'{k}: {e!r}')
        jobs = [threading.Thread(target=one, args=(k,)) for k in ('vanilla', 'twin', 'flint')]
        for j in jobs: j.start()
        for j in jobs: j.join()
        if failed: sys.exit('; '.join(failed))
    each(lambda k: sides.__setitem__(k, Side(k, f'{work}/{k}', flint if k == 'flint' else vanilla)))
    seen, said, dice, chance = collections.Counter(), 0, 0, collections.Counter()
    only = os.environ.get('BATCH')
    for n in map(int, only.split(',')) if only else range(BATCHES):
        lines = commands(n)

        def play(k):
            sides[k].batch = n
            for b in sides[k].bots: b.at = (-1, 0)
            sides[k].run(lines)
            for b in sides[k].bots: b.at = (-1, 0)
        each(play)
        told = {k: collections.defaultdict(set) for k in sides}
        for k, s in sides.items() if NEAR else ():
            for b in s.bots:
                for x in list(b.notes):
                    if x[0] == n: told[k][x[1]].add((b.name, *x[2:]))
            for j, y in s.answers: told[k][j].add(('rcon', 'answer', y))
        for i, line in enumerate(lines, 1):
            heard = {k: collections.Counter({(b.name, *x[2:]) for b in s.bots for x in list(b.notes) if x[:2] == (n, i)} | {('rcon', 'answer', y) for j, y in s.answers if j == i}) for k, s in sides.items()}
            a, t, f = heard['vanilla'], heard['twin'], heard['flint']
            said += sum(a.values())
            if tell := os.environ.get('TELL'):  # (All that was said with a word in it.)
                for k, c in heard.items():
                    for x in sorted(c):
                        if re.search(tell, ' '.join(x)): print(f'    {i} {k:7} {" ".join(x)[:int(os.environ.get("WIDE", 150))]}')
            if a != t:
                dice += 1
                chance.update({(x[0], x[1]) for x in (a - t) + (t - a)})
                if os.environ.get('DICE'): print(f'... batch {n} command {i}: {show(line)[:120]}', *[f'\n    {w} {x[0]} {x[1]} {x[2][:150]}' for w, c in (('one', a - t), ('two', t - a)) for x in sorted(c)][:6])
                # (What only one of them says is chance, what neither says is not.)
                lines_ = [(x, 'only flint  ') for x in f if x not in a and x not in t] if os.environ.get('DICE') else []
            else:
                lines_ = [(x, 'only vanilla') for x in a if x not in f] + [(x, 'only flint  ') for x in f if x not in a]
            if NEAR:
                around = {k: {y for m in (i - 1, i, i + 1) for y in by.get(m, ())} for k, by in told.items()}
                lines_ = [(x, 'only vanilla') for x in a if x in around['twin'] and x not in around['flint']] + [(x, 'only flint  ') for x in f if x not in around['vanilla'] and x not in around['twin']]
            # (The parts of an item and what stands in a text come in any order.)
            same = lambda x: (*x[:2], *(w if len(w) < 12 else ''.join(sorted(re.findall('..', w))) for w in x[2].split(' ')))
            twice = collections.Counter(same(x) for x, s in lines_ if s.startswith('only v')) & collections.Counter(same(x) for x, s in lines_ if s.startswith('only f'))
            lines_ = [x for x in lines_ if same(x[0]) not in twice]
            if skip := os.environ.get('SKIP'): lines_ = [x for x in lines_ if not re.search(skip, ' '.join(x[0]))]
            # (Who becomes a spectator is out of others' sight at once on Flint, on vanilla once somebody moves; invisible till then.)
            if line.startswith('gamemode spectator'): lines_ = [x for x in lines_ if not x[0][2].startswith('player') and not x[0][2] == 'player']
            if not lines_: continue
            key = (line.split(' ')[0], tuple(sorted({(x[1], s) for x, s in lines_})))
            seen[key] += 1
            if seen[key] > int(os.environ.get('MANY', 3)): continue
            print(f'--- batch {n} command {i}: {show(line)[:300]}')
            for x, s in sorted(lines_)[:14]: print(f'  {s} {x[0]} {x[1]} {x[2][:200]}')
        for s in sides.values():
            s.answers.clear()
            for b in s.bots: b.notes.clear()
        sys.stdout.flush()
    for s in sides.values():
        s.over = True
        s.thread.join()
        s.server.stop()
    print('chance:', ', '.join(f'{who} {name} {n}' for (who, name), n in chance.most_common(12)))
    print(f'seed {SEED}: {BATCHES * LENGTH} commands, {said} things said, {sum(seen.values())} commands differ in {len(seen)} ways, dice in {dice}')


if __name__ == '__main__':
    main()
