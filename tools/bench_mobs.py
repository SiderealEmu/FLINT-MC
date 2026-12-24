# How long a tick takes with many mobs around one player, with one thread and with more:
#   python3 tools/bench_mobs.py <flint binary> [<flint binary> ...] [--threads 1,2,4] [--only name,...]
# For each scene a flat world, one standing player (tools/bench) and `tick sprint`, which says
# how long the ticks took. Needs `cargo build --release` in tools/bench. The numbers are
# milliseconds a tick, the quickest of several sprints (the one least disturbed by other programs).
import os, re, shutil, socket, struct, subprocess, sys, tempfile, time

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
BENCH = os.path.join(ROOT, 'tools/bench/target/release/flint-bench')

def grid(kind, n, side, extra=''):
    k = int(n ** 0.5 + 0.999)
    for i in range(n):
        x, z = (i % k) * side / k - side / 2, (i // k) * side / k - side / 2
        yield f'summon {kind} {x:.2f} -60 {z:.2f} {{PersistenceRequired:1b{extra}}}'

SCENES = {
    # Animals on a meadow of 200 x 200 blocks.
    'pigs 2500': lambda: grid('pig', 2500, 200),
    'pigs 300': lambda: grid('pig', 300, 100),
    # A farm: 400 in 20 x 20 blocks, all shoving.
    'crowd 400': lambda: grid('cow', 400, 20),
    'mixed 1500': lambda: (c for i, k in enumerate(['cow', 'sheep', 'chicken', 'horse', 'wolf', 'cat', 'rabbit', 'fox', 'goat', 'llama']) for c in grid(k, 150, 180 - i)),
    'zombies 1000': lambda: grid('zombie', 1000, 160),
    'villagers 300': lambda: grid('villager', 300, 100),
    'few 10': lambda: grid('pig', 10, 30),
}

class Rcon:
    def __init__(self, port):
        self.s = socket.create_connection(('127.0.0.1', port)); self.s.settimeout(120)
        self.send(3, 'bench')
    def send(self, kind, body):
        b = struct.pack('<ii', 1, kind) + body.encode() + b'\0\0'
        self.s.sendall(struct.pack('<i', len(b)) + b)
        n = struct.unpack('<i', self.read(4))[0]
        return self.read(n)[8:-2].decode()
    def read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b
    def __call__(self, c): return self.send(2, c)

def run(binary, threads, scene, ticks=200):
    d = tempfile.mkdtemp(prefix='flint-bench-')
    port, rport = 25601, 25602
    open(os.path.join(d, 'flint.toml'), 'w').write(f'''online_mode = false
fit_to_machine = false
level_type = "flat"
generate_structures = false
seed = "1"
view_distance = 10
simulation_distance = 10
tick_threads = {threads}
gamemode = "creative"
[java]
bind = "127.0.0.1:{port}"
[bedrock]
enabled = false
[rcon]
enabled = true
bind = "127.0.0.1:{rport}"
password = "bench"
''')
    if os.path.isdir(os.path.join(ROOT, 'cache')):
        os.symlink(os.path.abspath(os.path.join(ROOT, 'cache')), os.path.join(d, 'cache'))
    log = open(os.path.join(d, 'log'), 'w+')
    server = subprocess.Popen([binary], cwd=d, stdout=log, stderr=log, stdin=subprocess.PIPE)
    bot = None
    try:
        for _ in range(600):
            try: r = Rcon(rport); break
            except OSError: time.sleep(0.1)
        for g in ['spawn_mobs false', 'mob_griefing false', 'mob_drops false', 'advance_time false', 'max_entity_cramming 0', 'respawn_radius 0']: r(f'gamerule {g}')
        r('difficulty hard'); r('time set midnight')
        bot = subprocess.Popen([BENCH, f'127.0.0.1:{port}', '1', '600', 'hover:3'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(3)
        r('tick freeze')
        for c in SCENES[scene](): r(c)
        r('tick unfreeze')
        time.sleep(1)
        got = []
        for _ in range(8):
            log.seek(0, 2); at = log.tell()
            r(f'tick sprint {ticks}')
            for _ in range(1200):
                log.seek(at); m = re.search(r'Sprint completed[^\n]*?([\d.]+) ms per tick', log.read())
                if m: got.append(float(m.group(1))); break
                time.sleep(0.05)
        if len(got) < 8:
            log.seek(0); print(log.read()[-1500:])
        return min(got[2:])
    finally:
        for p in (bot, server):
            if p: p.kill(); p.wait()
        shutil.rmtree(d, ignore_errors=True)

def main():
    args, threads, only = [], ['1', '0'], None
    it = iter(sys.argv[1:])
    for a in it:
        if a == '--threads': threads = next(it).split(',')
        elif a == '--only': only = next(it).split(',')
        else: args.append(os.path.abspath(a))
    heads = [f'{os.path.basename(b)} x{t}' for b in args for t in threads]
    print('| scene |' + ''.join(f' {h} |' for h in heads)); print('|---|' + '---:|' * len(heads))
    for scene in SCENES:
        if only and not any(o in scene for o in only): continue
        print(f'| {scene} |', end='', flush=True)
        for b in args:
            for t in threads: print(f' {run(b, t, scene)} |', end='', flush=True)
        print()

main()
