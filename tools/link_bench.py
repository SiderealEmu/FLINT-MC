#!/usr/bin/env python3
"""What a bad connection makes of a server: one player joins over a line that is slow, far away
or loses packets, and looks at how long the world takes to load and how late everything else
comes meanwhile.

    link_bench.py OUT SERVER_BINARY[=LABEL] ... [--links a,b] [--players java,bedrock,raknet] [--rounds N] [--secs N] [--visits N]

Linux and root only (network namespaces and /dev/net/tun). Needs, once:

    cd tools/bench && cargo build --release --features badlink
    cd tools/nethernet_bot && go build -o nethernet_bot .
    (LINK_PACKS=0: a Bedrock player who has the server's resource packs from an earlier visit)

Every binary gets a server with the same world (normal terrain, made beforehand), one at a time
and in turns. Its console says the time 20 times a second; the player notes how old each of those
lines is when it comes. Columns: seconds until the chunks near the player (50) and all of them
were there; the age of the lines in ms while chunks were still coming (median, 95th percentile,
worst) and afterwards; MB sent down, and packets lost on purpose / dropped by the line's full
buffer. With --visits the player comes back so many times over each line: what the server
remembers of a line shows from the second time on. OUT/flint.toml is used as the server's settings if it exists; OUT/cache as its cache.
"""
import argparse, itertools, json, os, re, shutil, signal, socket, statistics, struct, subprocess, sys, threading, time, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
BADLINK, BOT = HERE + '/bench/target/release/badlink', HERE + '/nethernet_bot/nethernet_bot'
VIEW = 16
# How long the client's game takes at the end of the configuration, in seconds (about 0.3 on a PC).
BUSY = float(os.environ.get('LINK_BUSY', '0'))
# Each round loses other packets; LINK_SEED is where they begin. (Loss at the very start can halve a
# connection's speed for seconds: take many rounds. LINK_NS=x lets several benches run side by side.)
SEED = int(os.environ.get('LINK_SEED', '1'))
NS = os.environ.get('LINK_NS', '')
NSA, NSB = 'linka' + NS, 'linkb' + NS

# The lines, both ways the same delay and loss. `queue` is how long a full buffer takes to empty.
LINKS = {
    'free': '',
    'home': 'down=50000 up=10000 delay=15 queue=100',
    'wifi': 'down=50000 up=10000 delay=20 jitter=5 loss=1 queue=100',
    'mobile': 'down=20000 up=5000 delay=40 jitter=10 loss=2 burst=2 queue=300',
    'slow': 'down=4000 up=1000 delay=25 queue=300',
    'far': 'down=50000 up=10000 delay=125 loss=0.5 queue=200',
}

sys.path.insert(0, HERE)
import javabot
from javabot import rvi, st, vi


class Java(javabot.Client):
    """A client that asks for VIEW chunks and confirms the batches they come in."""

    def __init__(self, host, port, name='LinkBot'):
        if os.environ.get('LINK_NEW'):  # (someone the server has not seen)
            name = f'New{time.time_ns() // 1000 % 10**9}'
        javabot.HOST, javabot.PORT = host, port
        self.t0 = time.time()
        self.chunks, self.lines, self.spawn = [], [], None
        super().__init__(name, '/tmp/linkbot')
        self.sock.settimeout(0.02)

    def on_packet(self, pid, data):
        was = self.state
        if was == 'config' and pid == 3:
            time.sleep(BUSY)  # (the game reads its registries)
        if was == 'play':
            now = time.time()
            if pid == 47:
                self.chunks.append((now - self.t0) * 1000)
            elif pid not in (12, 46, 51, 74):
                m = len(data) < 300 and re.search(rb'T(\d{15,});', data)
                if m:
                    self.lines.append(((now - self.t0) * 1000, now * 1000 - int(m[1]) / 1000))
                return
        super().on_packet(pid, data)
        if was == 'login' and self.state == 'config':
            self.send(0, st('en_us') + bytes([VIEW]) + vi(0) + b'\1\x7f' + vi(1) + b'\0\1' + vi(0))
        if self.spawn is None and self.pos:
            self.spawn = (time.time() - self.t0) * 1000
            self.send(44)

    def run(self, secs):
        end = self.t0 + secs
        buf = bytearray()
        while time.time() < end:
            try:
                d = self.sock.recv(1 << 18)
                if not d:
                    raise EOFError
                buf += d
            except socket.timeout:
                continue
            at = 0
            while True:
                try:
                    ln, i = rvi(buf, at)
                except IndexError:
                    break
                if len(buf) - i < ln:
                    break
                f = bytes(buf[i:i + ln]); at = i + ln
                if self.comp >= 0:
                    dl, j = rvi(f, 0); f = f[j:]
                    if dl:
                        f = zlib.decompress(f)
                pid, j = rvi(f, 0)
                self.on_packet(pid, f[j:])
            del buf[:at]
        self.sock.close()
        return {'spawn': self.spawn, 'chunks': self.chunks, 'lines': self.lines}


class Server:
    """The binary in the namespace `linka`, saying the time while `talk` is set."""

    def __init__(self, binary, where):
        self.log = open(where + '/server.log', 'wb')
        self.p = subprocess.Popen(['ip', 'netns', 'exec', NSA, binary], cwd=where, stdin=subprocess.PIPE, stdout=self.log, stderr=self.log)
        for _ in range(300):
            time.sleep(0.1)
            if b'eady' in open(where + '/server.log', 'rb').read():
                break
        self.talk = True
        threading.Thread(target=self.say, daemon=True).start()

    def say(self):
        t = time.time()
        while self.talk:
            try:
                self.p.stdin.write(b'say T%d;\n' % (time.time() * 1e6)); self.p.stdin.flush()
            except OSError:
                return
            t = max(t + 0.05, time.time())
            time.sleep(max(0, t - time.time()))

    def stop(self):
        self.talk = False
        self.p.send_signal(signal.SIGTERM)
        self.p.wait(30)


def settings(out):
    path = out + '/flint.toml'
    if not os.path.exists(path):
        sys.exit(f'{path} is missing: start the server once in an empty folder and take its flint.toml')
    s = open(path).read()
    for k, v in {'online_mode': 'false', 'level_type': '"normal"', 'seed': '"12345"', 'gamemode': '"creative"', 'view_distance': str(VIEW)}.items():
        s = re.sub(rf'(?m)^{k} *=.*', f'{k} = {v}', s, count=1)
    # (Whole chunks, as other servers send.)
    s = re.sub(r'(?ms)^(\[far_terrain\]\n.*?)^enabled *=.*?$', r'\1enabled = false', s, count=1)
    return s


def play(kind, out, secs):
    if kind == 'java':
        cmd = [sys.executable, os.path.abspath(__file__), '--java-player', str(secs)]
    else:
        cmd = [BOT, 'link', {'bedrock': 'http://10.9.0.1:19132', 'raknet': 'raknet:10.9.0.1:19132'}[kind], str(secs)]
    r = subprocess.run(['ip', 'netns', 'exec', NSB] + cmd, capture_output=True, text=True, timeout=secs + 90)
    for l in r.stdout.splitlines():
        if l.startswith('{'):
            return json.loads(l)
    return {'error': (r.stdout + r.stderr)[-300:]}


def one(server, kind, link, out, secs, seed=1):
    stats = out + '/link.json'
    b = subprocess.Popen([BADLINK, NSA, NSB, stats, f'seed={seed}'] + LINKS[link].split(), stdout=subprocess.PIPE)
    b.stdout.readline()
    r = play(kind, out, secs)
    time.sleep(0.6)
    r['link'] = json.load(open(stats))
    b.kill(); b.wait()
    time.sleep(1.5)
    return r


def pct(v, p):
    v = sorted(v)
    return v[min(len(v) - 1, int(len(v) * p))] if v else float('nan')


def summary(r):
    if 'error' in r or not r['chunks']:
        return None
    c = sorted(r['chunks'])
    lines = [(at, age) for at, age in r['lines'] if at > c[0]]
    during, after = [a for at, a in lines if at <= c[-1] + 200], [a for at, a in lines if at > c[-1] + 200]
    d = r['link']['down']
    return {'chunks': len(c), 'near_s': c[min(49, len(c) - 1)] / 1000, 'all_s': c[-1] / 1000, 'd50': pct(during, .5), 'd95': pct(during, .95), 'dmax': max(during, default=float('nan')),
            'a50': pct(after, .5), 'a95': pct(after, .95), 'a99': pct(after, .99), 'mb': d['bytes'] / 1e6, 'lost': d['lost'], 'full': d['full']}


def main():
    if sys.argv[1:2] == ['--java-player']:
        print(json.dumps(Java('10.9.0.1', 25565).run(float(sys.argv[2]))))
        return
    a = argparse.ArgumentParser()
    a.add_argument('out'); a.add_argument('servers', nargs='+')
    a.add_argument('--links', default='home,wifi,mobile,slow,far'); a.add_argument('--players', default='java,bedrock')
    a.add_argument('--rounds', type=int, default=2); a.add_argument('--secs', type=int, default=20); a.add_argument('--visits', type=int, default=1)
    a = a.parse_args()
    out = os.path.abspath(a.out)
    conf = settings(out)
    for ns in (NSA, NSB):
        subprocess.run(['ip', 'netns', 'del', ns], stderr=subprocess.DEVNULL)
        subprocess.run(['ip', 'netns', 'add', ns], check=True)
        subprocess.run(['ip', '-n', ns, 'link', 'set', 'lo', 'up'], check=True)
    servers = [s.split('=')[:2] if '=' in s else (s, os.path.basename(s)) for s in a.servers]
    raw = open(out + '/raw.jsonl', 'a')
    print(f"{'server':10} {'player':8} {'link':7} {'chunks':>6} {'near s':>7} {'all s':>7} | {'line age, loading':>21} | {'afterwards':>19} | {'MB':>6} lost/full")
    for n in range(a.rounds):
        for binary, label in servers if n % 2 == 0 else servers[::-1]:
            where = f'{out}/{label}'
            if not os.path.exists(where):
                os.makedirs(where)
                if os.path.exists(out + '/cache'):
                    os.symlink(out + '/cache', where + '/cache')
            open(where + '/flint.toml', 'w').write(conf)
            s = Server(os.path.abspath(binary), where)
            try:
                if n == 0:
                    one(s, 'java', 'free', out, 30)  # makes the world
                for link in a.links.split(','):
                    for kind, visit in itertools.product(a.players.split(','), range(a.visits)):
                        r = one(s, kind, link, out, a.secs * (2 if link == 'slow' else 1), SEED + n * a.visits + visit)
                        raw.write(json.dumps({'server': label, 'player': kind, 'line': link, 'round': n, 'visit': visit, **r}) + '\n'); raw.flush()
                        v = summary(r)
                        if not v:
                            print(f'{label:10} {kind:8} {link:7} {r.get("error", "no chunks")!r}', flush=True)
                            continue
                        print(f"{label:10} {kind:8} {link:7} {v['chunks']:6} {v['near_s']:7.2f} {v['all_s']:7.2f} | {v['d50']:6.0f} {v['d95']:6.0f} {v['dmax']:7.0f} | {v['a50']:5.0f} {v['a95']:6.0f} {v['a99']:6.0f} | {v['mb']:6.2f} {v['lost']}/{v['full']}", flush=True)
            finally:
                s.stop()


if __name__ == '__main__':
    main()
