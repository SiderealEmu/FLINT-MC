# Scripted test of replays and spectating on a running Flint: a Java and a Bedrock player are
# recorded, two others (one of each edition) watch the recording together, wind it back, follow
# somebody, look on live, and come home, also when the server is updated or stopped meanwhile.
#
#   python3 tools/replay_bot.py <flint> <work dir> <node folder> [java port] [bedrock port]
#
# Starts the server itself (offline mode, a flat world in the work dir, which must be empty or
# not there). The node folder has bedrock-protocol installed (tools/bedrock_tests/package.json).
# On Windows there are no live updates by signal: the script is for Linux and macOS.
import json, os, re, shutil, signal, struct, subprocess, sys, threading, time
import javabot
from javabot import expect, rvi, st

HERE = os.path.dirname(os.path.abspath(__file__))
FLINT, WORK, NODE = [os.path.abspath(a) for a in sys.argv[1:4]]
JAVA, BEDROCK = int((sys.argv[4:5] or [25881])[0]), int((sys.argv[5:6] or [19881])[0])
os.makedirs(WORK, exist_ok=True)
assert not os.listdir(WORK), f'{WORK} is not empty'
shutil.copy(f'{HERE}/bedrock_tests/breplay.js', NODE)
APART = 1 << 30  # what is on a stage has its id plus this
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

CONFIG = f'''online_mode = false
level_type = "flat"
gamemode = "survival"
spawn_protection = 0
world = "world"
view_distance = 5
simulation_distance = 5
command_spam_threshold_seconds = 0

[java]
bind = "0.0.0.0:{JAVA}"

[bedrock]
bind = "0.0.0.0:{BEDROCK}"
'''

class Server:
    def __init__(self):
        with open(f'{WORK}/flint.toml', 'w') as f: f.write(CONFIG)
        self.log = f'{WORK}/server.log'
        self.start()
    def start(self):
        at = len(self.text())
        self.p = subprocess.Popen([FLINT], cwd=WORK, stdin=subprocess.PIPE, stdout=open(self.log, 'ab'), stderr=subprocess.STDOUT)
        self.wait('Flint ready', 120, at)
    def text(self): return open(self.log, errors='replace').read() if os.path.exists(self.log) else ''
    def wait(self, what, secs=10, since=0):
        end = time.time() + secs
        while what not in self.text()[since:]:
            assert time.time() < end, f'no "{what}" in the log: {self.text()[-2000:]}'
            time.sleep(0.05)
    def run(self, line, what=None):
        at = len(self.text())
        self.p.stdin.write(line.encode() + b'\n'); self.p.stdin.flush()
        if what: self.wait(what, 10, at)
    def pids(self): return [int(x) for x in re.findall(r'\(process (\d+)\)', self.text())] + [self.p.pid]
    def stop(self):
        for p in self.pids():
            try: os.kill(p, signal.SIGINT)
            except ProcessLookupError: pass
        try: self.p.wait(15)
        except subprocess.TimeoutExpired: self.p.kill()

class Bedrock:
    """A Bedrock player: breplay.js, and what it has told so far."""
    def __init__(self, name):
        self.told = []
        self.p = subprocess.Popen(['node', 'breplay.js', str(BEDROCK), name], cwd=NODE, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        threading.Thread(target=self.read, daemon=True).start()
        assert self.until(lambda t: any('spawned' in x for x in t), 30), f'{name} did not get in: {self.told[-5:]}'
        time.sleep(0.5)
    def read(self):
        for line in self.p.stdout:
            if line.startswith('{'): self.told.append(json.loads(line))
    def until(self, cond, secs=8, since=0):
        end = time.time() + secs
        while time.time() < end and not cond(self.told[since:]): time.sleep(0.05)
        return cond(self.told[since:])
    def every(self, key, since=0): return [x[key] for x in list(self.told)[since:] if key in x]
    def say(self, line): self.p.stdin.write(line + '\n'); self.p.stdin.flush()
    def cmd(self, line, secs=0.6):
        n = len(self.told)
        self.say(f'cmd {line}')
        time.sleep(secs)
        return '\n'.join(self.every('text', n))
    def leave(self):
        try: self.say('leave')
        except (BrokenPipeError, ValueError): pass
        self.p.wait(10)

class Java:
    def __init__(self, name):
        shutil.rmtree(f'{WORK}/cap/{name}', ignore_errors=True)
        self.c = javabot.join(name)
        self.gone = False
    def pump(self, secs):
        try: self.c.pump(secs)
        except (EOFError, OSError): self.gone = True
    def packets(self, pid, since=0):
        for f in sorted(os.listdir(self.c.out)):
            seq, state, p = f[:-4].split('_')
            if int(seq) > since and state == 'play' and int(p, 16) == pid:
                yield open(f'{self.c.out}/{f}', 'rb').read()
    def until(self, cond, secs=8):
        end = time.time() + secs
        while time.time() < end and not cond(): self.pump(0.05)
        return cond()
    def cmd(self, line, secs=0.6):
        since = self.c.seq
        self.c.send(7, st(line))
        self.pump(secs)
        return self.chat(since)
    def chat(self, since=0): return b'\n'.join(self.packets(125, since)).decode('utf8', 'replace')
    def lists(self, line):
        """The recording is on the list, which is a dialog on Java."""
        since = self.c.seq
        self.cmd(line)
        return any(b'duel' in d for d in self.packets(144, since))
    def shown(self, since=0):
        """The ids of every body and thing it was shown."""
        return [rvi(d, 0)[0] for d in self.packets(1, since)]
    def cameras(self, since=0): return [rvi(d, 0)[0] for d in self.packets(96, since)]
    def journeys(self, since=0):
        """The dimensions it was sent to."""
        return [re.search(rb'[a-z]+:[a-z0-9_/]+', d).group().decode() for d in self.packets(85, since)]
    def modes(self, since=0):
        return [struct.unpack('>f', d[1:5])[0] for d in self.packets(40, since) if d[0] == 3]
    def leave(self):
        self.c.sock.close(); time.sleep(0.4)

def blocks(j, at): return [e for e in j.c.events[at:] if e[0] == 'block_update']

s = Server()
began = time.time()
try:
    javabot.setup('127.0.0.1', JAVA, f'{WORK}/cap', {})
    ann, bob, eve, fay = Java('Ann'), Bedrock('Bob'), Java('Eve'), Bedrock('Fay')
    everyone = [ann, bob, eve, fay]
    def rest(secs):
        for p in (ann, eve):
            if not p.gone: p.pump(secs / 2)
    s.run('op Eve'); s.run('op Fay')
    s.run('tp Ann 4 -60 4'); s.run('tp Bob 8 -60 4'); s.run('tp Eve 4 -60 20'); s.run('tp Fay 8 -60 20')
    s.run('summon pig 6 -60 9 {NoAI:1b}'); s.run('setblock 2 -60 2 stone')
    rest(1.0)
    me = {'Ann': ann.c.id, 'Bob': int(bob.every('start')[0])}

    # Three acts, two seconds each.
    s.run('replay start duel Ann Bob', 'Recording Ann, Bob as duel')
    rest(1.0)
    s.run('setblock 2 -60 2 gold_block'); s.run('summon cow 6 -60 6 {NoAI:1b}')
    x = ann.c.pos[0]
    for i in range(20):
        ann.c.move(x - i * 0.1, -60, 4.5); ann.pump(0.05)
    s.run('say hello there'); s.run('kill @e[type=cow]'); s.run('setblock 2 -60 2 air')
    rest(2.0)
    s.run('replay stop', 'Stopped recording duel')
    time.sleep(1.0)
    size = os.path.getsize(f'{WORK}/replays/duel.flintreplay')
    print(f'the recording takes {size / 1024:.1f} KB')

    # Eve watches on Java.
    check(eve.lists('replay list'), 'the recording is on the list')
    t, e = eve.c.seq, len(eve.c.events)
    eve.cmd('replay play duel', 0.2)
    check(eve.until(lambda: len(eve.shown(t)) >= 3), f'Java is shown those who were there {eve.shown(t)} {eve.chat(t)[-200:]!r}')
    eve.pump(1.0)
    check(eve.journeys(t) == ['minecraft:overworld'] or any('replay' in x for x in eve.journeys(t)), f'Java goes to the stage {eve.journeys(t)}')
    check(eve.modes(t)[-1:] == [3.0] or eve.packets(85, t), f'as a spectator {eve.modes(t)}')
    check({APART + i for i in me.values()} <= set(eve.shown(t)), 'both players are there')
    check(eve.until(lambda: 'hello there' in eve.chat(t)), 'what was said is said again')
    gold = [b[2] for b in blocks(eve, e) if b[1] == (2, -60, 2)]
    check(len(gold) >= 2 and gold[0] > 0 and gold[-1] == 0, f'the block turns to gold and goes {gold}')
    check(eve.until(lambda: 'That was all of it' in eve.chat(t)), 'it comes to its end')

    # Fay joins on Bedrock, and they see it from the beginning.
    n = len(fay.told)
    said = fay.cmd('/replay join Eve', 1.0)
    check(fay.until(lambda l: {x.get('player') for x in l} >= {'Ann', 'Bob'}, 8, n), f'Bedrock is shown both players {said!r}')
    t, n = eve.c.seq, len(fay.told)
    eve.cmd('replay restart', 0.2)
    check(fay.until(lambda l: any(x.get('entity') == 'minecraft:cow' for x in l), 8, n), 'Bedrock sees the cow come')
    check(fay.until(lambda l: any('hello there' in x.get('text', '') for x in l), 8, n), 'and hears what is said')
    check(fay.until(lambda l: len([1 for x in l if x.get('block') == [2, -60, 2]]) >= 2, 8, n), 'and sees the block change')
    eve.pump(0.5)
    check(APART + me['Ann'] in eve.shown(t), 'Java is shown them anew')
    moved = {x['moved'] for x in fay.told[n:] if 'moved' in x}
    check(str(APART + me['Ann']) in moved, f'Bedrock sees Ann walk {moved}')

    # Through somebody's eyes.
    eve.cmd('replay jump 0:01'); eve.cmd('replay pause')
    t, n = eve.c.seq, len(fay.told)
    eve.cmd('replay follow Bob'); fay.cmd('/replay follow Ann')
    check(eve.cameras(t)[-1:] == [APART + me['Bob']], f'Java looks through Bob\'s eyes {eve.cameras(t)}')
    check(fay.until(lambda l: any('camera' in x for x in l), 5, n), 'Bedrock looks through Ann\'s')
    eve.c.sneak(True); eve.pump(0.5); eve.c.sneak(False)
    check(eve.cameras(t)[-1:] == [eve.c.id], f'and Java is back in its own by sneaking {eve.cameras(t)}')

    # The menu.
    n = len(fay.told)
    fay.cmd('/replay')
    forms = fay.every('form', n)
    check(forms and len(forms[-1].get('buttons', [])) >= 4, f'the controls are a form on Bedrock {json.dumps(forms)[:300]}')

    # Home.
    n = len(fay.told)
    fay.cmd('/replay leave', 1.0)
    check([p for p in fay.every('at', n) + fay.every('placed', n) if abs(p[0] - 8.5) < 0.1 and abs(p[2] - 20.5) < 0.1], f'Fay is back at the old place {fay.told[n:n+3]}')
    check(str(fay.every('mode', n)[-1:]) in ("['survival']", '[0]'), f'in survival {fay.every("mode", n)}')
    # (The live update takes everyone home first.)
    at, t = len(s.text()), eve.c.seq
    os.kill(s.pids()[0], signal.SIGHUP)
    s.wait('carried on', 60, at)
    rest(1.5)
    check(not eve.gone and not ann.gone, 'everyone is still in the game after a live update')
    check(abs(eve.c.pos[0] - 4.5) < 0.1 and abs(eve.c.pos[2] - 20.5) < 0.1, f'Eve is home again {eve.c.pos}')

    # Live, on both editions.
    t, n = eve.c.seq, len(fay.told)
    eve.cmd('watch Ann'); fay.cmd('/watch Bob')
    check(eve.cameras(t)[-1:] == [ann.c.id], f'Java looks on at Ann {eve.cameras(t)}')
    check(fay.until(lambda l: any('camera' in x for x in l), 5, n), 'Bedrock looks on at Bob')
    ann.c.move(ann.c.pos[0] + 0.3, -60, 4.5); ann.pump(0.3)
    eve.cmd('watch stop'); eve.pump(0.5)
    check(abs(eve.c.pos[0] - 4.5) < 0.1 and abs(eve.c.pos[2] - 20.5) < 0.1, f'and Eve is back {eve.c.pos}')
    n = len(fay.told)
    fay.cmd('/watch stop')
    check(fay.until(lambda l: any(abs(x['placed'][0] - 8.5) < 0.1 for x in l if 'placed' in x), 5, n), 'and Fay')

    # The server stops in the middle of it: home on return, and nothing is left behind.
    eve.cmd('replay play duel', 1.0)
    check(any(x.startswith('replay_') for x in os.listdir(f'{WORK}/world/dimensions/flint')), 'the stage is a world of its own')
    s.stop()
    ann.gone = eve.gone = True
    left = [x for d, _, _ in os.walk(f'{WORK}/world') for x in [d] if 'replay_' in d]
    s.start()
    check(not [d for d, _, _ in os.walk(f'{WORK}/world') if 'replay_' in d], f'no stage is left after a restart (after the stop: {len(left)})')
    eve = Java('Eve')
    check(abs(eve.c.pos[0] - 4.5) < 0.1 and abs(eve.c.pos[2] - 20.5) < 0.1, f'Eve comes back at home {eve.c.pos}')
    check(eve.lists('replay list'), 'the recording is still there')
    eve.leave()
    bad = [l for l in s.text().splitlines() if 'panicked' in l or ' ERROR ' in l]
    check(not bad, f'nothing went wrong in the log {bad[:3]}')
finally:
    s.stop()
print(f'{time.time() - began:.0f} seconds')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
