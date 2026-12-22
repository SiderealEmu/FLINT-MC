# Java test of a data pack's own dimensions: a bot in a world with the pack of
# tools/parity/world_packs.py's "dimensions" case (fl:sky, fl:deep/caves, fl:plain, fl:hell)
# goes through them. Prints what the client is told, one line per packet that matters, so that
# the output on Flint and on a vanilla server can be compared with `diff`.
#
#   python3 tools/packdim_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, struct, sys, time
sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), 'parity'))
import javabot
from javabot import vi, rvi, unpos
from vanilla_run import Rcon

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
rcon = Rcon(RPORT, sys.argv[5] if len(sys.argv) > 5 else 'parity')
javabot.setup(HOST, PORT, OUT, {})
NAME = 'Packer'

def rstr(b, j):
    n, j = rvi(b, j)
    return b[j:j+n].decode(), j + n

class Bot(javabot.Client):
    def __init__(self, tag):
        self.lines, self.chunks, self.types = [], [], []
        super().__init__(NAME, f'{OUT}/{tag}')

    def spawn_info(self, d, j):
        ty, j = rvi(d, j); name, j = rstr(d, j)
        mode, j = rvi(d, j); before, j = rvi(d, j)
        flat, death = d[j], d[j+1]; j += 2
        where = None
        if death:
            dim, j = rstr(d, j); where = (dim, unpos(struct.unpack('>Q', d[j:j+8])[0])); j += 8
        cooldown, j = rvi(d, j); sea, j = rvi(d, j)
        kind = self.types[ty] if ty < len(self.types) else ty
        return f'{name} type={kind} mode={mode}/{before} flat={flat} died={where} portal={cooldown} sea={sea}', j

    def on_packet(self, pid, d):
        if self.state == 'config' and pid == 7:  # registry data
            reg, j = rstr(d, 0)
            if reg == 'minecraft:dimension_type':
                self.reg = d
                n, j = rvi(d, j)
                self.types = names(d, j, n)
        play = self.state == 'play'
        super().on_packet(pid, d)
        if not play:
            return
        say = self.lines.append
        if pid == 51:
            n, j = rvi(d, 5); dims = []
            for _ in range(n):
                s, j = rstr(d, j); dims.append(s)
            for _ in range(3): _, j = rvi(d, j)
            info, j = self.spawn_info(d, j + 3)
            say(f'login dims={sorted(dims)} {info}')
        elif pid == 85:
            info, j = self.spawn_info(d, 0)
            self.chunks = []
            say(f'respawn {info} keep={d[j]}')
        elif pid == 100:
            dim, j = rstr(d, 0); p = unpos(struct.unpack('>Q', d[j:j+8])[0])
            say('world spawn %s %s yaw=%g pitch=%g' % ((dim, p) + struct.unpack('>ff', d[j+8:j+16])))
        elif pid == 45:
            x, z, a, b = struct.unpack('>dddd', d[:32]); t, j = rvi(d, 32)
            mx, j = rvi(d, j); w, j = rvi(d, j); s, j = rvi(d, j)
            say(f'border at {x:g} {z:g} size {a:g} to {b:g} in {t} max {mx} warn {w} {s}')
        elif 91 <= pid <= 95:
            say(f'border change {pid} {d.hex()}')
        elif pid == 40:
            ev, v = struct.unpack('>Bf', d[:5])
            if ev in (1, 2, 7, 8, 13): say(f'game event {ev} {v:g}')
        elif pid == 47:
            self.chunks.append(struct.unpack('>ii', d[:8]))

def names(d, j, n):
    """The entry names of a registry packet (each: name, optional NBT)."""
    out = []
    for _ in range(n):
        s, j = rstr(d, j); out.append(s)
        if d[j]: j = nbt_end(d, j + 1)
        else: j += 1
    return out

def nbt_end(d, j):
    def payload(t, j):
        if t in (1,): return j + 1
        if t == 2: return j + 2
        if t in (3, 5): return j + 4
        if t in (4, 6): return j + 8
        if t == 8: return j + 2 + struct.unpack('>H', d[j:j+2])[0]
        if t in (7, 11, 12): return j + 4 + struct.unpack('>i', d[j:j+4])[0] * {7: 1, 11: 4, 12: 8}[t]
        if t == 9:
            et, n = d[j], struct.unpack('>i', d[j+1:j+5])[0]; j += 5
            for _ in range(n): j = payload(et, j)
            return j
        while d[j]:
            t2 = d[j]; j += 3 + struct.unpack('>H', d[j+1:j+3])[0]
            j = payload(t2, j)
        return j + 1
    return payload(d[j], j + 1)

def join(tag):
    c = Bot(tag)
    for _ in range(100):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(1.5)
    return c

def step(c, what, cmds, secs=2.0, near=None):
    print('==', what)
    c.lines.clear()
    for cmd in cmds:
        print('  >', cmd, '->', rcon.cmd(cmd))
    c.pump(secs)
    for l in c.lines: print('  ', l)
    if near is not None:
        have = [p for p in c.chunks if abs(p[0] - near[0]) <= 2 and abs(p[1] - near[1]) <= 2]
        print(f'   {len(set(have))} of 25 chunks around, at', ' '.join('%.2f' % v for v in c.pos))

DIMS = ['fl:sky', 'fl:deep/caves', 'fl:plain', 'fl:hell']
for cmd in ['gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'time set 6000', 'weather clear', f'op {NAME}']: rcon.cmd(cmd)
c = join('first')
print('== join'); [print('  ', l) for l in c.lines]
rcon.cmd(f'gamemode creative {NAME}'); c.pump(0.5)
for d in DIMS:
    step(c, f'to {d}', [f'execute in {d} run tp {NAME} 8.5 100 8.5'], 4.0, (0, 0))
step(c, 'from one to another that looks alike', [f'execute in fl:plain run tp {NAME} 8.5 100 8.5'], 3.0, (0, 0))
step(c, 'a border there only', ['execute in fl:plain run worldborder set 200', 'worldborder get', 'execute in fl:plain run worldborder get', f'execute as {NAME} at @s run worldborder center 10 10'])
step(c, 'another border from the console', ['worldborder set 500', 'worldborder set 59999968'])
step(c, 'to the overworld', [f'execute in overworld run tp {NAME} 8.5 100 8.5'], 3.0, (0, 0))
step(c, 'back: its border again', [f'execute in fl:plain run tp {NAME} 8.5 100 8.5'], 3.0, (0, 0))
step(c, 'rain', ['weather rain', 'execute in fl:sky run weather query', 'weather query'], 1.0)
step(c, 'clear', ['weather clear'], 1.0)
step(c, 'time', ['execute in fl:plain run time query day', 'execute in fl:hell run time query day', 'execute in fl:sky run time query day'], 0.5)
step(c, 'the world spawn', [f'execute in fl:plain run setworldspawn 20 -60 20 90 10', 'data get entity Packer Dimension', 'data get entity Packer Pos'])
step(c, 'to the Nether, then die', [f'execute in fl:hell run tp {NAME} 8.5 60 8.5', f'gamemode survival {NAME}'], 2.0, (0, 0))
step(c, 'die', [f'kill {NAME}'], 1.0)
c.send(12, vi(0))
step(c, 'respawned at the world spawn', [], 3.0, (1, 1))
step(c, 'where', ['data get entity Packer Dimension', 'data get entity Packer Pos', 'data get entity Packer LastDeathLocation'], 0.2)
step(c, 'a spawn point of its own', [f'execute in fl:sky run spawnpoint {NAME} 8 150 8 30 0', f'execute in fl:sky run forceload add 0 0', f'execute in fl:sky run fill 7 149 7 9 149 9 stone', 'data get entity Packer respawn', f'kill {NAME}'], 1.0)
c.send(12, vi(0))
step(c, 'respawned there', [], 3.0, (0, 0))
rcon.cmd(f'gamemode creative {NAME}'); c.pump(0.5)
c.sock.close(); time.sleep(1.5)
c = join('second')
print('== join again, still there'); [print('  ', l) for l in c.lines]
step(c, 'errors', ['execute in fl:gone run seed', 'execute in fl:sky run seed', 'execute in fl:deep/caves run forceload query', 'execute in fl:sky run forceload query', 'execute if dimension fl:sky run seed',
     f'execute as {NAME} at @s if dimension fl:sky run seed', 'execute in fl:sky run locate biome desert', 'execute in fl:plain run locate structure village_plains', 'execute in fl:sky positioned 8 400 8 run setblock ~ ~ ~ stone', 'execute in fl:hell positioned 8 200 8 run setblock ~ ~ ~ stone'], 0.3)
for cmd in ['execute in overworld run setworldspawn 0 -60 0 0 0', 'execute in fl:plain run worldborder set 59999968', 'execute in fl:plain run worldborder center 0 0', 'execute in fl:sky run forceload remove all', 'execute in fl:deep/caves run forceload remove all']: rcon.cmd(cmd)
