#!/usr/bin/env python3
"""How connections end: what a client is told when it has to go, or when it does something no game does.

  farewell.py WORK_DIR VANILLA_DIR FLINT_BINARY REPORTS

Vanilla and Flint each run a flat world. Clients log in twice, hit things nobody can hit, say what has no sense in each
state of a connection, dawdle, ask for the server list oddly, and stay until the server stops. Compared is all they
are told that ends the connection, what somebody who stays hears of it, and that the connection does end. Half a minute.
"""
import io
import json
import os
import re
import shutil
import socket
import struct
import sys
import threading
import time

import world_swap as ws
from javabot import PROTO, Client, rvi, st, vi

ws.PORTS.update({'vanilla': (29480, 29481), 'flint': (29482, 29483)})
IDS = {}


def text(d):
    """A text as the game shows it, with what is put into it."""
    if isinstance(d, str): return d
    if isinstance(d, list): return ''.join(map(text, d))
    if 'translate' in d: return '<' + ', '.join([d['translate'], *map(text, d.get('with', []))]) + '>' + ''.join(map(text, d.get('extra', [])))
    return str(d.get('text', d.get('', ''))) + ''.join(map(text, d.get('extra', [])))


class Guest(Client):
    """One connection: what ends it is noted down."""

    def __init__(self, port, name, intent=2, proto=PROTO, greet=True, waits=False):
        self.told, self.name, self.state, self.port = [], name, 'login' if intent != 1 else 'status', port
        self.sock = socket.create_connection(('127.0.0.1', port))
        self.sock.settimeout(0.05)
        self.buf, self.comp, self.id, self.pos, self.rot, self.events, self.sounds, self.over, self.waits = b'', -1, None, None, [0.0, 0.0], [], [], False, waits
        self.slots, self.comps, self.data = {}, {}, {}
        self.send(0, vi(proto) + st('127.0.0.1') + struct.pack('>H', port) + vi(intent))
        if greet and intent != 1: self.send(0, st(name) + bytes(16))

    def say(self, what, data=b''): self.send(IDS[{'config': 'configuration'}.get(self.state, self.state), 'serverbound'][what], data)

    def listen(self, secs, until=None):
        end = time.time() + secs
        while time.time() < end and not self.over and not (until and until()):
            try:
                got = self.sock.recv(1 << 16)
                if not got: raise ConnectionError
                self.buf += got
            except TimeoutError: continue
            except OSError:
                self.over = True
                self.told.append('closed')
                return self
            for pid, d in self.frames():
                name = IDS[{'config': 'configuration'}.get(self.state, self.state), 'back'].get(pid, pid)
                if name == 'login_disconnect': self.told.append('login: ' + text(json.loads(d[rvi(d, 0)[1]:])))
                elif name == 'disconnect': self.told.append(f'{self.state}: ' + text(ws.tag(io.BytesIO(d[1:]), d[0])))
                elif name == 'system_chat':
                    said = text(ws.tag(io.BytesIO(d[1:]), d[0]))
                    if 'Twin' in said: self.told.append(f'hears {said}')
                elif name in ('status_response', 'pong_response'): self.told.append(f'({name})')
                elif name == 'finish_configuration' and self.waits: pass
                else:
                    try: self.on_packet(pid, d)
                    except (OSError, IndexError, struct.error): pass
        return self

    def play(self): return self.listen(20, lambda: self.id and self.pos)


def cases(port, cmd):
    """{case: what was told}"""
    out, jobs = {}, []

    def case(title):
        def add(f):
            def run():
                try: out[title] = f()
                except OSError as e: out[title] = [f'{type(e).__name__}']
            jobs.append(run)
        return add

    def ends(g, secs=3): return g.listen(secs).told or ['(stays)']

    # ---- the server list
    for title, what in {'asked twice': [('status_request', b''), ('status_request', b'')], 'pinged twice': [('ping_request', bytes(8))] * 2, 'pinged first': [('ping_request', bytes(8)), ('status_request', b'')]}.items():
        @case('list, ' + title)
        def _(what=what):
            g = Guest(port, 'L', 1)
            for w in what: g.say(*w)
            return ends(g)

    # ---- logging in
    for title, name in {'odd name': 'a b', 'no name': '', 'long name': 'abcdefghijklmnopq', 'letters of elsewhere': 'Zoë'}.items():
        @case('login, ' + title)
        def _(name=name): return ends(Guest(port, name))
    for title, proto in {'newer': PROTO + 5, 'older': PROTO - 5, 'ancient': 340}.items():
        @case(f'login, {title} game')
        def _(proto=proto): return ends(Guest(port, 'V', proto=proto))

    @case('login, by transfer')
    def _(): return ends(Guest(port, 'T', 3))

    @case('login, another intent')
    def _(): return ends(Guest(port, 'T', 7))

    @case('login, says nothing')
    def _(): return ends(Guest(port, 'Q', greet=False), 34)

    @case('login, a key nobody asked for')
    def _():
        g = Guest(port, 'K', greet=False)
        g.say('key', bytes(100))
        return ends(g)

    @case('login, cookie')
    def _():
        g = Guest(port, 'K', greet=False)
        g.say('cookie_response', st('a:b') + b'\0')
        return ends(g)

    @case('login, no such packet')
    def _():
        g = Guest(port, 'K', greet=False)
        g.send(77)
        return ends(g)

    @case('login, never answers')
    def _():
        g = Guest(port, 'K2')
        g.on_packet = lambda *_: None
        return ends(g, 34)

    # ---- configuration
    def configured(name):
        g = Guest(port, name, waits=True)
        g.listen(5, lambda: g.state == 'config')
        return g
    for title, (what, data) in {'cookie': ('cookie_response', st('a:b') + b'\0'), 'half a packet': ('client_information', b'\1'), 'too much': ('custom_payload', st('minecraft:brand') + st('x') + bytes(9)), 'a pong': ('pong', bytes(4))}.items():
        @case('configuration, ' + title)
        def _(title=title, what=what, data=data):
            g = configured('C' + title[-3:])
            g.say(what, data)
            return ends(g, 2)

    @case('configuration, no such packet')
    def _():
        g = configured('Cno')
        g.send(77)
        return ends(g, 2)

    # ---- playing
    def acts(title, what, prepare=None):
        @case('play, ' + title)
        def _():
            g = Guest(port, 'P' + re.sub(r'\W', '', title)[:12]).play()
            time.sleep(0.5)
            g.listen(0.5)
            g.told.clear()
            what(g)
            return ends(g, 2)
    acts('cookie', lambda g: g.say('cookie_response', st('a:b') + b'\0'))
    acts('wrong keep alive', lambda g: g.say('keep_alive', bytes(8)))
    acts('half a packet', lambda g: g.say('move_player_pos', bytes(5)))
    acts('no such packet', lambda g: g.send(200))
    acts('too much', lambda g: g.say('punch', bytes(9)))
    acts('no such hand', lambda g: g.say('use_item', vi(7) + bytes(9)))
    acts('nowhere', lambda g: g.say('move_player_pos', struct.pack('>dddB', float('nan'), 0, 0, 1)))
    acts('slot 40', lambda g: g.say('set_carried_item', struct.pack('>h', 40)))
    acts('a hit in the air', lambda g: g.say('attack', vi(999999)))
    acts('a hit at oneself', lambda g: g.say('attack', vi(g.id)))
    for thing in ('item', 'experience_orb', 'arrow', 'spectral_arrow', 'trident', 'marker', 'interaction', 'text_display', 'area_effect_cloud', 'falling_block', 'tnt', 'snowball', 'lightning_bolt', 'item_frame', 'armor_stand', 'pig'):
        data = {'item': '{Item:{id:"minecraft:stone"},PickupDelay:32767s}'}.get(thing, '{NoGravity:1b,BlockState:{Name:"minecraft:stone"}}' if thing == 'falling_block' else '{NoAI:1b,NoGravity:1b}')

        def hit(g, thing=thing, data=data):
            x, z = 300 + sum(map(ord, thing)) % 97 * 8, 300
            cmd(f'tp {g.name} {x} -60 {z}')
            g.listen(3)  # (a client that does not say that it is ready counts as such after 60 ticks)
            g.ids = []
            seen = g.on_packet

            def look(pid, d):
                if pid == 1:
                    i, at = rvi(d, 0)
                    at = rvi(d, at + 16)[1]
                    if all(abs(a - b) <= 1 for a, b in zip(struct.unpack('>ddd', d[at:at + 24]), (x, -59.5, z + 1))): g.ids.append(i)
                seen(pid, d)
            g.on_packet = look
            cmd(f'summon {thing} {x} -59.5 {z + 1} {data}')
            g.listen(1.5, lambda: g.ids)
            g.told[:] = [] if g.ids else ['(does not see it)']
            if g.ids: g.say('attack', vi(g.ids[0]))
        acts(f'a hit at {thing}', hit)

    @case('play, twice at once')
    def _():
        a = Guest(port, 'Twin').play()
        time.sleep(0.3)
        a.listen(0.3)
        w = Guest(port, 'Watcher').play()
        w.listen(0.5)
        w.told.clear()
        a.told.clear()
        b = Guest(port, 'Twin').play()
        b.listen(1)
        return ['the first', *ends(a, 1), 'the second', *b.told, 'who sees it', *w.listen(1).told]

    threads = [threading.Thread(target=j) for j in jobs]
    for i in range(0, len(threads), 12):
        for t in threads[i:i + 12]: t.start()
        for t in threads[i:i + 12]:
            if i + 12 < len(threads): t.join(5)
    for t in threads: t.join()
    return out


def visit(kind, folder, where, said):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    s = ws.Server(kind, folder, where)
    s.cmd('tick unfreeze')
    lock = threading.Lock()

    def cmd(c):
        with lock: return s.cmd(c)
    said.update(cases(ws.PORTS[kind][0], cmd))
    # ---- who may not come in
    port = ws.PORTS[kind][0]
    for title, on, off in (('banned', 'ban Ban', 'pardon Ban'), ('banned for a reason', 'ban Ban for {this}', 'pardon Ban'), ('another address', 'ban-ip 127.0.0.1 no', 'pardon-ip 127.0.0.1'), ('not on the list', 'whitelist on', 'whitelist off')):
        cmd(on)
        said['login, ' + title] = Guest(port, 'Ban').listen(2).told
        cmd(off)
    g = Guest(port, 'Kicked').play()
    for title, line in (('kicked', 'kick Kicked'), ('banned', 'ban Kicked "why not"')):
        g = Guest(port, 'Kicked').play()
        cmd(line)
        said['play, ' + title] = g.listen(2).told
    a, b = Guest(ws.PORTS[kind][0], 'Last').play(), Guest(ws.PORTS[kind][0], 'Halfway', waits=True)
    b.listen(5, lambda: b.state == 'config')
    a.listen(1)
    a.told.clear()
    t = threading.Thread(target=s.stop)
    t.start()
    said['play, the server stops'] = a.listen(8).told
    said['configuration, the server stops'] = b.listen(8).told
    t.join()


def main():
    work, vanilla, flint, reports = sys.argv[1:]
    for state, ways in json.load(open(f'{reports}/packets.json')).items():
        IDS[state, 'serverbound'] = {k[10:]: v['protocol_id'] for k, v in ways.get('serverbound', {}).items()}
        IDS[state, 'back'] = {v['protocol_id']: k[10:] for k, v in ways.get('clientbound', {}).items()}
    said = {'vanilla': {}, 'flint': {}}
    jobs = [threading.Thread(target=visit, args=(k, f'{work}/{k}', w, said[k])) for k, w in (('vanilla', vanilla), ('flint', flint))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    a, b, same = said['vanilla'], said['flint'], 0
    for k in a.keys() | b.keys():
        if a.get(k) == b.get(k): same += 1
    for k in sorted(a.keys() | b.keys()):
        if a.get(k) != b.get(k): print(f'{k}\n    vanilla {a.get(k)}\n    flint   {b.get(k)}')
        elif os.environ.get('SHOW'): print(f'{k}: {a[k]}')
    print(same, 'alike of', len(a))


if __name__ == '__main__':
    main()
