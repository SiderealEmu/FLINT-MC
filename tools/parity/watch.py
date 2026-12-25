#!/usr/bin/env python3
"""Does a Java player who saw everything happen know the same world as one who joins afterwards?

  watch.py PORT:RCON PASSWORD REPORTS X Y Z COMMAND...

A player watches from X Y Z while the command runs (crowd.py, use_fuzz.py, block_fuzz.py ...); then a second one
joins at the same place, and what the two were told is compared: blocks, and every mob and thing with its data,
gear, attributes, effects, passengers and place. Works with Flint and with vanilla. Light is left out: clients
work it out themselves from the blocks. The Bedrock side of this is `bedrock_diff watch`.
"""
import collections
import json
import os

import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import chunk_compare
import item_wire
import javabot
from java_diff import Bot
from javabot import read_delta, read_path, rvi, unpos
from vanilla_run import Rcon

MOST = int(os.environ.get('MOST', 40))
# How many bytes the settings of a particle take, where that is always the same.
PARTICLES = {
    'entity_effect': 4, 'tinted_leaves': 4, 'flash': 4, 'dragon_breath': 4, 'effect': 8, 'instant_effect': 8, 'dust': 8, 'dust_color_transition': 12,
    'sculk_charge': 4, 'geyser': 4, 'geyser_plume': 4, 'geyser_base': 8, 'geyser_poof': 8,
}


class Watcher(Bot):
    def __init__(self, name):
        self.chunks, self.data, self.known, self.where, self.odd = {}, {}, {}, {}, collections.Counter()
        super().__init__(name)

    def ent(self, i):
        return f'{self.ents.get(i, "?")}#{i}'

    def learn(self, key, value):
        self.known[key] = value

    def stack_end(self, d, j): return item_wire.end(d, j, self.kinds['data_component_type'])

    def stack(self, d, j): return item_wire.parts(d, j, self.kinds['data_component_type'])

    def on_packet(self, pid, d):
        if self.state != 'play': return super().on_packet(pid, d)
        name = self.names.get(pid, '')
        try: self.take(name, d)
        except (IndexError, KeyError, struct.error, ValueError, AssertionError) as e: self.odd[f'{name}: {e!r}'] += 1
        if name not in ('level_chunk_with_light', 'add_entity', 'container_set_content', 'container_set_slot'): super().on_packet(pid, d)

    def take(self, name, d):
        if name == 'level_chunk_with_light':
            at, c = chunk_compare.parse(d)
            self.chunks[at] = [list(s[2]) for s in c['secs']]
        elif name == 'forget_level_chunk':
            z, x = struct.unpack_from('>ii', d)
            self.chunks.pop((x, z), None)
        elif name == 'block_update': self.block(unpos(struct.unpack_from('>q', d)[0]), rvi(d, 8)[0])
        elif name == 'section_blocks_update':
            for p, s in javabot.section_blocks(d): self.block(p, s)
        elif name == 'add_entity':
            self.norm(name, d)
            i, j = rvi(d, 0)
            _, j = rvi(d, j + 16)
            self.where[i] = list(struct.unpack_from('>ddd', d, j))
            self.learn((i, 'is'), self.ents[i])
        elif name == 'remove_entities':
            n, j = rvi(d, 0)
            for _ in range(n):
                i, j = rvi(d, j)
                self.where.pop(i, None)
                self.ents.pop(i, None)
                for k in [k for k in self.known if k[0] == i]: del self.known[k]
        elif name in ('move_entity_pos', 'move_entity_pos_rot'):
            i, j = rvi(d, 0)
            delta = read_delta(d, j)[0]
            if i in self.where: self.where[i] = [a + b for a, b in zip(self.where[i], delta)]
        elif name == 'entity_position_sync':
            i, j = rvi(d, 0)
            if i in self.where: self.where[i] = read_path(d, j)[0]
        elif name == 'teleport_entity':
            i, j = rvi(d, 0)
            if i in self.where: self.where[i] = list(struct.unpack_from('>ddd', d, j))
        elif name == 'set_entity_data': self.entity(d)
        elif name == 'set_equipment':
            i, j = rvi(d, 0)
            more = True
            while more:
                slot, more = d[j] & 127, d[j] & 128
                k = self.stack_end(d, j + 1)
                self.learn((i, f'gear {slot}'), self.stack(d, j + 1))
                j = k
        elif name == 'update_attributes':
            i, _ = rvi(d, 0)
            for x in self.norm(name, d):
                what, _, v = x.partition('=')
                self.learn((i, what.split(' ', 1)[1]), v)
        elif name == 'set_passengers':
            i, j = rvi(d, 0)
            n, j = rvi(d, j)
            who = []
            for _ in range(n):
                e, j = rvi(d, j)
                who.append(e)
            self.learn((i, 'passengers'), who)
        elif name == 'set_entity_link':
            a, b = struct.unpack_from('>ii', d)
            self.learn((a, 'leash'), b)
        elif name == 'update_mob_effect':
            i, j = rvi(d, 0)
            effect, j = rvi(d, j)
            self.learn((i, f'effect {effect}'), rvi(d, j)[0])
        elif name == 'remove_mob_effect':
            i, j = rvi(d, 0)
            self.known.pop((i, f'effect {rvi(d, j)[0]}'), None)

    def block(self, p, state):
        c = self.chunks.get((p[0] >> 4, p[2] >> 4))
        if c: c[(p[1] >> 4) + 4][(p[1] & 15) << 8 | (p[2] & 15) << 4 | p[0] & 15] = state

    def particle(self, d, j, kind):
        """The end of what a kind of particle has besides its name."""
        if kind in PARTICLES: return j + PARTICLES[kind]
        if kind in ('block', 'block_marker', 'falling_dust', 'dust_pillar', 'block_crumble', 'shriek'): return rvi(d, j)[1]
        if kind == 'item': return self.stack_end(d, j)
        if kind == 'trail': return rvi(d, j + 28)[1]
        assert kind != 'vibration', 'a vibration as the particle of an entity'
        return j

    def entity(self, d):
        i, j = rvi(d, 0)
        fixed = {0: 1, 3: 4, 8: 1, 9: 12, 10: 8, 39: 12, 40: 16}
        maybe = {11: 8, 13: 16}
        while d[j] != 255:
            key, (t, j) = d[j], rvi(d, j + 1)
            k = j
            if t in fixed: j += fixed[t]
            elif t in maybe: j += 1 + (maybe[t] if d[j] else 0)
            elif t == 4:
                n, j = rvi(d, j)
                j += n
            elif t in (5, 6):
                if t == 6: j += 1
                if t == 5 or d[j - 1]: j = chunk_compare.skip_nbt_payload(d, j + 1, d[j])
            elif t == 7: j = self.stack_end(d, j)
            elif t in (16, 17):
                n, j = rvi(d, j) if t == 17 else (1, j)
                for _ in range(n):
                    kind, j = rvi(d, j)
                    j = self.particle(d, j, self.one_of('particle_type', kind).split(':')[-1])
            elif t == 18:
                for _ in range(3): _, j = rvi(d, j)
            elif t in (33, 41): j = len(d) - 1
            else: _, j = rvi(d, j)
            self.learn((i, key), self.stack(d, k) if t == 7 else d[k:j].hex())


def differ(old, new):
    out = []
    for at in sorted(set(old.chunks) & set(new.chunks)):
        for s, (a, b) in enumerate(zip(old.chunks[at], new.chunks[at])):
            if a == b: continue
            for k in range(4096):
                if a[k] != b[k]: out.append(f'block {at[0] * 16 + (k & 15)} {s * 16 - 64 + (k >> 8)} {at[1] * 16 + (k >> 4 & 15)}: state {a[k]}, a newcomer sees {b[k]}')
    ride = {e for (i, what), v in new.known.items() if what == 'passengers' for e in v}
    rest = collections.defaultdict(set)
    for i in sorted(set(old.where) | set(new.where)):
        if i in (old.id, new.id): continue
        if i not in new.where or i not in old.where:
            out.append(f'{(old if i in old.where else new).ent(i)} at {(old.where.get(i) or new.where.get(i))}: only {"the watcher" if i in old.where else "a newcomer"} knows it')
            continue
        if i not in ride and any(abs(a - b) > 1.1 for a, b in zip(old.where[i], new.where[i])): out.append(f'{new.ent(i)} is at {old.where[i]}, a newcomer sees it at {new.where[i]}')
        for k in sorted((k for k in set(old.known) | set(new.known) if k[0] == i), key=str):
            a, b = old.known.get(k), new.known.get(k)
            if a == b: continue
            # What a newcomer is not told has the value every such thing starts with.
            if b is None: rest[old.ents[i], k[1]].add(str(a))
            elif a is None: rest[old.ents[i], k[1]].add('untold, a newcomer: ' + str(b))
            else: out.append(f'{new.ent(i)} {k[1]}: {str(a)[:120]}, a newcomer is told {str(b)[:120]}')
    for (kind, what), v in sorted(rest.items(), key=str):
        if len(v) > 1 or any(x.startswith('untold') for x in v): out.append(f'{kind} {what}: a newcomer is told nothing, the watcher {sorted(v)[:6]}'[:400])
    return out


def main():
    ports, password, reports, x, y, z, *command = sys.argv[1:]
    port, rcon = map(int, ports.split(':'))
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in json.load(open(f'{reports}/packets.json'))['play']['clientbound'].items()}
    javabot.HOST, javabot.PORT = '127.0.0.1', port
    c = Rcon(rcon, password).cmd

    def join(name):
        b = Watcher(name)
        b.pump(1.5)
        for line in (f'gamemode spectator {name}', f'tp {name} {x} {y} {z}'): c(line)
        many = -1
        while many != len(b.chunks):
            many = len(b.chunks)
            b.pump(1.5)
        return b
    old = join('Watcher')
    if command:
        run = subprocess.Popen(command)
        while run.poll() is None: old.pump(0.2)
    for line in ('tick rate 20', 'tick freeze'): c(line)
    old.pump(2)
    new = join('Fresh')
    old.pump(0.5)
    out = differ(old, new)
    c('tick unfreeze')
    for line in out[:MOST]: print(line)
    if len(out) > MOST: print('...')
    for b in (old, new):
        if b.odd: print(f'{b.name} could not read: {dict(b.odd)}')
    print(f'{len(new.chunks)} chunks, {len(new.where)} mobs and things: {len(out)} differ')
    sys.exit(bool(out))


if __name__ == '__main__':
    main()
