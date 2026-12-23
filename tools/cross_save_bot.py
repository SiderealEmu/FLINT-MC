# Scripted test of cross-save on a running Flint: a Java and a Bedrock player link their
# accounts with /link, play on one save, go through a live update on it, and separate again.
#
#   python3 tools/cross_save_bot.py <flint> <work dir> <node folder> [java port] [bedrock port]
#
# Starts the server itself (offline mode, a flat world in the work dir, which must be empty or
# not there). The node folder has bedrock-protocol installed (tools/bedrock_tests/package.json).
# On Windows there are no live updates by signal: the script is for Linux and macOS.
import json, os, re, shutil, signal, subprocess, sys, threading, time
import javabot
from javabot import expect, rvi, st

HERE = os.path.dirname(os.path.abspath(__file__))
FLINT, WORK, NODE = [os.path.abspath(a) for a in sys.argv[1:4]]
JAVA, BEDROCK = int((sys.argv[4:5] or [25871])[0]), int((sys.argv[5:6] or [19871])[0])
os.makedirs(WORK, exist_ok=True)
assert not os.listdir(WORK), f'{WORK} is not empty'
shutil.copy(f'{HERE}/bedrock_tests/bcrosssave.js', NODE)
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

CONFIG = f'''online_mode = false
level_type = "flat"
gamemode = "creative"
spawn_protection = 0
world = "world"
view_distance = 4
simulation_distance = 4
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
        self.p = subprocess.Popen([FLINT], cwd=WORK, stdin=subprocess.PIPE, stdout=open(self.log, 'ab'), stderr=subprocess.STDOUT)
        self.wait('Flint ready', 120)
    def text(self): return open(self.log, errors='replace').read()
    def wait(self, what, secs=10, since=0):
        end = time.time() + secs
        while what not in self.text()[since:]:
            assert time.time() < end, f'no "{what}" in the log: {self.text()[-2000:]}'
            time.sleep(0.05)
    def run(self, line):
        self.p.stdin.write(line.encode() + b'\n'); self.p.stdin.flush()

class Bedrock:
    """The Bedrock player: bcrosssave.js, and what it has told so far."""
    def __init__(self, name):
        self.told = []
        self.p = subprocess.Popen(['node', 'bcrosssave.js', str(BEDROCK), name], cwd=NODE, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        threading.Thread(target=self.read, daemon=True).start()
        self.until(lambda t: any('spawned' in x for x in t), 30)
        time.sleep(0.5)
    def read(self):
        for line in self.p.stdout:
            if line.startswith('{'): self.told.append(json.loads(line))
    def until(self, cond, secs=8):
        end = time.time() + secs
        while time.time() < end and not cond(self.told): time.sleep(0.05)
        return cond(self.told)
    def every(self, key): return [x[key] for x in list(self.told) if key in x]
    def cmd(self, line, secs=0.6):
        n = len(self.every('text'))
        self.p.stdin.write(f'cmd {line}\n'); self.p.stdin.flush()
        time.sleep(secs)
        return '\n'.join(self.every('text')[n:])
    def leave(self):
        try: self.p.stdin.write('leave\n'); self.p.stdin.flush()
        except (BrokenPipeError, ValueError): pass
        self.p.wait(10)

class Java:
    def __init__(self, name):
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
    def cmd(self, line, secs=0.6):
        since = self.c.seq
        self.c.send(7, st(line))
        self.pump(secs)
        return b'\n'.join(self.packets(125, since)).decode('utf8', 'replace')
    def levels(self):
        # set_experience: progress, then the level.
        return [rvi(d, 4)[0] for d in self.packets(106)]
    def leave(self):
        self.c.sock.close(); time.sleep(0.4)

def java(name='Wil'):
    shutil.rmtree(f'{WORK}/cap/{name}', ignore_errors=True)
    return Java(name)

s = Server()
try:
    javabot.setup('127.0.0.1', JAVA, f'{WORK}/cap', {})
    j, b = java(), Bedrock('BoxWil')
    own = [x for x in b.told if x.get('listed') == 'BoxWil'][0]['uuid']
    s.run('xp set Wil 5 levels'); s.run('xp set BoxWil 9 levels'); s.run('give BoxWil diamond 3')
    time.sleep(0.5); j.pump(0.3)
    check(j.levels()[-1:] == [5], f'five levels on Java {j.levels()}')
    check(b.every('commands')[-1] == ['link', 'unlink'], f'Bedrock lists the commands {b.every("commands")}')

    told = b.cmd('/link')
    code = re.search(r'code is (?:§.)*([A-Z2-9]{6})', told)
    check(code, f'a code on Bedrock {told!r}')
    code = code.group(1)
    asked = j.cmd(f'link {code}')
    check('BoxWil' in asked and f'/link {code} java' in asked, 'Java is shown whose code it is, and asked for the save')
    j.cmd(f'link {code} bedrock', 1.0)
    check(j.gone and b.until(lambda t: any('kicked' in x for x in t)), 'both have to join again')
    check('linked' in str(b.every('kicked')), f'and Bedrock is told why {b.every("kicked")}')
    links = json.load(open(f'{WORK}/linked-accounts.json'))
    check([(l['java']['name'], l['bedrock']['name']) for l in links] == [('Wil', 'BoxWil')], f'the link is on the disk {links}')

    j = java(); j.pump(0.5)
    check(j.levels()[-1:] == [9], f'the Bedrock levels are there on Java {j.levels()}')
    b = Bedrock('BoxWil'); j.pump(0.5)
    check(j.gone, 'joining on Bedrock takes over from Java')
    me = [x for x in b.told if x.get('id') == b.every('start')[0]]
    check([(x['listed'], x['uuid']) for x in me[:1]] == [('Wil', own)], f'Bedrock plays as Wil, and its game knows itself by its own id {me} {own}')
    check(any(l == 9 for l in b.every('level')), f'nine levels on Bedrock {b.every("level")}')

    # A live update carries the linked player over: as the same one.
    at = len(s.text())
    pid = [int(x) for x in re.findall(r'\(process (\d+)\)', s.text())][-1:] or [s.p.pid]
    os.kill(pid[0], signal.SIGHUP)
    s.wait('carried on', 60, at)
    time.sleep(1.5)
    check(not b.every('kicked') and 'have one save' in b.cmd('/link'), 'still in the game and linked after a live update')

    # The last one in is Java again; then apart.
    j = java(); j.pump(0.5)
    check(b.until(lambda t: any('kicked' in x for x in t)), 'joining on Java takes over from Bedrock')
    j.cmd('unlink')
    check('separate again' in j.cmd('unlink confirm'), 'separated')
    b = Bedrock('BoxWil'); j.pump(0.5)
    check(not j.gone and any(x.get('listed') == 'BoxWil' for x in b.told), 'both are in the game at once, as themselves')
    check(5 in b.every('level') and 9 not in b.every('level'), f'the save that was put away is on Bedrock {b.every("level")}')
    b.leave(); j.leave()
finally:
    pids = [int(x) for x in re.findall(r'\(process (\d+)\)', s.text())] + [s.p.pid]
    for p in pids:
        try: os.kill(p, signal.SIGINT)
        except ProcessLookupError: pass
    try: s.p.wait(15)
    except subprocess.TimeoutExpired: s.p.kill()
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
