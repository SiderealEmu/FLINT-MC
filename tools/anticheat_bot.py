#!/usr/bin/env python3
# Scripted Java 26.4.1 test of the anti-cheat (docs/anti-cheat.md), against a flat world of
# Flint's with the default [anticheat] settings, in offline mode. Honest players, also some on bad
# lines, are left alone; those who fly, speed, fall without harm, walk through walls, hit from
# afar or dig too fast get nowhere.
#
# The server needs RCON:
#   python3 tools/anticheat_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import math, os, random, re, select, socket, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
Y = -60
SB_PONG, CB_PING, CB_MOTION, SB_ATTACK, SB_DIG, SB_TICK_END, SB_POS = 45, 63, 104, 1, 41, 13, 30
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


def lp_vec3(d, j):
    """A 26.x LpVec3: one zero byte, or three 15-bit numbers and a scale."""
    if d[j] == 0:
        return [0.0, 0.0, 0.0]
    v = d[j] | d[j + 1] << 8 | struct.unpack('>I', d[j + 2:j + 6])[0] << 16
    scale = v & 3
    if v & 4:
        more, _ = javabot.rvi(d, j + 6)
        scale |= more << 2
    return [(((v >> sh) & 32767) / 32766.0 * 2.0 - 1.0) * scale for sh in (3, 18, 33)]


class Player(javabot.Client):
    """A client with legs, on flat ground, and with a line that may be slow."""
    delay = jitter = 0.0
    stalls = None

    def __init__(self, name):
        self.outbox, self.inbox, self.last = [], [], [0.0, 0.0]
        self.vel, self.ground, self.put, self.health, self.thrown = [0.0] * 3, True, 0, 20.0, False
        super().__init__(name, OUT)

    def later(self, way):
        now = time.time()
        at = now + self.delay + random.random() * self.jitter
        if self.stalls:  # (every, for): nothing gets through
            every, long = self.stalls
            if at % every < long: at += long - at % every
        self.last[way] = max(self.last[way], at)
        return self.last[way]

    def send(self, pid, data=b''):
        if self.delay or self.stalls: self.outbox.append((self.later(0), pid, data))
        else: super().send(pid, data)

    def heard(self, pid, data):
        if self.delay or self.stalls: self.inbox.append((self.later(1), pid, data))
        else: self.takes(pid, data)

    def due(self):
        now = time.time()
        while self.outbox and self.outbox[0][0] <= now: super().send(*self.outbox.pop(0)[1:])
        while self.inbox and self.inbox[0][0] <= now: self.takes(*self.inbox.pop(0)[1:])

    def takes(self, pid, data):
        if self.state == 'play':
            if pid == CB_PING: return self.send(SB_PONG, data)
            if pid == CB_MOTION:
                who, j = javabot.rvi(data, 0)
                if who == self.id: self.vel = lp_vec3(data, j)
                return
            if pid == 74: self.put, self.vel, self.ground = self.put + 1, [0.0] * 3, False
        self.on_packet(pid, data)

    def goes(self, x, y, z, ground):
        """A tick of its own that ends there."""
        self.pos = [x, y, z]
        self.send(SB_POS, struct.pack('>dddB', x, y, z, 1 if ground else 0)); self.send(SB_TICK_END)

    def rests(self): self.send(SB_TICK_END)

    def legs(self, yaw, jump=True):
        """A tick of running by the game's physics."""
        v = self.vel
        if v[0] ** 2 + v[2] ** 2 < 9e-6: v[0] = v[2] = 0.0
        if abs(v[1]) < 0.003: v[1] = 0.0
        s, c = math.sin(math.radians(yaw)), math.cos(math.radians(yaw))
        was = self.ground
        if jump and was: v[0], v[1], v[2] = v[0] - s * 0.2, 0.42, v[2] + c * 0.2
        a = (0.13 if was else 0.026) * 0.98
        v[0] -= s * a; v[2] += c * a
        x, y, z = (p + q for p, q in zip(self.pos, v))
        self.ground = y <= Y and v[1] < 0
        if self.ground: y, v[1] = float(Y), 0.0
        f = 0.546 if was else 0.91
        self.vel = [v[0] * f, (v[1] - 0.08) * 0.98, v[2] * f]
        self.goes(x, y, z, self.ground)


# What they do, a tick at a time. (`b.pos` is where the server put them, if it did.)
def runs(b, ticks=300):
    for i in range(ticks):
        b.legs(i * 1.7 + (90 if i // 40 % 2 else 0), jump=i % 100 > 30); yield


def runs_fast(b):
    """The honest run, two ticks at a time."""
    for i in range(300):
        b.legs(i * 1.7); b.legs(i * 1.7); yield


def flies(b):
    for i in range(120):
        x, y, z = b.pos; b.goes(x + 0.2, y + (0.4 if i < 20 else 0.0), z, False); yield


def hangs(b):
    x, y, z = b.pos
    for i in range(100): b.goes(*b.pos, False); yield


def hangs_silently(b):
    for i in range(100): b.rests(); yield


def sinks(b):
    for i in range(100):
        x, y, z = b.pos; b.goes(x + 0.1, y - 0.06, z, False); yield


def speeds(b, by=0.45, up=()):
    for i in range(120):
        x, y, z = b.pos; b.goes(x + by, y, z, True); yield


def hops_fast(b):
    rise = above = 0.0
    for i in range(120):
        if above == 0.0: rise = 0.42
        x, y, z = b.pos; above = max(0.0, above + rise); rise = (rise - 0.08) * 0.98
        b.goes(x + 0.6, Y + above, z, above == 0.0); yield


def blinks(b):
    for i in range(12):
        x, y, z = b.pos; b.goes(x + 8.0, y, z, True)
        for _ in range(9): yield; b.rests()


def falls(b, says=True, tells=True):
    while b.pos[1] <= Y:  # (It hears late that it was put up there.)
        b.rests(); yield; b.put = 0
    v = 0.0
    while b.pos[1] > Y:
        x, y, z = b.pos; y = max(float(Y), y + v); v = (v - 0.08) * 0.98
        b.goes(x, y, z, says if y > Y else tells); yield
    for _ in range(30): b.goes(*b.pos, tells) if tells else b.rests(); yield


def cheats_a_fall(b, waits=0, hops=0.0, heeds=True):
    """Ticks without a move, or little moves up, in between. One that does not heed being put back
    says its own way down."""
    v, own, put, i = 0.0, b.pos[1], b.put, 0
    while own > Y:
        if heeds:
            own = b.pos[1]
            if b.put > put: v, put = 0.0, b.put
        x, _, z = b.pos; v = (v - 0.08) * 0.98; own = max(float(Y), own + v); i += 1
        b.goes(x, own, z, own <= Y); yield
        for _ in range(waits): b.rests(); yield
        if hops and i % 5 == 4 and own > Y: own += hops; b.goes(x, own, z, False); yield
    for _ in range(30): b.goes(b.pos[0], Y, b.pos[2], True); yield


def climbs(b):
    for i in range(80):
        x, y, z = b.pos; b.goes(x, y + 0.2, z, False); yield


def steps_up(b):
    for i in range(60):
        x, y, z = b.pos; x += 0.25
        b.goes(x, Y + max(0, min(8, math.floor(x + 0.3 - b.at[0]))), z, True); yield


def goes_through(b):
    for i in range(40):
        x, y, z = b.pos; b.goes(x + 0.2, y, z, True); yield


def hits(b, times=6, after=0):
    for _ in range(after): b.rests(); yield
    for i in range(times):
        b.look_at(b.pos[0] + 1, Y + 1, b.pos[2]); b.send(SB_ATTACK, javabot.vi(b.victim.id))
        for _ in range(12): b.rests(); yield


def digs(b, ticks, blocks, after=3):
    for _ in range(after): b.goes(*b.pos, True); yield
    for x, y, z in blocks(b):
        for act, wait in ((0, ticks), (3, 1)):
            b.dig_seq += 1
            b.send(SB_DIG, javabot.vi(act) + javabot.pos_long(x, y, z) + bytes([4]) + javabot.vi(b.dig_seq))
            for _ in range(wait): b.rests(); yield


def wall(b): return [(b.at[0] + dx, Y + dy, b.at[1] + 2) for dy in range(3) for dx in range(-1, 3)]
def left(b): return sum('passed' in rcon.cmd(f'execute if block {x} {y} {z} stone') for x, y, z in wall(b))
def core(b): return [(b.at[0], Y + 1, b.at[1] + 3)]


def far(b): return b.server[0] - b.at[0]
def high(b): return b.server[1] - Y


WALL = 'fill {x-1} {Y} {z+2} {x+2} {Y+2} {z+2} stone'
# Name: what it does, commands before that, whether all is well afterwards, and how high it begins.
WHO = {
    'runs and jumps': (runs, (), lambda b: b.put == 0),
    'runs on a slow line': (runs, (), lambda b: b.put == 0, dict(delay=0.25, jitter=0.1)),
    'runs on a very bad line': (runs, (), lambda b: b.put == 0, dict(delay=0.3, jitter=0.5)),
    'runs on a line that stalls': (runs, (), lambda b: b.put == 0, dict(stalls=(4.0, 1.5))),
    'is hit about': (runs, (), lambda b: b.put == 0, dict(hit=True)),
    'is hit about on a slow line': (runs, (), lambda b: b.put == 0, dict(hit=True, delay=0.25, jitter=0.1)),
    'falls': (lambda b: falls(b, says=False), (), lambda b: b.put == 0 and b.health < 10, dict(up=20)),
    'falls on a slow line': (lambda b: falls(b, says=False), (), lambda b: b.put == 0 and b.health == 3, dict(up=20, delay=0.25, jitter=0.1)),
    'falls on a line that stalls': (lambda b: falls(b, says=False), (), lambda b: b.put == 0 and b.health == 3, dict(up=20, stalls=(1.5, 0.8))),
    'digs with a pickaxe': (lambda b: digs(b, 8, wall), (WALL, 'item replace entity {me} weapon.mainhand with iron_pickaxe'), lambda b: left(b) == 0),
    'hits': (hits, (), lambda b: b.victim.health < 20, dict(victim=2.8)),

    'flies': (flies, (), lambda b: b.put > 1 and high(b) < 2.0),
    'hangs in the air': (hangs, (), lambda b: b.put > 0 and high(b) < 2.0, dict(up=8)),
    'hangs in the air and says nothing': (hangs_silently, (), lambda b: b.put > 0 and high(b) < 2.0, dict(up=8)),
    'sinks slowly': (sinks, (), lambda b: b.put > 0 and high(b) < 2.0, dict(up=20)),
    'runs too fast': (speeds, (), lambda b: b.put > 0 and far(b) < 40),
    'jumps too far': (hops_fast, (), lambda b: b.put > 0 and far(b) < 46),
    'jumps ahead': (blinks, (), lambda b: b.put > 0 and far(b) < 32),
    'runs its game twice as fast': (runs_fast, (), lambda b: b.put > 0),
    'falls and says it stands': (falls, (), lambda b: b.health < 10, dict(up=20)),
    'falls and says nothing of the end': (lambda b: falls(b, False, False), (), lambda b: b.health < 10, dict(up=20)),
    'falls and waits between moves': (lambda b: cheats_a_fall(b, waits=1), (), lambda b: b.health <= 4, dict(up=20)),
    'falls, waits and heeds nothing': (lambda b: cheats_a_fall(b, waits=1, heeds=False), (), lambda b: b.health <= 4, dict(up=20)),
    'falls and hops': (lambda b: cheats_a_fall(b, hops=0.05), (), lambda b: b.health <= 4, dict(up=20)),
    'falls, hops and heeds nothing': (lambda b: cheats_a_fall(b, hops=0.05, heeds=False), (), lambda b: b.health <= 4, dict(up=20)),
    'climbs a wall': (climbs, ('fill {x-1} {Y} {z+1} {x+2} {Y+30} {z+1} stone',), lambda b: b.put > 0 and high(b) < 3.0),
    'walks up whole blocks': (steps_up, tuple(f'fill {{x+{i+1}}} {{Y}} {{z}} {{x+{i+1}}} {{Y+{i}}} {{z}} stone' for i in range(8)), lambda b: b.put > 0 and high(b) < 5),
    'walks through a wall': (goes_through, ('fill {x+2} {Y} {z-3} {x+2} {Y+3} {z+3} stone',), lambda b: b.put > 0 and far(b) < 2.0),
    'hits from afar': (hits, (), lambda b: b.victim.health >= 19, dict(victim=5.2)),
    'hits through a wall': (lambda b: hits(b, after=140), ('fill {x+1} {Y} {z-3} {x+1} {Y+3} {z+3} stone',), lambda b: b.victim.health >= 19, dict(victim=2.8)),
    'digs too fast': (lambda b: digs(b, 1, wall), (WALL, 'item replace entity {me} weapon.mainhand with stone_pickaxe'), lambda b: left(b) > 5),
    'digs behind a wall': (lambda b: digs(b, 9, core, 140), ('fill {x-3} {Y} {z+2} {x+3} {Y+4} {z+6} stone', 'item replace entity {me} weapon.mainhand with iron_pickaxe'), lambda b: 'passed' in rcon.cmd(f'execute if block {b.at[0]} {Y+1} {b.at[1]+3} stone')),
}

rcon = Rcon(RPORT, RPASS)
for c in ('gamerule spawn_mobs false', 'gamerule respawn_radius 0', 'gamerule natural_health_regeneration false', 'difficulty peaceful', 'gamerule max_command_chain_length 100000'):
    rcon.cmd(c)
of = {}


def pump(until):
    while True:
        ready, _, _ = select.select(list(of), [], [], max(0.0, min(0.004, until - time.time())))
        for sock in ready:
            b = of[sock]
            d = sock.recv(1 << 18)
            if not d:  # (Vanilla's own check for flying, for one that is not put back.)
                b.thrown = True; del of[sock]; continue
            b.buf += d
            for pid, data in b.frames(): b.heard(pid, data)
        for b in of.values(): b.due()
        if time.time() >= until: return


def asks(what, name):
    return [float(v) for v in re.findall(r'(-?\d+\.\d+|-?\d+)[df]', rcon.cmd(f'data get entity {name} {what}'))]


only = os.environ.get('CASES', '').split(',') if os.environ.get('CASES') else None
cases = {n: w for n, w in WHO.items() if not only or any(o in n for o in only)}
bots = {}
for i, (name, w) in enumerate(cases.items()):
    b = bots[name] = Player(f'A{i:02d}'); of[b.sock] = b
    b.at, b.how = (64 * (i % 6) - 160, 48 * (i // 6) - 120), (w[3] if len(w) > 3 else {})
    if 'victim' in b.how:
        b.victim = Player(f'V{i:02d}'); of[b.victim.sock] = b.victim
end = time.time() + 40
while not all(b.state == 'play' and b.id and b.pos for b in of.values()):
    pump(time.time() + 0.05)
    if time.time() > end: raise SystemExit('not all could join')
for name, w in cases.items():
    b, (x, z) = bots[name], bots[name].at
    for who, dx in [(b, 0.0)] + ([(b.victim, b.how['victim'])] if 'victim' in b.how else []):
        rcon.cmd(f'gamemode survival {who.name}')
        rcon.cmd(f'tp {who.name} {x + 0.5 + dx} {Y} {z + 0.5} -90 0')
pump(time.time() + 4.0)
for name, w in cases.items():
    b, (x, z) = bots[name], bots[name].at
    rcon.cmd(f'fill {x-4} {Y} {z-4} {x+22} {Y+30} {z+7} air')
    for c in w[1]:
        rcon.cmd(re.sub(r'\{([^}]*)\}', lambda m: str(eval(m[1], dict(x=x, z=z, Y=Y, me=b.name))), c))
    up = b.how.get('up', 0)
    rcon.cmd('effect give @a instant_health 1 10')
    if up: rcon.cmd(f'tp {b.name} {x + 0.5} {Y + up} {z + 0.5} -90 0')
    b.delay, b.jitter, b.stalls = b.how.get('delay', 0.0), b.how.get('jitter', 0.0), b.how.get('stalls')
# (What fell meanwhile begins once more: nobody says anything until all are there.)
pump(time.time() + 0.5)
for name, w in cases.items():
    b = bots[name]; b.put, b.play, b.ground = 0, w[0](b), 'up' not in b.how
playing, tick, t0 = set(bots), 0, time.time()
while playing:
    for name in list(playing):
        if bots[name].thrown or next(bots[name].play, 'over') == 'over': playing.discard(name)
    for b in of.values():
        if b not in bots.values() or b.name not in {bots[n].name for n in playing}: b.rests()
    tick += 1
    if tick % 45 == 0:
        for b in bots.values():
            if b.how.get('hit'):
                x, y, z = b.pos; a = random.random() * 6.28
                rcon.cmd(f'damage {b.name} 0.1 minecraft:mob_attack at {x + math.cos(a):.2f} {y:.2f} {z + math.sin(a):.2f}')
    pump(t0 + tick * 0.05)
pump(time.time() + 1.5)
bad = 0
for name, w in cases.items():
    b = bots[name]
    if b.thrown:
        bad += 1; print(f'FAIL {name}: thrown out'); continue
    b.server, b.health = asks('Pos', b.name), (asks('Health', b.name) or [0.0])[0]
    if 'victim' in b.how: b.victim.health = (asks('Health', b.victim.name) or [0.0])[0]
    fine = w[2](b)
    bad += not fine
    print(f"{'ok  ' if fine else 'FAIL'} {name}: put back {b.put} times, {far(b):.1f} blocks on and {high(b):.1f} up, health {b.health:.1f}" + (f", the other's {b.victim.health:.1f}" if 'victim' in b.how else ''))
print('ALL PASS' if not bad else f'{bad} failed')
sys.exit(1 if bad else 0)
