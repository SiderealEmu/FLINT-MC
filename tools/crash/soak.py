# Players of both editions live in a normal world for hours, and things happen to them. Once a minute what the server
# takes goes into <work folder>/usage.csv; what its log complains of is printed. Goes on in the world that is there.
#   soak.py <binary> <work folder> <base port> <seconds> [seed]
# UPDATES, BACKUPS: seconds between live updates and between backups. Bedrock players need `npm install
# --ignore-scripts` in tools/bedrock_tests.
from common import *
from bot import vi

SECS = ROUNDS; PACE = float(os.environ.get('PACE', 0.5))   # (seconds between two things that happen)
UPDATES = float(os.environ.get('UPDATES', 900)); BACKUPS = float(os.environ.get('BACKUPS', 600))
MOBS = 'zombie skeleton creeper spider enderman cow sheep villager bee wolf cat blaze ghast piglin slime witch iron_golem horse phantom allay warden breeze drowned guardian'.split()
class Life:
    def __init__(self, name): self.name, self.bot, self.joined, self.why = name, None, 0, {}
    def look(self):
        b = self.bot
        if b and not b.gone:
            b.events.clear(); b.sounds.clear()
            if getattr(b, 'health', 20) <= 0: b.send(12, vi(0)); b.health = 20
            return
        if b: k = f'{b.gone} {getattr(b, "kick", b"")!r}'[:160]; self.why[k] = self.why.get(k, 0) + 1
        try: self.bot = Bot(self.name, PORT); self.joined += 1; self.bot.speed = rnd.choice([0, 4, 10, 20])
        except OSError as e: self.why[str(e)] = self.why.get(str(e), 0) + 1; self.bot = None
def usage(pid):
    s = {l.split(':')[0]: int(l.split()[1]) for l in open(f'/proc/{pid}/smaps_rollup').read().split('\n')[1:] if l}
    st = open(f'/proc/{pid}/stat').read().rsplit(')', 1)[1].split()
    return s['Rss'] // 1024, s['Pss_Anon'] // 1024, (int(st[11]) + int(st[12])) / 100, int(st[17]), len(os.listdir(f'/proc/{pid}/fd'))
def stacks(s):
    """The game stands still: where all threads are goes into <work folder>/stacks.txt (needs gdb)."""
    print('no answer', flush=True)
    for p in s.pids():
        try: out = subprocess.run(['gdb', '-p', str(p), '-batch', '-ex', 'set width 0', '-ex', 'thread apply all bt 45'], capture_output=True, text=True).stdout
        except OSError: return
        with open(f'{WORK}/stacks.txt', 'a') as f: f.write(out)
def main_soak():
    if not os.path.exists(f'{W}/level.dat'): folder(view=10, simulation=8)
    s = Server()
    bed = subprocess.Popen(['node', f'{HERE}/../bedrock_tests/wander.js', str(PORT + 2), '3'], stdout=open(f'{WORK}/bed.log', 'ab'), stderr=subprocess.STDOUT)
    lives = [Life(f'ct_{i}') for i in range(6)]
    out = open(f'{WORK}/usage.csv', 'a'); t0 = time.time(); last = {'note': t0, 'up': t0, 'back': t0}; cpu = None; errors = 0; seen = s.log_at
    def do(*lines):
        r = None
        for l in lines:
            try: r = ask(s.rc, l)
            except (OSError, EOFError, struct.error) as e:
                if isinstance(e, TimeoutError): stacks(s)
                for _ in range(200):
                    try: s.rc = rcon_open(); break
                    except OSError: time.sleep(.05)
                else: raise SystemExit('nobody answers any more: ' + s.said()[-2000:])
        return r or ''
    do('gamerule keep_inventory true', 'gamerule max_command_sequence_length 1000000')
    n = 0
    while time.time() - t0 < SECS:
        for l in lives: l.look()
        p = rnd.choice([f'ct_{rnd.randrange(6)}', f'bed_{rnd.randrange(3)}']); k = rnd.randrange(22); n += 1
        near = f'execute as {p} at @s run '
        c = [near + f'summon {rnd.choice(MOBS)} ~{rnd.randint(-9, 9)} ~2 ~{rnd.randint(-9, 9)}', near + 'summon tnt ~5 ~ ~5 {fuse:60}', near + 'fill ~-3 ~8 ~-3 ~3 ~9 ~3 sand',
             f'tp {p} {rnd.randint(-3000, 3000)} 120 {rnd.randint(-3000, 3000)}', f'execute in the_nether run tp {p} {rnd.randint(-900, 900)} 80 {rnd.randint(-900, 900)}',
             f'execute in the_end run tp {p} {rnd.randint(-90, 90)} 80 {rnd.randint(-90, 90)}', f'execute in overworld run tp {p} {rnd.randint(-200, 200)} 150 {rnd.randint(-200, 200)}',
             f'gamemode {rnd.choice(["survival", "creative", "creative", "spectator"])} {p}', f'kill {p}', f'weather {rnd.choice(["clear", "rain", "thunder"])}', f'time add {rnd.randint(1000, 8000)}',
             near + 'fill ~4 ~4 ~4 ~6 ~4 ~6 water', near + 'fill ~-6 ~4 ~4 ~-6 ~4 ~4 lava', f'give {p} diamond_sword 1', f'effect give {p} regeneration 30', near + 'setblock ~2 ~ ~ chest{Items:[{Slot:0b,id:"diamond",count:9}]}',
             near + 'fill ~-8 ~-2 ~-8 ~8 ~6 ~8 fire replace air', near + 'place feature oak', near + 'summon lightning_bolt ~3 ~ ~3', near + 'fill ~ ~3 ~8 ~8 ~3 ~8 redstone_block', f'ledger {n}',
             near + 'kill @e[type=!player,distance=..60]'][k]
        do(c)
        for l in lives:
            if l.bot and rnd.random() < 0.02: l.bot.speed = rnd.choice([0, 4, 10, 20])
            if l.bot and rnd.random() < 0.004: l.bot.stop = True; l.bot.gone = 'left'
        now = time.time()
        if now - last['back'] > BACKUPS: last['back'] = now; do('backup now')
        if now - last['up'] > UPDATES:
            last['up'] = now; was = s.pids(); os.kill(max(was), signal.SIGHUP)
        if now - last['note'] >= 60:
            last['note'] = now; pid = max(s.pids()); u = usage(pid)
            tick = do('tick query'); m = re.search(r'Average time per tick: ([\d.]+)ms', tick); pc = re.findall(r'P\d+: ([\d.]+)', tick)
            on = do('list'); ent = do('execute if entity @e')
            row = [int(now - t0), pid, *u, m.group(1) if m else '?', '/'.join(pc), re.search(r'(\d+)', on).group(1) if re.search(r'(\d+)', on) else '?', (re.findall(r'\d+', ent) or ['0'])[-1], sum(l.joined for l in lives), len(s.pids())]
            out.write(','.join(map(str, row)) + '\n'); out.flush()
            with open(f'{WORK}/log', 'rb') as f:
                f.seek(seen); new_ = f.read(); seen += len(new_)
            for l in new_.decode('utf-8', 'replace').split('\n'):
                if re.search(r'panick|ERROR|WARN|unreadable|behind|slow', l) and not re.search(r'moved (wrongly|too quickly)|offline mode', l) and errors < 200: errors += 1; print(int(now - t0), l, flush=True)
        time.sleep(PACE)
    bed.kill()
    for l in lives:
        if l.bot: l.bot.stop = True
        print(l.name, l.joined, l.why)
    print(do('tick query')); do('save-all'); do('stop'); t = time.time()
    while s.pids() and time.time() - t < 30: time.sleep(.05)
    print('stopped in', round(time.time() - t, 2), 'left', s.pids()); s.kill()
    print(files.check(W, f'{WORK}/plugins')[0][:10])
main_soak()
