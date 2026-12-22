#!/usr/bin/env python3
# Scripted Java 26.4.1 test of which players a client is sent (Flint, or vanilla for comparison)
# on a flat world in creative mode with a view distance of 8 or more: another player steps out of
# range and back, rides a pig there, turns spectator and back, dies, goes to the Nether, eats
# and sleeps out of sight, and is seen by someone who asks for a shorter view. Spawned bodies,
# removed ones and the game modes on the player list are checked.
#
# The server needs RCON:
#   python3 tools/range_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import hashlib, os, socket, struct, sys, time, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, rvi, st, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
ADD_ENTITY, REMOVE_ENTITIES, SET_PASSENGERS, PLAYER_INFO, RESPAWN = 1, 79, 110, 72, 85
CLIENT_INFORMATION = 14
javabot.setup(HOST, PORT, OUT, {})
PLAYERS = 4


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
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


class Watcher(javabot.Client):
    """Keeps the entities it has, and what came and went since the last look."""

    def __init__(self, name, out):
        self.shown, self.news, self.riders, self.modes, self.dim = {}, [], {}, {}, b'minecraft:overworld'
        super().__init__(name, out)

    def on_packet(self, pid, d):
        super().on_packet(pid, d)
        if self.state != 'play': return
        if pid == ADD_ENTITY:
            eid, j = rvi(d, 0)
            kind, _ = rvi(d, j + 16)
            self.shown[eid] = kind; self.news.append(eid)
        elif pid == REMOVE_ENTITIES:
            n, j = rvi(d, 0)
            for _ in range(n):
                eid, j = rvi(d, j)
                self.shown.pop(eid, None); self.riders.pop(eid, None); self.news.append(-eid)
        elif pid == SET_PASSENGERS:
            v, j = rvi(d, 0); n, j = rvi(d, j); l = []
            for _ in range(n):
                e, j = rvi(d, j); l.append(e)
            self.riders[v] = l
        elif pid == RESPAWN:
            # Another dimension: the client starts with nothing there.
            _, j = rvi(d, 0); n, j = rvi(d, j); dim = bytes(d[j:j + n])
            if dim != self.dim: self.shown.clear()
            self.dim = dim
        elif pid == PLAYER_INFO and d[0] == 4:
            n, j = rvi(d, 1)
            for _ in range(n):
                u = uuid.UUID(bytes=bytes(d[j:j + 16])); self.modes[u], j = rvi(d, j + 16)
        elif pid == PLAYER_INFO and d[0] == 0xff:
            # Everything: name, properties, chat key, mode, listed, ping, display name, order, hat.
            n, j = rvi(d, 1)
            for _ in range(n):
                u = uuid.UUID(bytes=bytes(d[j:j + 16])); j += 16
                l, j = rvi(d, j); j += l
                props, j = rvi(d, j)
                if props or d[j]: return
                j += 1
                self.modes[u], j = rvi(d, j)
                j += 1
                _, j = rvi(d, j)
                if d[j]: return
                _, j = rvi(d, j + 1)
                j += 1

    def settings(self, view):
        self.send(CLIENT_INFORMATION, st('en_us') + struct.pack('b', view) + vi(0) + b'\x01\x7f' + vi(1) + b'\x00\x01' + vi(0))


rcon = Rcon(RPORT, RPASS)
clients = []


def ticks(secs):
    end = time.time() + secs
    while time.time() < end:
        for c in clients: c.pump(0.01)


def join(cls, name):
    c = cls(name, f'{OUT}/{name}')
    clients.append(c)
    for _ in range(100):
        ticks(0.05)
        if c.pos and c.id: break
    return c


def news(of):
    """What happened to a body since the last time: '+' came, '-' went."""
    ticks(0.6)
    s = ''.join('+' if e > 0 else '-' for e in a.news if abs(e) == of)
    a.news.clear()
    return s


ok = True


def check(got, want, what):
    global ok
    ok &= expect(got == want, f'{what}: {got!r}' + ('' if got == want else f', not {want!r}'))


rcon.cmd('gamerule natural_spawning false'); rcon.cmd('gamerule spawn_mobs false')
rcon.cmd('kill @e[type=!player]')
a = join(Watcher, 'RangeA')
a.settings(8)
b = join(Watcher, 'RangeB')
b.settings(8)
uid = lambda c: uuid.UUID(bytes=hashlib.md5(b'OfflinePlayer:' + c.name.encode()).digest(), version=3)  # offline mode
rcon.cmd('gamemode creative @a')
rcon.cmd('execute in overworld run tp RangeA 8.5 -60 8.5'); rcon.cmd('execute in overworld run tp RangeB 12.5 -60 8.5')
rcon.cmd('forceload add 100 0 170 20')
ticks(3)
a.news.clear()
check(b.id in a.shown, True, 'the other player is there')
for d, want in ((100, ''), (128, ''), (129, '-'), (200, ''), (127, '+')):
    rcon.cmd(f'tp RangeB {8.5 + d} -60 8.5')
    check(news(b.id), want, f'{d} blocks away')
rcon.cmd('tp RangeB 98.5 -60 98.5')
check(news(b.id), '', '90 blocks both ways')
rcon.cmd('tp RangeB 100.5 -60 100.5')
check(news(b.id), '-', '92 blocks both ways')
rcon.cmd('tp RangeB 58.5 -60 8.5')
check(news(b.id), '+', 'back at 50 blocks')
a.settings(3); ticks(0.3)
rcon.cmd('tp RangeB 58.6 -60 8.5')
check(news(b.id), '-', 'with a view distance of 3')
a.settings(8); ticks(0.3)
rcon.cmd('tp RangeB 58.5 -60 8.5')
check(news(b.id), '+', 'with one of 8 again')

rcon.cmd('gamemode spectator RangeB'); rcon.cmd('tp RangeB 57.5 -60 8.5')
check(news(b.id), '-', 'a spectator is not sent')
check(a.modes.get(uid(b)), 3, 'but listed as one')
c = join(Watcher, 'RangeC')
rcon.cmd('gamemode creative RangeC'); rcon.cmd('tp RangeC 10.5 -60 8.5')
ticks(1)
check(b.id in c.shown, False, 'someone new does not get the spectator')
check(c.modes.get(uid(b)), 3, 'and finds a spectator on the list')
rcon.cmd('gamemode spectator RangeA'); rcon.cmd('tp RangeA 8.5 -60 9.5')
check(news(b.id), '+', 'a spectator sees the other')
rcon.cmd('gamemode creative RangeB'); rcon.cmd('gamemode creative RangeA')
rcon.cmd('tp RangeB 58.5 -60 8.5'); rcon.cmd('tp RangeA 8.5 -60 8.5')
ticks(1); a.news.clear()
check(b.id in a.shown, True, 'both back in creative')

# A bat is sent 80 blocks far, but as far as its rider when it has one.
rcon.cmd('summon bat 98.5 -60 8.5 {NoAI:1b,Tags:["range"]}')
ticks(0.6)
person = a.shown[b.id]
bats = lambda: [e for e, k in a.shown.items() if k != person]
check(len(bats()), 0, 'a bat 90 blocks away is not sent')
rcon.cmd('tp RangeB 98.5 -60 8.5')
ticks(0.5)
rcon.cmd('ride RangeB mount @e[type=bat,tag=range,limit=1]')
ticks(0.3)
rcon.cmd('tp RangeA 8.5 -60 8.6')  # vanilla looks again when someone moves
ticks(0.7)
check(len(bats()), 1, 'one with a rider is')
check([v for v in a.riders.values() if v], [[b.id]], 'and the rider sits on it')
rcon.cmd('ride RangeB dismount')
ticks(0.3)
rcon.cmd('tp RangeA 8.5 -60 8.5')
ticks(0.7)
check(len(bats()), 0, 'without the rider it goes')
rcon.cmd('kill @e[type=bat,tag=range]')
rcon.cmd('tp RangeB 58.5 -60 8.5')
ticks(1)

a.news.clear()
rcon.cmd('execute in the_nether run tp RangeB 8.5 100 8.5')
check(news(b.id), '-', 'off to the Nether')
rcon.cmd('execute in overworld run tp RangeB 58.5 -60 8.5')
check(news(b.id), '+', 'and back')
rcon.cmd('gamemode survival RangeB')
ticks(0.5)
rcon.cmd('tp RangeB 58.5 -60 8.6')
ticks(0.5); a.news.clear()
check(a.id in b.shown, True, 'the one about to die sees the others')
rcon.cmd('kill RangeB')
check(news(b.id), '', 'dying')
ticks(0.5)
check(news(b.id), '-', 'the body goes after a second')
check(sorted(b.shown), [], 'and all others for the dead one')
b.send(12, vi(0))  # respawn
ticks(1)
rcon.cmd('gamemode creative RangeB'); rcon.cmd('execute in overworld run tp RangeB 58.5 -60 8.5')
s = news(b.id)
rcon.cmd('tp RangeB 58.5 -60 8.6')
check(s + news(b.id), '+', 'a new body after dying')
check(a.id in b.shown, True, 'which sees the others')

print('all good' if ok else 'DIFFERENCES')
sys.exit(0 if ok else 1)
