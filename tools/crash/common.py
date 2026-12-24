# What the crash tests share: a server in a folder of its own, a data pack and a plugin that write one number
# everywhere a world keeps something, and the look at what is left of it.
#
# Every test:  python3 tools/crash/<test>.py <flint binary> <work folder> <base port> <rounds> ... [seed]
# The work folder is made anew. Java players join at the base port, RCON is one above it, Bedrock two.
# The plugin has to be built once:
#   cd tools/crash/ledger && cargo build --release --target wasm32-wasip2
# FLINT_CACHE: a folder with Mojang's files (`cache` of a server that ran before), to spare the download.
import json, os, random, re, shutil, signal, socket, struct, subprocess, sys, threading, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import files
from bot import Bot, names

BIN, WORK, PORT, ROUNDS = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
REST = sys.argv[5:]
rnd = random.Random(int(REST[-1]) if REST and REST[-1].isdigit() else 1)
RC = PORT + 1
W = f'{WORK}/world'
CONF = f'''
online_mode = false
gamemode = "creative"
world = "world"
level_type = "normal"
seed = "crash"
fit_to_machine = false
view_distance = 6
simulation_distance = 4
max_players = 50
allow_flight = true
[java]
bind = "127.0.0.1:{PORT}"
lan_visibility = false
[bedrock]
bind = "127.0.0.1:{PORT+2}"
nethernet = false
lan_visibility = false
[rcon]
enabled = true
bind = "127.0.0.1:{RC}"
password = "x"
[history]
enabled = true
'''
# (dimension, chunk): each has two barrels, two markers and a lamp, that all say the same number.
SPOTS = [('overworld', c) for c in ((0, 0), (1, 0), (40, 3), (-20, -33), (31, 31), (32, 32))] + [('the_nether', c) for c in ((2, 2), (-1, 5))] + [('the_end', c) for c in ((9, 9), (-9, 4))]
BIG = 4  # the spot whose chunk grows beyond what a region file holds of one, now and then

def rcon_open(tries=1):
    s = socket.create_connection(('127.0.0.1', RC), 20)
    ask(s, 'x', 3); return s
def ask(s, text, ty=2):
    b = struct.pack('<ii', 7, ty) + text.encode() + b'\0\0'
    s.sendall(struct.pack('<i', len(b)) + b)
    def rd(n):
        o = b''
        while len(o) < n:
            d = s.recv(n - len(o))
            if not d: raise EOFError
            o += d
        return o
    n = struct.unpack('<i', rd(4))[0]
    return rd(n)[8:-2].decode()

def folder(view=6, simulation=4):
    """All a server needs, in the work folder."""
    os.makedirs(f'{WORK}/plugins', exist_ok=True)
    with open(f'{WORK}/flint.toml', 'w') as f: f.write(CONF.replace('view_distance = 6', f'view_distance = {view}').replace('simulation_distance = 4', f'simulation_distance = {simulation}'))
    shutil.copy(f'{HERE}/ledger/target/wasm32-wasip2/release/ledger.wasm', f'{WORK}/plugins')
    if os.environ.get('FLINT_CACHE') and not os.path.exists(f'{WORK}/cache'): os.symlink(os.path.abspath(os.environ['FLINT_CACHE']), f'{WORK}/cache')

def pack():
    f = f'{W}/datapacks/ct/data/ct/function'
    os.makedirs(f, exist_ok=True)
    json.dump({'pack': {'description': 'x', 'min_format': 100, 'max_format': 120}}, open(f'{W}/datapacks/ct/pack.mcmeta', 'w'))
    setup, step = [], []
    for i, (d, (x, z)) in enumerate(SPOTS):
        X, Z = x * 16, z * 16
        setup += [f'execute in {d} run {c}' for c in (f'forceload add {X} {Z}',)]
    second = ['gamerule random_tick_speed 0']
    for i, (d, (x, z)) in enumerate(SPOTS):
        X, Z = x * 16, z * 16
        r = f'execute in {d} run '
        second += [r + f'fill {X} 100 {Z} {X+15} 104 {Z+15} air', r + f'setblock {X+1} 100 {Z+1} barrel', r + f'setblock {X+14} 100 {Z+14} barrel', r + f'setblock {X+8} 100 {Z+8} barrel']
        second += [r + f'summon marker {X+4.5} 101 {Z+4.5} {{Tags:["ct","a{i}"]}}', r + f'summon marker {X+11.5} 101 {Z+11.5} {{Tags:["ct","b{i}"]}}']
        item = '[{Slot:0b,id:"minecraft:stone",count:1,components:{"minecraft:custom_data":{n:$(n)}}}]'
        step += ['$' + r + f'data modify block {X+1} 100 {Z+1} Items set value {item}', '$' + r + f'data modify block {X+14} 100 {Z+14} Items set value {item}']
        step += ['$' + r + f'setblock {X+7} 102 {Z+7} light[level=$(l)]']
        step += [r + f'data modify block {X+8} 100 {Z+8} Items set value [{{Slot:0b,id:"minecraft:stone",count:1}}]']
        step += [f'execute if score pad{i} ct matches {k} in {d} run data modify block {X+8} 100 {Z+8} Items[0].components."minecraft:custom_data".p set from storage ct:pads p{k}' for k in (range(1, 7) if i != BIG else (3, 6, 7))]
        step += [f'$data modify entity @e[type=marker,tag={t}{i},limit=1] data.n set value $(n)' for t in 'ab']
        step += [f'execute store result score pad{i} ct run random value 0..{7}']
    step += ['$scoreboard players set n ct $(n)', '$data modify storage ct:s n set value $(n)', '$bossbar set ct:b value $(n)', '$worldborder warning distance $(n)',
             '$item replace entity @a hotbar.0 with stone[custom_data={n:$(n)}]', '$item replace entity @a enderchest.0 with stone[custom_data={n:$(n)}]', '$xp set @a $(n) levels', '$ledger $(n)']
    # (Text that packs badly, in strings that are not too long.)
    junk = lambda n: '"' + ''.join(rnd.choices('abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-', k=n)) + '"'
    pads = [f'data modify storage ct:pads p{k} set value [{junk(n)}]' for k, n in ((1, 300), (2, 3000), (3, 9000), (4, 20000), (5, 40000), (6, 60000))]
    pads += [f'data modify storage ct:pads p7 set value []'] + [f'data modify storage ct:pads p7 append value {junk(60000)}' for _ in range(28)]
    second += ['scoreboard objectives add ct dummy', 'bossbar add ct:b "b"', 'bossbar set ct:b max 1000000'] + pads
    for n, l in (('setup', setup), ('second', second), ('step', step)):
        open(f'{f}/{n}.mcfunction', 'w').write('\n'.join(l) + '\n')

class Server:
    def __init__(self):
        self.log = open(f'{WORK}/log', 'ab'); self.log_at = self.log.tell()
        self.p = subprocess.Popen([BIN], cwd=WORK, stdin=subprocess.PIPE, stdout=self.log, stderr=subprocess.STDOUT, start_new_session=True, env=dict(os.environ, RUST_BACKTRACE='1'))
        end = time.time() + 30
        while True:
            try: self.rc = rcon_open(); break
            except OSError:
                if self.p.poll() is not None or time.time() > end: raise SystemExit(f'the server does not start: {self.said()[-3000:]}')
                time.sleep(0.01)
    def said(self):
        with open(f'{WORK}/log', 'rb') as f:
            f.seek(self.log_at); return f.read().decode('utf-8', 'replace')
    def pids(self):
        """All processes of this server that are left."""
        out = []
        for p in os.listdir('/proc'):
            if p.isdigit():
                try:
                    if os.readlink(f'/proc/{p}/cwd') == WORK and open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()[0] != 'Z': out.append(int(p))
                except OSError: pass
        return sorted(out)
    def kill(self):
        for _ in range(100):
            ps = self.pids()
            if not ps: break
            for p in ps:
                try: os.kill(p, signal.SIGKILL)
                except ProcessLookupError: pass
            time.sleep(0.005)
        self.p.wait()

faults = []
def fault(round_, what):
    faults.append((round_, what)); print(f'  FAULT round {round_}: {what}', flush=True)

def num(s):
    m = re.search(r'(?:data: |has )(-?\d+)', s); return int(m.group(1)) if m else None

def settle(rc):
    """Until the forced chunks and their markers are there, or ought to be."""
    end = time.time() + 5
    while time.time() < end:
        if f'{2 * len(SPOTS)}' in ask(rc, 'execute if entity @e[type=marker,tag=ct]') and all('Test passed' in ask(rc, f'execute in {d} if block {x*16+1} 100 {z*16+1} barrel') for d, (x, z) in SPOTS): return
        time.sleep(0.05)

def inspect(rc, lo, hi, r, players, plugin=True):
    """All that the world says of the number now: between lo and hi, and one number a chunk."""
    seen = {}
    def is_(what, v):
        seen[what] = v
        if v is None or not lo <= v <= hi: fault(r, f'{what} says {v}, not {lo} to {hi}')
    for i, (d, (x, z)) in enumerate(SPOTS):
        X, Z = x * 16, z * 16
        at = [num(ask(rc, f'execute in {d} run data get block {a} 100 {b} Items[0].components."minecraft:custom_data".n')) for a, b in ((X+1, Z+1), (X+14, Z+14))]
        is_(f'{d} {x} {z}', at[0])
        if at[0] != at[1]: fault(r, f'chunk {d} {x} {z} is of two times: {at}')
        elif at[0] and 'Test passed' not in ask(rc, f'execute in {d} if block {X+7} 102 {Z+7} light[level={at[0] % 16}]'): fault(r, f'chunk {d} {x} {z}: the lamp is of another time')
        got = [num(ask(rc, f'data get entity @e[type=marker,tag={t}{i},limit=1] data.n')) for t in 'ab']
        is_(f'markers of {d} {x} {z}', got[0])
        if got[0] != got[1]: fault(r, f'markers of {d} {x} {z} are of two times: {got}')
    n = ask(rc, 'execute if entity @e[type=marker,tag=ct]')
    if f'{2 * len(SPOTS)}' not in n: fault(r, f'markers: {n}')
    is_('score', num(ask(rc, 'scoreboard players get n ct')))
    is_('storage', num(ask(rc, 'data get storage ct:s n').replace('contents: ', 'data: ')))
    m = re.search(r'value of (\d+)', ask(rc, 'bossbar get ct:b value')); is_('bossbar', int(m.group(1)) if m else None)
    if not plugin: return seen
    a = ask(rc, 'ledger'); v = [int(q) for q in re.findall(r'-?\d+', a)] if a.startswith('storage') else []
    if len(v) != 8: fault(r, f'plugin: {a}')
    else:
        # (Its store is written every 30 seconds.)
        if v[0] > hi or v[1]: fault(r, f'plugin storage: {a}')
        if not (lo <= v[2] <= hi and v[2] == v[3] == v[4]): fault(r, f'plugin database, {lo} to {hi}: {a}')
        if v[6] != v[7] or not any((q % 64) + 1 == v[6] for q in range(lo, hi + 1)): fault(r, f'plugin stash, {lo} to {hi}: {a}')
    return seen

def flint(*args):
    r = subprocess.run([BIN, *args], cwd=WORK, capture_output=True, text=True, timeout=120)
    return r.returncode, r.stdout + r.stderr

def step(rc, n):
    """Everything says n from now on."""
    return ask(rc, f'function ct:step {{n:{n},l:{n % 16}}}')

def begin():
    """A new world in which everything says 1, and is saved."""
    pack(); s = Server()
    ask(s.rc, 'function ct:setup'); time.sleep(4)
    ask(s.rc, 'function ct:second'); time.sleep(0.5)
    step(s.rc, 1); ask(s.rc, 'save-all')
    return s

def log_faults(s, r):
    for l in s.said().split('\n'):
        if re.search(r'panick|ERROR|WARN|unreadable', l) and not re.search(r'offline mode|Update failed|no password|the one before it is used|cannot take over from the running|the new version gave up while starting', l): fault(r, f'log: {l}')

known = {}
def look(r, why=''):
    """The files as they lie there: whole, and no chunk of before is missing."""
    bad, chunks, _ = files.check(W, f'{WORK}/plugins')
    for b in bad: fault(r, f'files{why}: {b}')
    for f, all_ in chunks.items():
        gone = known.get(f, set()) - set(all_)
        if gone: fault(r, f'{f}: {len(gone)} chunks are gone: {sorted(gone)[:5]}')
        known[f] = set(all_)

def came_back(rc, r, p, lo, hi):
    """A player has what they had at some number, all of it."""
    a = ask(rc, f'data get entity {p} Inventory[{{Slot:0b}}].components."minecraft:custom_data".n'), ask(rc, f'xp query {p} levels'), ask(rc, f'data get entity {p} EnderItems[0].components."minecraft:custom_data".n')
    v = [num(q) for q in a]
    if len(set(v)) != 1 or v[0] is None or not lo <= v[0] <= hi: fault(r, f'player {p} came back with {v}, not {lo} to {hi}: {a}')

def join(r, n):
    try: bots = [Bot(p, PORT) for p in names(n)]
    except OSError as e: fault(r, f'cannot join: {e}'); return []
    end = time.time() + 5
    while time.time() < end and any(b.state != 'play' or not b.pos for b in bots) and not any(b.gone for b in bots): time.sleep(0.02)
    for b in bots:
        if b.gone or not b.pos: fault(r, f'{b.name} did not get in: {b.gone} {getattr(b, "kick", "")}')
    return bots

def restores(die):
    """The server dies, by `die`, while a world is taken back to a backup."""
    s = begin(); os.sync(); n = sure = 1; tally = {'back': 0, 'as it was': 0, 'older files used': 0}
    for r in range(1, ROUNDS + 1):
        bots = join(r, 3)
        n += 1; then = n; step(s.rc, n); ask(s.rc, 'backup now')
        k, end = None, time.time() + 20
        while k is None and time.time() < end:
            m = re.search(r'#(\d+)', ask(s.rc, 'backup list')); k = int(m.group(1)) if m and int(m.group(1)) != tally.get('last') else None; time.sleep(.05)
        if k is None: fault(r, 'no backup: ' + ask(s.rc, 'backup list')); break
        for _ in range(rnd.randint(1, 5)): n += 1; step(s.rc, n)
        def go():
            try: said.append(ask(s.rc, f'backup restore {k} confirm'))
            except (OSError, EOFError, struct.error): pass
        said = []; t = threading.Thread(target=go); t.start()
        aim = rnd.random() < .5; end = time.time() + 3
        if aim:   # when the first of the small files is on the disk, with all the new names, and the others are not
            most = 0
            while time.time() < end:
                left = sum(f.endswith('.before') for d in ('players/data', 'data/minecraft') if os.path.isdir(f'{W}/{d}') for f in os.listdir(f'{W}/{d}'))
                if left < most: tally['aimed'] = tally.get('aimed', 0) + 1; break
                most = left
        else: time.sleep(rnd.choice([rnd.uniform(0, .6), rnd.uniform(0, 3)]))
        if not aim and rnd.random() < .4:   # one of the two dies a little earlier
            try: os.kill(rnd.choice(s.pids()), signal.SIGKILL)
            except (ProcessLookupError, IndexError): pass
            time.sleep(rnd.uniform(0, .5))
        die(s); t.join()
        for b in bots: b.stop = True
        log_faults(s, r); known.clear(); look(r)
        old = s.said(); s = Server(); settle(s.rc)
        # (After a power cut the log may not know it any more.)
        d, (x, z) = SPOTS[0]
        says = [ask(s.rc, q) for q in ('scoreboard players get n ct', 'data get entity @e[type=marker,tag=a0,limit=1] data.n', f'execute in {d} run data get block {x*16+1} 100 {z*16+1} Items[0].components."minecraft:custom_data".n')]
        back = f'as it was in backup {k}' in old + s.said() or all(num(a) == then for a in says)
        tally['back' if back else 'as it was'] += 1
        # (What was not saved yet when it died is lost, as ever.)
        inspect(s.rc, then if back else sure, then if back else n, r, [], plugin=False)
        bots = join(r, 3); [came_back(s.rc, r, b.name, 1, n) for b in bots]
        for b in bots: b.stop = True
        tally['older files used'] += s.said().count('did not reach the disk before')
        n += 1; step(s.rc, n); ask(s.rc, 'save-all'); sure = n
        m = re.search(r'#(\d+)', ask(s.rc, 'backup list')); tally['last'] = int(m.group(1)) if m else None
        if r % 10 == 0: print(f'round {r}: {tally}, faults {len(faults)}', flush=True)
    s.kill(); s.log.close(); print(tally)

def verdict(r, more=''):
    print(f'rounds {r}{more}, faults {len(faults)}')
    sys.exit(bool(faults))
