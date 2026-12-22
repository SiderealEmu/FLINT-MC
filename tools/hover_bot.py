#!/usr/bin/env python3
# Scripted Java 26.4.1 test of whom the server sends away for hovering ("Flying is not enabled on
# this server"), against a flat world without allow-flight (Flint, or vanilla for comparison).
# Sixteen at a time hang, fall, climb or ride through the air for some seconds, one move
# a tick; the list says who was thrown out, and after how many moves.
#
# The server needs RCON:
#   python3 tools/hover_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, re, struct, select, socket, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
Y, MOVES, AT_ONCE = -60, 330, 16
ABILITIES, SB_MOVE_VEHICLE, SB_ROTATION, CB_MOVE_VEHICLE = 40, 34, 32, 59
javabot.setup(HOST, PORT, OUT, {})


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b'\0\0'
        self.s.sendall(struct.pack('<iii', len(body) + 8, self.id, kind) + body)
        n = struct.unpack('<i', self._read(4))[0]
        return self._read(n)[8:-2].decode(errors='replace')

    def _read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b


def fall(h, pull=0.08, drag=0.98):
    y, v, p = h, 0.0, []
    while y > 0 and len(p) < MOVES:
        p.append(y); v = (v - pull) * drag; y += v
    return p + [0.0]


SADDLE = 'equipment:{saddle:{id:saddle,count:1}},Tame:1b'
# Name: how high it is move by move (the last one goes on), and what else there is to it.
# `dx`: how far it is from the middle of its block. `kicked`: after how many moves vanilla throws
# it out, None: not at all.
WHO = {
    'hangs': dict(path=[8.0], kicked=81),
    'sinks slowly': dict(path=[60.0 - 0.02 * i for i in range(MOVES)], kicked=81),
    'sinks faster': dict(path=[60.0 - 0.15 * i for i in range(MOVES)]),
    'climbs': dict(path=[5.0 + 0.1 * i for i in range(MOVES)], kicked=81),
    'falls from 300': dict(path=fall(300.0)),
    'falls from 100': dict(path=fall(100.0)),
    'hangs beside a post': dict(path=[8.0], dx=0.15, blocks=[(1, 0, 0, 1, 12, 0, 'stone')]),
    'hangs over the ground': dict(path=[0.5]),
    'hangs just above that': dict(path=[0.7]),
    'small one beside a post': dict(path=[8.0], dx=0.15, blocks=[(1, 0, 0, 1, 12, 0, 'stone')], cmds=['attribute {me} scale base set 0.4'], kicked=81),
    'big one near a post': dict(path=[8.0], dx=0.25, blocks=[(2, 0, 0, 2, 12, 0, 'stone')], cmds=['attribute {me} scale base set 4']),
    'light one': dict(path=[8.0], cmds=['attribute {me} gravity base set 0.04'], kicked=161),
    'heavy one': dict(path=[8.0], cmds=['attribute {me} gravity base set 0.16'], kicked=81),
    'weightless one': dict(path=[8.0], cmds=['attribute {me} gravity base set 0']),
    'falls slowly': dict(path=fall(60.0, 0.01), cmds=['effect give {me} slow_falling 60 0 true'], kicked=641),
    'levitates': dict(path=[8.0], cmds=['effect give {me} levitation 60 0 true']),
    'creative one': dict(path=[8.0], cmds=['gamemode creative {me}']),
    'says it stands': dict(path=[8.0], ground=True, kicked=81),
    'says it once': dict(path=[8.0], once=True, kicked=81),
    'rides a horse': dict(path=[8.0], ride=('horse', SADDLE), kicked=81),
    'falls on a horse': dict(path=fall(300.0), ride=('horse', SADDLE)),
    'rides a horse beside a post': dict(path=[8.0], dx=-0.24, blocks=[(1, 0, 0, 1, 12, 0, 'stone')], ride=('horse', SADDLE)),
    'rides a horse over the ground': dict(path=[0.5], ride=('horse', SADDLE)),
    'rides a weightless horse': dict(path=[8.0], ride=('horse', SADDLE + ',NoGravity:1b')),
    'rides a light horse': dict(path=[8.0], ride=('horse', SADDLE + ',attributes:[{id:gravity,base:0.04}]'), kicked=161),
    'rides a boat': dict(path=[8.0], ride=('oak_boat', ''), kicked=161),
    'rides a boat over the ground': dict(path=[0.0], ride=('oak_boat', '')),
    'rides a ghast': dict(path=[8.0], ride=('happy_ghast', 'equipment:{body:{id:white_harness,count:1}}')),
    'rides a pig on a horse': dict(path=[8.0], ride=('pig', 'equipment:{saddle:{id:saddle,count:1}}'), cmds=['item replace entity {me} weapon.mainhand with carrot_on_a_stick'], kicked=81),
    'rides a horse up': dict(path=[1.0 + 0.1 * i for i in range(MOVES)], ride=('horse', SADDLE), kicked=81),
    'sits still on a horse': dict(path=[8.0], once=True, ride=('horse', SADDLE), kicked=82),
}

rcon = Rcon(RPORT, RPASS)
for c in ('gamerule spawn_mobs false', 'gamerule fall_damage false', 'gamerule mob_drops false', 'gamerule entity_drops false', 'gamerule respawn_radius 0', 'difficulty peaceful', 'tick rate 20', 'forceload add 0 0 255 47'):
    rcon.cmd(c)
# (Those of an earlier run are only there once their chunks are.)
time.sleep(1.5)
rcon.cmd('kill @e[type=!player]')
bots, of = {}, {}


def pump(secs):
    end = time.time() + secs
    while True:
        ready, _, _ = select.select(list(of), [], [], max(0.0, min(0.005, end - time.time())))
        for sock in ready:
            b = of[sock]
            try:
                d = sock.recv(1 << 18)
                if not d: raise EOFError
                b.buf += d
                for pid, data in b.frames():
                    if pid == CB_MOVE_VEHICLE and b.state == 'play': b.send(SB_MOVE_VEHICLE, data[:32] + b'\0'); b.put += 1
                    else: b.on_packet(pid, data)
            except (EOFError, OSError):
                b.out = b.moves; del of[sock]
        if time.time() >= end: return


def now():
    return int(re.search(r'(-?\d+)', rcon.cmd('time query gametime')).group(1))


for turn in range(0, len(WHO), AT_ONCE):
    some = dict(list(WHO.items())[turn:turn + AT_ONCE])
    for i, name in enumerate(some):
        b = bots[name] = javabot.Client(f'H{turn}{i:02d}', OUT)
        b.at, b.put, b.out, b.moves = (8 + 24 * (i % 10), 8 + 16 * (i // 10)), 0, None, 0
    of.clear(); of.update({bots[n].sock: bots[n] for n in some})
    end = time.time() + 30
    while not all(b.state == 'play' and getattr(b, 'id', None) and b.pos for b in of.values()):
        pump(0.05)
        if time.time() > end: raise SystemExit('not all could join')
    pump(3.5)
    for name, w in some.items():
        b, (x, z) = bots[name], bots[name].at
        rcon.cmd(f'fill {x-4} {Y} {z-4} {x+4} {Y+15} {z+4} air')
        for q in w.get('blocks', ()): rcon.cmd(f'fill {x+q[0]} {Y+q[1]} {z+q[2]} {x+q[3]} {Y+q[4]} {z+q[5]} {q[6]}')
        rcon.cmd(f'gamemode survival {b.name}')
        rcon.cmd(f'tp {b.name} {x+0.5} {Y} {z+0.5} 0 0')
        for c in w.get('cmds', ()): rcon.cmd(c.replace('{me}', b.name))
    pump(1.0)
    rcon.cmd('tick rate 40')
    # Nobody hangs in the air before the first move: they wait on a block of their own, which is
    # taken away when all have accepted where they are.
    waits = [(x, Y + int(w['path'][0]) - 1, z) for w, (x, z) in ((w, bots[name].at) for name, w in some.items()) if w['path'][0] >= 1]
    for x, y, z in waits: rcon.cmd(f'setblock {x} {y} {z} stone')
    for name, w in some.items():
        b, (x, z) = bots[name], bots[name].at
        rcon.cmd(f'tp {b.name} {x+0.5+w.get("dx", 0.0)} {Y+w["path"][0]} {z+0.5} 0 0')
        if 'ride' in w:
            kind, data = w['ride']
            rcon.cmd(f'summon {kind} {x+0.5+w.get("dx", 0.0)} {Y+w["path"][0]} {z+0.5} {{CustomName:"R{b.name}"{"," if data else ""}{data}}}')
            rcon.cmd(f'ride {b.name} mount @e[name=R{b.name},limit=1]')
    pump(0.3)
    for x, y, z in waits: rcon.cmd(f'setblock {x} {y} {z} air')
    pump(0)
    t = now()
    for k in range(MOVES):
        for name, w in some.items():
            b, (x, z) = bots[name], bots[name].at
            if b.out is not None: continue
            y = Y + w['path'][min(k, len(w['path']) - 1)]
            try:
                if w.get('once') and k > 2: b.send(13)
                elif 'ride' in w:
                    b.send(SB_ROTATION, struct.pack('>ffB', 0.0, 0.0, 0))
                    b.send(SB_MOVE_VEHICLE, struct.pack('>dddffB', x + 0.5 + w.get('dx', 0.0), y, z + 0.5, 0.0, 0.0, 0)); b.send(13)
                else: b.move(x + 0.5 + w.get('dx', 0.0), y, z + 0.5, ground=w.get('ground', y == Y))
                b.moves += 1
            except OSError: pass
        while (n := now()) == t: pump(0)
        if n != t + 1: print(f'missed {n - t - 1} ticks after move {k}')
        t = n
        pump(0)
    for b in of.values(): b.sock.close()
    rcon.cmd('tick rate 20')
    time.sleep(0.5)

bad = 0
for name, w in WHO.items():
    b, want = bots[name], w.get('kicked')
    if want is not None and want > MOVES: want = None
    fine = b.out == want or (want and b.out and abs(b.out - want) <= 3)
    bad += not fine
    print(f"{'ok  ' if fine else 'DIFF'} {name}: {'stays' if b.out is None else f'out after {b.out} moves'}{'' if fine else f', vanilla {want}'}{f', put back {b.put} times' if b.put else ''}")
print('ALL PASS' if not bad else f'{bad} differ')
sys.exit(1 if bad else 0)
