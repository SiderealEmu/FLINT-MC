#!/usr/bin/env python3
"""Plays the same scripted session on a vanilla server and on Flint with two Java clients each
and compares every packet the clients are sent, step by step.

  java_diff.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [part of a step's name, or
               a chapter: orders, mobs, player, clicks, items, fights, worlds ...]

Both servers: a fresh superflat world of one seed, offline mode, no whitelist, spawn protection off. REPORTS is
the folder with packets.json and registries.json of vanilla's data generator. The whole session
takes about four minutes (both servers are played at the same time); a pair of servers for some of
the chapters each makes it one.

Left out: what depends on the tick something is seen in (positions, time, keep-alives), chunks and
light (chunk_compare.py), the seeds and pitches of sounds, how often the same thing is said within
a step and what is said in one packet or in several. Entities are named by their kind.
JAVA_DIFF_EARS=1 compares the game events as well: every noise that sculk could hear.
"""
import json
import os
import re
import struct
import sys
import threading
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from javabot import pos_long, rvi, st, vi
from registry_diff import nbt
from vanilla_run import Rcon

SKIP = set('''set_time keep_alive move_entity_pos move_entity_pos_rot move_entity_rot rotate_head
entity_position_sync level_chunk_with_light light_update chunk_batch_start chunk_batch_finished
forget_level_chunk bundle_delimiter set_chunk_cache_center set_entity_motion chunks_biomes
move_minecart_along_track commands server_data'''.split())
# The entity id comes first (as a varint).
BY_ENTITY = set('''animate block_destruction damage_event hurt_animation set_entity_data update_attributes
set_equipment remove_mob_effect update_mob_effect set_passengers take_item_entity teleport_entity
swing_animation projectile_power set_camera player_combat_kill add_entity add_entity_motion
player_look_at'''.split())
JOINING = threading.Lock()
TEXT = set('set_action_bar_text set_title_text set_subtitle_text disconnect'.split())


def plain(v):
    """One spelling of the several a text component has."""
    if isinstance(v, list):
        if not v:
            return v
        head = plain(v[0])
        rest = [plain(x) for x in v[1:]]
        if not rest:
            return head
        head = {'text': head} if isinstance(head, str) else head if isinstance(head, dict) else {'text': str(head)}
        return {**head, 'extra': head.get('extra', []) + rest}
    if isinstance(v, dict):
        v = {k: [plain(y) for y in x] if k in ('with', 'extra') and isinstance(x, list) else plain(x) if isinstance(x, (dict, list)) else x for k, x in v.items()}
        if 'with' in v:
            v['with'] = [float(x) if isinstance(x, str) and re.fullmatch(r'-?\d{1,9}(\.\d+)?', x) else x for x in v['with']]
        return v['text'] if list(v) == ['text'] else v
    return v


def text(d, j=0):
    """A text component (network NBT) in one spelling, and where it ends."""
    v, k = nbt(d, j + 1, d[j])
    return json.dumps(plain(v), sort_keys=True, ensure_ascii=False), k


def profile(d, j):
    """Whose looks a mannequin has (`ResolvableProfile.STREAM_CODEC`), and where it ends."""
    def word(j):
        n, j = rvi(d, j)
        return d[j:j + n].decode(), j + n

    def maybe(j, read):
        return read(j + 1) if d[j] else (None, j + 1)

    def uuid(j):
        return d[j:j + 16].hex(), j + 16

    if d[j]:
        who, j = uuid(j + 1)
        name, j = word(j)
    else:
        name, j = maybe(j + 1, word)
        who, j = maybe(j, uuid)
    n, j = rvi(d, j)
    out = [name, who]
    for _ in range(n):
        key, j = word(j)
        value, j = word(j)
        signed, j = maybe(j, word)
        out += [key, value, signed]
    # (A texture, a cape, wings and a model of its own.)
    for _ in range(3):
        v, j = maybe(j, word)
        out.append(v)
    slim, j = maybe(j, lambda j: (d[j], j + 1))
    return out + [slim], j


# What only the last word counts of within a step, and up to where a line says what it is about.
LAST = {
    'block_update': r'\([^)]*\)', 'set_health': '', 'set_experience': '', 'set_entity_data': r'\S+ [^=:]*',
    'update_attributes': r'\S+ [^=]*', 'set_equipment': r'\S+ slot \d+', 'block_entity_data': r'\([^)]*\)',
    'player_abilities': '', 'container_set_slot': None,
}


def heard(log, step):
    """The set of things said in a step, in one spelling."""
    out, last = set(), {}
    for t, n, x in log:
        if t != step:
            continue
        n = n.replace('section_blocks_update', 'block_update')
        if n in LAST:
            # (Window "own" or "open", then the slot.)
            key = ' '.join(x.split()[:2]) + x.split()[2][:4] if LAST[n] is None else re.match(LAST[n], x).group(0) if re.match(LAST[n], x) else x
            last[n, key] = x
        else:
            out.add((n, x))
    return out | {(n, x) for (n, _), x in last.items()}


def rvl(d, j):
    v = s = 0
    while True:
        c = d[j]
        j += 1
        v |= (c & 0x7f) << s
        s += 7
        if not c & 0x80:
            return v, j


class Bot(javabot.Client):
    names, reg, kinds, names_of = {}, {}, {}, {}

    def __init__(self, name):
        self.log, self.step, self.ents, self.asked_in = [], 'join', {}, False
        super().__init__(name, '/tmp/java_diff')

    def pump(self, secs):
        import socket
        import time
        end = time.time() + secs
        while time.time() < end:
            try:
                d = self.sock.recv(1 << 16)
                if not d:
                    raise EOFError(self.name + ' was thrown out')
                self.buf += d
            except socket.timeout:
                pass
            for pid, data in self.frames():
                if self.state == 'play':
                    name = self.names.get(pid, str(pid))
                    if name not in SKIP:
                        try:
                            said = self.norm(name, data)
                            for x in said if isinstance(said, list) else [said]:
                                self.log.append((self.step, name, x))
                        except Exception as e:
                            self.log.append((self.step, name, f'?{type(e).__name__} {data[:60].hex()}'))
                try:
                    if self.state == 'login' and pid == 2:
                        self.asked_in = True
                    elif self.state == 'config' and self.asked_in:
                        # What every client says of itself: language, view, chat, the skin's layers, hand.
                        self.asked_in = False
                        self.send(0, st('en_us') + b'\x04' + vi(0) + b'\1\x7f' + vi(1) + b'\0\1' + vi(0))
                    self.on_packet(pid, data)
                except (IndexError, struct.error):
                    if self.state != 'play':
                        raise

    # ------------------------------------------------------------------ making packets alike
    def ent(self, i):
        if i == self.id:
            return 'me'
        return self.ents.get(i, '?' if i > 0 else str(i))

    def one_of(self, registry, i):
        return self.kinds.get(registry, {}).get(i, f'#{i}')

    def sound(self, d):
        h, j = rvi(d, 0)
        if h == 0:
            n, j = rvi(d, j)
            name = d[j:j + n].decode()
            j += n + (5 if d[j + n] else 1)
        else:
            name = self.one_of('sound_event', h - 1)
        return name.removeprefix('minecraft:'), j

    def norm(self, name, d):
        if name in TEXT:
            return text(d)[0]
        if name == 'system_chat':
            t, j = text(d)
            return f'{t} {d[j:].hex()}'
        if name == 'player_combat_kill':
            e, j = rvi(d, 0)
            return f'{self.ent(e)} {text(d, j)[0]}'
        if name == 'player_chat':
            # (The names' fields come in any order.)
            return f'{len(d)} bytes, sum {sum(d[17:])}'
        if name == 'tab_list':
            t, j = text(d)
            return f'{t} {text(d, j)[0]}'
        if name == 'login':
            return d[4:].hex()
        if name == 'sound':
            s, j = self.sound(d)
            src, j = rvi(d, j)
            x, y, z, vol, _ = struct.unpack_from('>iiiff', d, j)
            return f'{s} source {src} at {x / 8} {y / 8} {z / 8} volume {vol:.3f}'
        if name == 'sound_entity':
            s, j = self.sound(d)
            src, j = rvi(d, j)
            e, j = rvi(d, j)
            return f'{s} source {src} from {self.ent(e)} volume {struct.unpack_from(">f", d, j)[0]:.3f}'
        if name == 'debug/event':
            # (Of what an entity does only the kind: it can stand a little elsewhere.)
            e, j = rvi(d, 1)
            at = struct.unpack_from('>ddd', d, j)
            return self.one_of('game_event', e).removeprefix('minecraft:') + (f' at {at}' if all(c % 1 == 0.5 for c in at) else '')
        if name == 'add_entity':
            i, j = rvi(d, 0)
            kind, k = rvi(d, j + 16)
            kind = self.one_of('entity_type', kind).removeprefix('minecraft:')
            self.ents[i] = kind
            x, y, z = struct.unpack_from('>ddd', d, k)
            return f'{self.ents[i]} at {x:.1f} {y:.1f} {z:.1f}'
        if name == 'remove_entities':
            n, j = rvi(d, 0)
            out = []
            for _ in range(n):
                e, j = rvi(d, j)
                out.append(self.ent(e))
            return out
        if name == 'entity_event':
            return f'{self.ent(struct.unpack_from(">i", d)[0])} {d[4]}'
        if name == 'set_entity_link':
            a, b = struct.unpack_from('>ii', d)
            return f'{self.ent(a)} {self.ent(b)}'
        if name == 'set_passengers':
            v, j = rvi(d, 0)
            n, j = rvi(d, j)
            out = []
            for _ in range(n):
                e, j = rvi(d, j)
                out.append(self.ent(e))
            return f'{self.ent(v)}: {" ".join(out)}'
        if name == 'take_item_entity':
            a, j = rvi(d, 0)
            b, j = rvi(d, j)
            return f'{self.ent(a)} by {self.ent(b)} x{rvi(d, j)[0]}'
        if name == 'damage_event':
            e, j = rvi(d, 0)
            kind, j = rvi(d, j)
            a, j = rvi(d, j)
            b, j = rvi(d, j)
            return f'{self.ent(e)} kind {kind} cause {self.ent(a - 1) if a else "-"} direct {self.ent(b - 1) if b else "-"} {d[j:].hex()}'
        if name == 'set_entity_data':
            return self.entity_data(d)
        if name == 'update_attributes':
            e, j = rvi(d, 0)
            n, j = rvi(d, j)
            out = []
            for _ in range(n):
                a, j = rvi(d, j)
                base = struct.unpack_from('>d', d, j)[0]
                m, j = rvi(d, j + 8)
                mods = []
                for _ in range(m):
                    ln, j = rvi(d, j)
                    who = d[j:j + ln].decode()
                    j += ln
                    mods.append(f'{who}={struct.unpack_from(">d", d, j)[0]:.5g}/{d[j + 8]}')
                    j += 9
                out.append(f'{self.ent(e)} {self.one_of("attribute", a)}={base:.5g}{sorted(mods) if mods else ""}')
            return out
        if name in ('container_set_content', 'container_set_slot'):
            w, j = rvi(d, 0)
            _, j = rvi(d, j)
            return f'window {"own" if w == 0 else "open"} {d[j:].hex()}'
        if name in ('container_set_data', 'container_close', 'merchant_offers', 'open_screen', 'mount_screen_open', 'place_ghost_recipe'):
            _, j = rvi(d, 0)
            if name == 'open_screen':
                k, j = rvi(d, j)
                return f'{f"{rvi(d, 0)[0]}: " if os.environ.get("IDS") else ""}{self.one_of("menu", k)} {text(d, j)[0]}'
            if name == 'mount_screen_open':
                columns, j = rvi(d, j)
                return f'{columns} columns, {self.ent(int.from_bytes(d[j:j + 4], "big"))}'
            return d[j:].hex()
        if name == 'boss_event':
            if d[16] in (0, 3):  # (A new one, or its name.)
                name, j = text(d, 17)
                return f'bar {d[16]} {name} {d[j:].hex()}'
            return 'bar ' + d[16:].hex()
        if name in ('set_score', 'set_objective'):
            # (A holder's or an objective's name may be a text: its keys come in any order.)
            names, j = [], 0
            for _ in range(2 if name == 'set_score' else 1):
                n, j = rvi(d, j)
                names.append(d[j:j + n].decode())
                j += n
            v, j = rvi(d, j)
            shown = ''
            if d[j] if name == 'set_score' else v != 1:
                shown, j = text(d, j + (name == 'set_score'))
            return f'{" ".join(names)} {v} {shown} {d[j:].hex()}'
        if name == 'level_event':
            e, p, x = struct.unpack_from('>iqi', d)
            return f'{e} at {javabot.unpos(p)} data {x} {d[16]}'
        if name in ('block_update', 'block_event', 'block_entity_data', 'open_sign_editor'):
            p = javabot.unpos(struct.unpack_from('>q', d)[0])
            if name == 'block_entity_data':
                k, j = rvi(d, 8)
                return f'{p} {self.one_of("block_entity_type", k)} {json.dumps(nbt(d, j + 1, d[j])[0], sort_keys=True) if d[j] else "-"}'
            return f'{p} {rvi(d, 8)[0] if name == "block_update" else d[8:].hex()}'
        if name == 'set_equipment':
            e, j = rvi(d, 0)
            out = []
            more = True
            while more:
                slot, j, more = d[j] & 127, j + 1, d[j] & 128
                k = self.stack_end(d, j)
                out.append(f'{self.ent(e)} slot {slot}: {d[j:k].hex()}')
                j = k
            return out
        if name == 'player_info_update':
            return self.player_info(d)
        if name == 'recipe_book_add':
            return d[rvi(d, 0)[1]:-1].hex()
        if name == 'section_blocks_update':
            at = struct.unpack_from('>q', d)[0]
            n, j = rvi(d, 8)
            sx, sz, sy = at >> 42, (at >> 20) & 0x3fffff, at & 0xfffff
            sz, sy = sz - (1 << 22 if sz >> 21 else 0), sy - (1 << 20 if sy >> 19 else 0)
            out = []
            for _ in range(n):
                v, j = rvl(d, j)
                out.append(f'{(sx * 16 + (v >> 8 & 15), sy * 16 + (v & 15), sz * 16 + (v >> 4 & 15))} {v >> 12}')
            return out
        if name in ('update_recipes', 'update_advancements'):
            # (In another order, and with the time of day in it.)
            plain = re.sub(rb'(?<=\x01)\0\0\x01[\x98-\xaf].{4}', b'', d, flags=re.S)
            return f'{len(plain)} bytes, sum {sum(plain)}'
        if name == 'player_position':
            return d[rvi(d, 0)[1]:].hex()
        if name == 'game_event' and d[0] in (7, 8):
            return []
        if name == 'block_changed_ack':
            return 'ack'
        if name in BY_ENTITY:
            e, j = rvi(d, 0)
            return f'{self.ent(e)} {d[j:].hex()}'
        return d.hex()

    def stack_end(self, d, j):
        """Where an item stack ends (only for stacks without components; else the packet's end)."""
        n, j = rvi(d, j)
        if n == 0:
            return j
        _, j = rvi(d, j)
        a, j = rvi(d, j)
        b, j = rvi(d, j)
        return j if a == b == 0 else len(d)

    def player_info(self, d):
        what, (n, j) = d[0], rvi(d, 1)
        out = []
        for _ in range(n):
            who = self.names_of.get(d[j:j + 16], 'somebody')
            j += 16
            if what & 1:
                k, j = rvi(d, j)
                who = self.names_of[d[j - (1 if k < 128 else 2) - 16:j - (1 if k < 128 else 2)]] = d[j:j + k].decode()
                j += k
                k, j = rvi(d, j)
                out.append(f'{who} joins, {k} properties')
                if k:
                    return out
            if what & 2:
                out.append(f'{who} chat session {d[j]}')
                j += 1
                if d[j - 1]:
                    return out
            for bit, label in ((4, 'game mode'), (8, 'listed'), (16, None)):
                if what & bit:
                    v, j = rvi(d, j)
                    if label:
                        out.append(f'{who} {label} {v}')
            if what & 32:
                j += 1
                if d[j - 1]:
                    t, j = text(d, j)
                    out.append(f'{who} is shown as {t}')
            if what & 64:
                v, j = rvi(d, j)
                out.append(f'{who} order {v}')
            if what & 128:
                out.append(f'{who} hat {d[j]}')
                j += 1
        return out

    def entity_data(self, d):
        e, j = rvi(d, 0)
        out = []
        while d[j] != 255:
            key = d[j]
            t, j = rvi(d, j + 1)
            if t in (0, 8):
                v, j = d[j], j + 1
            elif t in (1, 2) or t in (12, 14, 15, 19, 20) or 21 <= t <= 32 or 34 <= t <= 38:
                v, j = rvi(d, j)
            elif t == 3:
                v, j = f'{struct.unpack_from(">f", d, j)[0]:.4g}', j + 4
            elif t in (11, 13):
                n = 1 + d[j] * (8 if t == 11 else 16)
                v, j = d[j + 1:j + n].hex(), j + n
            elif t == 18:
                # (A villager's kind, profession and level.)
                v = []
                for _ in range(3):
                    n, j = rvi(d, j)
                    v.append(n)
            elif t in (5, 6):
                j += t == 6
                v, j = text(d, j) if t == 5 or d[j - 1] else (None, j)
            elif t == 17:
                # (What effects look like, in any order; the plain one has a colour.)
                n, j = rvi(d, j)
                dots = []
                for _ in range(n):
                    p, i = rvi(d, j)
                    i += 4 if p == 28 else 0
                    dots.append(d[j:i].hex())
                    j = i
                out.append(f'{self.ent(e)} {key}:t{t}={n} {" ".join(sorted(dots))}')
                continue
            elif t == 41:
                v, j = profile(d, j)
            elif t in SIZES:
                out.append(f'{self.ent(e)} {key}:t{t}={d[j:j + SIZES[t]].hex()}')
                j += SIZES[t]
                continue
            else:
                out.append(f'{self.ent(e)} {key}:t{t}={d[j:-1].hex()}')
                break
            out.append(f'{self.ent(e)} {key}={v}')
        return out


# Kinds of entity data that are always as long: rotations, a place, a vector, a quaternion.
SIZES = {9: 12, 10: 8, 39: 12, 40: 16}


class Session:
    """One server with its two players: `a` acts, `b` stands by."""

    def __init__(self, ports, password):
        self.port, rcon = map(int, ports.split(':'))
        self.rc = Rcon(rcon, password)
        self.said = {}
        self.a = self.b = None
        self.error = None

    def join(self, name):
        with JOINING:
            javabot.PORT = self.port
            c = Bot(name)
        for _ in range(100):
            c.pump(0.05)
            if c.pos and c.id:
                break
        c.send(44)
        c.pump(0.5)
        return c

    def cmd(self, *lines):
        for line in lines:
            self.said.setdefault(self.a.step if self.a else 'join', []).append((line, self.rc.cmd(line)))

    def wait(self, secs):
        """Both clients read for a while."""
        for _ in range(max(1, round(secs / 0.1))):
            self.a.pump(0.05)
            self.b.pump(0.05)

    def give(self, item, slot=0, count=1, hand=True):
        """Put an item into the actor's hotbar."""
        self.cmd(f'item replace entity Actor hotbar.{slot} with {item} {count}')
        if hand:
            self.a.send(54, struct.pack('>h', slot))
        self.wait(0.15)

    def use_on(self, x, y, z, face=1):
        self.a.use_on(x, y, z, face)

    def use_mob(self, eid, sneaking=False):
        self.a.send(26, vi(eid) + vi(0) + b'\0' + bytes([sneaking]))

    def nearest(self, kind):
        """The newest entity of a kind the actor knows."""
        ids = [i for i, n in self.a.ents.items() if n == kind]
        return ids[-1] if ids else 0


STEPS = []
CHAPTER = ['join']


def step(name, wait=0.6):
    def add(f):
        STEPS.append((name, f, wait, CHAPTER[0]))
        return f
    return add


def commands(name, *lines, wait=0.6):
    STEPS.append((name, lambda s: s.cmd(*lines), wait, CHAPTER[0]))


import java_diff_steps  # noqa: E402  (fills STEPS)

java_diff_steps.fill(step, commands, lambda name: CHAPTER.__setitem__(0, name))


# Compares the game events too (what sculk hears). They are told to operators who ask for them,
# where something listens: shriekers in the ground, which never stir.
EARS = bool(os.environ.get('JAVA_DIFF_EARS'))


def play(s, wanted):
    try:
        s.cmd('gamerule advance_time false', 'gamerule advance_weather false', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0',
              'gamerule respawn_radius 0', 'gamerule natural_health_regeneration false', 'time set 1000', 'setworldspawn 0 -60 0')
        for name, f, wait, chapter in STEPS:
            if wanted and chapter != 'join' and chapter not in wanted and not any(w in name for w in wanted):
                continue
            for c in (s.a, s.b):
                if c:
                    c.step = name
            if EARS and s.a:
                s.a.send(23, vi(1) + vi(15))
            f(s)
            if EARS and name == 'ready':
                s.cmd('op Actor', *(f'fill {x} -63 -38 {x} -63 40 sculk_shrieker' for x in range(-38, 41, 6)))
            if s.b:
                s.wait(wait)
    except Exception:
        s.error = traceback.format_exc()


# How an armor stand holds its limbs, what a pig is, and which way a painting looks to begin with.
KNOWN = re.compile(r'armor_stand (18=c120000000000000c1200000|19=c17000000000000041200000|20=bf80000000000000bf800000|21=3f800000000000003f800000)|pig (19|20)=1|cow 18=1|painting 8=3')


def harmless(name, x):
    """What Flint says and vanilla does not, because the client knows it."""
    return (name == 'update_attributes' and not x.endswith(']') or name == 'set_equipment' and x.endswith(': 00')
            or name == 'block_entity_data' and x.endswith(' {}') or name == 'set_entity_data' and x.endswith(' 1=300')
            or name == 'container_set_slot' and re.fullmatch(r'window own 000[0-4]00', x) is not None
            or name == 'set_entity_data' and KNOWN.fullmatch(x) is not None)


def main():
    vanilla, flint, password, reports, *wanted = sys.argv[1:]
    packets = json.load(open(f'{reports}/packets.json'))
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for r, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    javabot.HOST = '127.0.0.1'
    javabot.ITEM.update({n: i for i, n in Bot.kinds['item'].items()})
    ss = [Session(vanilla, password), Session(flint, password)]
    ts = [threading.Thread(target=play, args=(s, wanted)) for s in ss]
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    for s, n in zip(ss, ('vanilla', 'flint')):
        if s.error:
            print(f'{n} stopped at {s.a.step if s.a else "?"}:\n{s.error}')
    if os.environ.get('JAVA_DIFF_LOGS'):
        # Everything said, in order, to look closer.
        for s, n in zip(ss, ('vanilla', 'flint')):
            for who in 'ab':
                with open(f'{os.environ["JAVA_DIFF_LOGS"]}_{n}_{who}.txt', 'w') as f:
                    f.writelines(f'{t} | {k} | {x}\n' for t, k, x in (getattr(s, who).log if getattr(s, who) else []))
    differ = same = 0
    for name, *_ in STEPS:
        lines = []
        for (c, x), (_, y) in zip(ss[0].said.get(name, []), ss[1].said.get(name, [])):
            if x != y:
                lines.append(f'  /{c}\n     vanilla: {x[:200]}\n     flint:   {y[:200]}')
        for who in 'ab':
            v, f = (heard(getattr(s, who).log, name) if getattr(s, who) else set() for s in ss)
            for g in (v, f):
                # Recipes come in packets of any size.
                recipes = sorted(x for n, x in g if n == 'recipe_book_add')
                g -= {('recipe_book_add', x) for x in recipes}
                if recipes:
                    g.add(('recipe_book_add', f'{sum(map(len, recipes)) // 2} bytes, sum {sum(sum(bytes.fromhex(x)) for x in recipes)}'))
            same += len(v & f)
            for n, x in sorted(v ^ f):
                if (n, x) in f and harmless(n, x):
                    continue
                side = 'vanilla' if (n, x) in v else 'flint  '
                lines.append(f'  {"actor  " if who == "a" else "watcher"} only {side} {n} {x[:260]}')
        if lines:
            differ += len(lines)
            print(f'== {name}')
            print('\n'.join(lines))
    print(f'{same} things the same, {differ} differences')


if __name__ == '__main__':
    main()
