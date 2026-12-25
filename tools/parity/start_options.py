#!/usr/bin/env python3
"""What vanilla's server does with the options it is started with, and what Flint does.

  start_options.py WORK_DIR SERVER_JAR FLINT_BINARY REPORTS [OLD_WORLD] [ONLY]

Both are started with each option (`--port`, `--world`, `--universe`, `--initSettings`, `--pidFile`, `--bonusChest`,
`--demo`, and some that are wrong), and what comes of it is told where it differs. With OLD_WORLD (the folder of a world
an older game made) both also run `--forceUpgrade`, `--eraseCache` and `--recreateRegionFiles` on a copy of it, and
their region files are compared chunk by chunk. ONLY names one of the parts below (`refused`, `demo`...).
JAVA names the java to use, BASE the first of four ports.
"""
import atexit
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
import time
import zlib

sys.path[:0] = [os.path.dirname(os.path.abspath(__file__)), os.path.dirname(os.path.dirname(os.path.abspath(__file__)))]
import javabot
import typed_fuzz as tf
from vanilla_run import Rcon, nbt

BASE = int(os.environ.get('BASE', 28470))
SIDES = ('vanilla', 'flint')
VANILLA = """online-mode=false
server-port={0}
white-list=false
enable-rcon=true
rcon.port={1}
rcon.password=parity
level-type=minecraft\\:{2}
generate-structures=false
level-seed=12345
view-distance=5
simulation-distance=5
spawn-protection=0
pause-when-empty-seconds=0
"""
FLINT = """online_mode = false
level_type = "{2}"
generate_structures = false
fit_to_machine = false
seed = "12345"
view_distance = 5
simulation_distance = 5
spawn_protection = 0
pause_when_empty_seconds = 0
[java]
bind = "127.0.0.1:{0}"
[bedrock]
enabled = false
[rcon]
enabled = true
bind = "127.0.0.1:{1}"
password = "parity"
"""


class Server:
    """One of the two in a folder of its own, with these options."""

    def __init__(self, side, name, args, level='flat', world=None, files=True):
        self.side, self.args = side, args
        self.game, self.rcon = (BASE, BASE + 1) if side == 'vanilla' else (BASE + 2, BASE + 3)
        self.dir = f'{work}/{name}/{side}'
        shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(self.dir)
        if world:
            # (Without its forced chunks, or both would load land and save it.)
            shutil.copytree(world, self.dir + '/world', ignore=shutil.ignore_patterns('chunks.dat', 'chunk_tickets.dat'))
        if side == 'vanilla':
            for part in ('libraries', 'versions'):
                os.symlink(os.path.join(os.path.dirname(os.path.abspath(jar)), part), f'{self.dir}/{part}')
            with open(self.dir + '/eula.txt', 'w') as f: f.write('eula=true')
        if files:
            with open(self.dir + ('/server.properties' if side == 'vanilla' else '/flint.toml'), 'w') as f:
                f.write((VANILLA if side == 'vanilla' else FLINT).format(self.game, self.rcon, level))
        self.p = None

    def start(self):
        cmd = [os.environ.get('JAVA', 'java'), '-Xmx1500M', '-jar', os.path.abspath(jar), '--nogui'] if self.side == 'vanilla' else [os.path.abspath(flint)]
        self.log = open(self.dir + '.log', 'wb')
        self.p = subprocess.Popen(cmd + self.args, cwd=self.dir, stdin=subprocess.PIPE, stdout=self.log, stderr=subprocess.STDOUT,
                                  env={**os.environ, 'FLINT_SERVER_JAR': os.path.abspath(jar)})
        atexit.register(lambda p=self.p: p.poll() is None and p.kill())
        return self

    def ends(self, secs=60):
        """How it ended (None: it did not), and what it said."""
        try:
            code = self.p.wait(secs)
        except subprocess.TimeoutExpired:
            code = None
        return code, self.said()

    def said(self):
        with open(self.dir + '.log', errors='replace') as f:
            return [l for l in f.read().splitlines() if l and not l.startswith(('WARNING:', 'Picked up'))]

    def ask(self, *commands):
        for _ in range(900):
            try:
                r = Rcon(self.rcon, 'parity')
                break
            except (OSError, RuntimeError):
                if self.p.poll() is not None:
                    raise SystemExit(f'{self.side} ended: ' + '\n'.join(self.said()[-8:]))
                time.sleep(0.1)
        return [r.cmd(c) for c in commands]

    def stop(self):
        self.ask('stop')
        self.p.wait(60)


def both(name, args, **more):
    out = [Server(s, name, args, **more) for s in SIDES]
    return [s.start() for s in out]


def tell(what, v, f):
    print(f'{"same     " if v == f else "DIFFERENT"} {what}: {v!r}' + ('' if v == f else f'\n          flint: {f!r}'), flush=True)


# ------------------------------------------------------------------ the parts

def refused():
    """Options that are wrong: both end, and say why."""
    for i, args in enumerate((['--nonsense'], ['--port', 'abc'], ['--port'], ['--w'], ['--e'], ['--demo=1'], ['--re'], ['-port', '70000'], ['--help'], ['word'])):
        servers = both(f'refused{i}', args, files=False)
        pair = [s.ends(15) for s in servers]
        for s in servers:
            s.p.kill(), s.p.wait()
        for (code, said), side in zip(pair, SIDES):
            print(f'{" ".join(args):16} {side:8} ends with {code}: {" / ".join(said[-3:])[-230:]}', flush=True)


def places():
    """--port, --world, --universe, --pidFile, --initSettings."""
    pair = [Server(s, 'init', ['--initSettings'], files=False).start() for s in SIDES]
    tell('--initSettings ends with', *[s.ends()[0] for s in pair])
    print('  files:', *[sorted(set(os.listdir(s.dir)) - {'libraries', 'versions'}) for s in pair])
    found = []
    for side in SIDES:  # (One after the other: it is the same port.)
        s = Server(side, 'places', ['--port', str(BASE + 9), '--universe', 'all/worlds', '--world=other', '--pidFile', 'this.pid']).start()
        s.ask('list')
        b = tf.join(BASE + 9, ('Ann',))[0]
        pid = open(s.dir + '/this.pid').read()
        found.append((bool(b.pos), pid == str(s.p.pid), os.path.exists(s.dir + '/all/worlds/other/level.dat'), os.path.exists(s.dir + '/world')))
        b.sock.close()
        s.stop()
    tell('port answers, pid, folder of the world, none beside it', *found)


def chest():
    """--bonusChest: a chest, its torches, and what the world's settings say."""
    pair = both('chest', ['--bonusChest'], level='normal')
    found = []
    for s in pair:
        s.ask('list')
    for s in pair:
        time.sleep(1)
        x, y, z = map(int, re.findall(r'-?\d+', s.ask('forceload query')[0] and spawn(s))[:3])
        s.ask(f'forceload add {x - 16} {z - 16} {x + 16} {z + 16}')
        time.sleep(3)
        area = f'{x & -16} {y - 60} {z & -16} {x | 15} {y + 60} {z | 15}'
        found.append([s.ask(f'fill {area} minecraft:{to} replace minecraft:{what}')[0] for what, to in (('chest', 'stone'), ('torch', 'air'))])
        s.stop()
    tell('chests and torches', *found)


def spawn(s):
    """The world's spawn point, from level.dat."""
    s.ask('save-all flush')
    import gzip
    b = gzip.open(s.dir + '/world/level.dat').read()
    data = nbt(b, 3, 10)[0]['Data']
    p = data['spawn']['pos']
    return ' '.join(map(str, p))


def demo():
    """--demo: what a player is told in its five days, and what is left to them after."""
    told = []
    for side in SIDES:  # (The first day goes by while one waits for the other.)
        s = Server(side, 'demo', ['--demo'], level='flat').start()
        s.ask('gamerule spawn_mobs false', 'gamerule respawn_radius 0')
        b = tf.join(s.game, ('Ann',))[0]
        time.sleep(2.5)
        s.ask('gamemode creative Ann')
        for _ in range(130):
            s.ask('tick sprint 1000')
            while 'sprint' in s.ask('tick query')[0].lower():
                time.sleep(0.05)
            if int(re.findall(r'\d+', s.ask('time query gametime')[0])[-1]) > 121_500:
                break
        n = len(b.log)
        x, y, z = (int(v // 1) for v in b.pos[:3])
        pos = ((x & 0x3ffffff) << 38 | (z & 0x3ffffff) << 12 | (y - 1) & 0xfff).to_bytes(8, 'big')
        b.send(b.sb['player_action'], javabot.vi(0) + pos + b'\1' + javabot.vi(77))
        time.sleep(1)
        after = [(k, v) for _, k, v in b.log[n:] if k in ('system_chat', 'block_update', 'block_changed_ack')]
        still = s.ask(f'execute if block {x} {y - 1} {z} grass_block')[0]
        told.append(([(k, v) for _, k, v in b.log[:n] if k == 'game_event' and str(v).startswith('\\x05') or k == 'system_chat' and 'demo' in str(v)], after, still))
        b.sock.close()
        s.stop()
    for what, v, f in zip(('events and chat', 'a block dug after the end', 'the block'), *told):
        tell(what, v, f)


def upgrade():
    """--forceUpgrade and its two kin on copies of an old world."""
    if not old:
        return print('(no old world was named)')
    for i, args in enumerate((['--forceUpgrade'], ['--forceUpgrade', '--eraseCache'], ['--recreateRegionFiles'])):
        pair = both(f'upgrade{i}', args, world=old, level='normal')
        for s in pair:
            s.ask('list')
        for s in pair:
            s.stop()
        v, f = (chunks(s.dir + '/world') for s in pair)
        tell(f'{" ".join(args)}: chunks', len(v), len(f))
        # (Vanilla forgets the last chunk of some folders.)
        print('  left as they were by vanilla:', [k for k in sorted(v) if v[k].get('DataVersion') != f.get(k, v[k]).get('DataVersion')])
        wrong = {}
        for k in sorted(k for k in set(v) & set(f) if v[k].get('DataVersion') == f[k].get('DataVersion')):
            for path in differ(v[k], f[k]):
                wrong.setdefault((k[0], path), []).append(k)
        for (folder, path), at in sorted(wrong.items(), key=lambda w: -len(w[1]))[:25]:
            v1, f1 = (dig(w[at[0]], path) for w in (v, f))
            print(f'  {len(at):5} {folder} {path} e.g. {at[0][1:]}: {str(v1)[:90]!r} / {str(f1)[:90]!r}')


def chunks(world):
    out = {}
    for d, _, files in os.walk(world + '/dimensions'):
        if os.path.basename(d) in ('region', 'entities', 'poi'):
            for name in files:
                if name.endswith('.mca'):
                    for at, c in read_region(os.path.join(d, name)):
                        out[(os.path.relpath(d, world + '/dimensions'), name, *at)] = c
    return out


def read_region(path):
    """((x, z), tree) of each chunk in a region file."""
    with open(path, 'rb') as f:
        b = f.read()
    for i in range(1024 if len(b) >= 8192 else 0):
        at = struct.unpack_from('>I', b, i * 4)[0] >> 8
        if at:
            n, how = struct.unpack_from('>IB', b, at * 4096)
            raw = b[at * 4096 + 5:at * 4096 + 4 + n]
            yield (i % 32, i // 32), nbt(zlib.decompress(raw) if how == 2 else raw, 3, 10)[0]


def differ(a, b, path=''):
    """The places (list places as *) where two trees differ."""
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                if not nothing(a.get(k, b.get(k))):
                    yield f'{path}/{k}'
            else:
                yield from differ(a[k], b[k], f'{path}/{k}')
    elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b) and a and isinstance(a[0], dict):
        seen = set()
        for x, y in zip(a, b):
            for p in differ(x, y, path + '/*'):
                if p not in seen:
                    seen.add(p)
                    yield p
    elif a != b:
        yield path


def nothing(v):
    """Whether a field says as much as none (0, an empty list, places without items)."""
    return not v or isinstance(v, list) and not any(v)


def dig(tree, path):
    for p in path.split('/')[1:]:
        if p == '*':
            return '...'
        tree = tree.get(p, 'nothing') if isinstance(tree, dict) else tree
    return tree


if __name__ == '__main__':
    work, jar, flint, reports = sys.argv[1:5]
    old = sys.argv[5] if len(sys.argv) > 5 and os.path.isdir(sys.argv[5]) else None
    only = [a for a in sys.argv[5:] if a in globals()]
    packets = json.load(open(reports + '/packets.json'))['play']
    tf.Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    tf.Bot.sb = {k.removeprefix('minecraft:'): v['protocol_id'] for k, v in packets['serverbound'].items()}
    for r, v in json.load(open(reports + '/registries.json')).items():
        tf.Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    threading.excepthook = lambda what: None  # (of a bot that has left)
    for part in (refused, places, chest, demo, upgrade):
        if not only or part.__name__ in only:
            print(f'--- {part.__name__}: {part.__doc__.splitlines()[0]}', flush=True)
            part()
