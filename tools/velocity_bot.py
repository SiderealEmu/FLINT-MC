#!/usr/bin/env python3
"""Java players who come through Velocity (src/net/proxy.rs, docs/proxies.md): the real proxy, two Flint servers
and scripted clients, in online mode against a stand-in for Mojang's services (tools/fake_services.py).

    velocity_bot.py FLINT_BINARY VELOCITY_JAR FOLDER [JOINS]

FOLDER is made anew. JOINS: how often a player joins and changes servers (to find what goes wrong now and then).
The first start of Flint in a folder reads files from Mojang: FLINT_VANILLA_DIR spares it.
"""
import os, queue, re, shutil, signal, socket, subprocess, sys, threading, time, urllib.request, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fake_services, javabot, online_client
from javabot import expect, rvi, st, vi

FLINT, JAR, DIR = (os.path.abspath(a) for a in sys.argv[1:4])
JOINS = int(sys.argv[4]) if len(sys.argv) > 4 else 3
SERVICES, PROXY, FAR, PORTS = 25690, 25691, 25694, {'lobby': 25692, 'games': 25693}
FINISH, PACK, EARLY_EFFECTS = 3, 9, 10  # (in the configuration)
LOGIN, PLAYER_INFO, TAB_LIST = 51, 72, 126
running, ok = [], True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

def start(folder, args, ready, **env):
    """A program in a folder of its own, once its log says that it is ready."""
    log = open(f'{folder}/log.txt', 'ab')
    before = log.tell()
    p = subprocess.Popen(args, cwd=folder, stdin=subprocess.PIPE, stdout=log, stderr=log, env={**os.environ, **env})
    running.append(p)
    wait(lambda: ready in said(folder)[before:] or p.poll() is not None, 120)
    assert p.poll() is None, said(folder)[-3000:]
    return p

def said(folder): return open(f'{folder}/log.txt', errors='replace').read()

def wait(done, secs):
    end = time.time() + secs
    while not done() and time.time() < end: time.sleep(0.05)
    return done()

def flint(name, secret, more=''):
    folder = f'{DIR}/{name}'
    os.makedirs(folder, exist_ok=True)
    at = f'http://127.0.0.1:{SERVICES}'
    with open(f'{folder}/flint.toml', 'w') as f:
        f.write(f'''motd = "{name}"
online_mode = true
level_type = "flat"
generate_structures = false
view_distance = 6
[java]
bind = "127.0.0.1:{PORTS[name]}"
session_server = "{at}"
services_server = "{at}"
[bedrock]
enabled = false
[proxy]
velocity_secret = "{secret}"
{more}''')
    return start(folder, [FLINT, 'flint.toml'], 'Flint ready')

def velocity(mode='modern'):
    folder = f'{DIR}/velocity'
    os.makedirs(folder, exist_ok=True)
    with open(f'{folder}/forwarding.secret', 'w') as f: f.write('a secret of both')
    with open(f'{folder}/velocity.toml', 'w') as f:
        f.write(f'''config-version = "2.9"
bind = "127.0.0.1:{PROXY}"
motd = "network"
online-mode = true
force-key-authentication = true
player-info-forwarding-mode = "{mode}"
forwarding-secret-file = "forwarding.secret"
[servers]
lobby = "127.0.0.1:{PORTS['lobby']}"
games = "127.0.0.1:{PORTS['games']}"
try = ["lobby"]
[forced-hosts]
[advanced]
login-ratelimit = 0
''')
    return start(folder, ['java', '-Xmx512m', f'-Dmojang.sessionserver=http://127.0.0.1:{SERVICES}/session/minecraft/hasJoined', '-jar', JAR], 'Done (')

def far(port, secs, frm):
    """A line to the proxy on which everything takes so long each way."""
    def carry(a, b):
        late = queue.Queue()
        def hand():
            while True:
                at, d = late.get()
                time.sleep(max(0, at - time.time()))
                try: b.sendall(d) if d else b.shutdown(socket.SHUT_WR)
                except OSError: return
                if not d: return
        threading.Thread(target=hand, daemon=True).start()
        d = True
        while d:
            try: d = a.recv(1 << 16)
            except OSError: d = b''
            late.put((time.time() + secs, d))
    def serve():
        while True:
            a = door.accept()[0]
            b = socket.create_connection(('127.0.0.1', PROXY), source_address=(frm, 0))
            for s in (a, b): s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            for pair in ((a, b), (b, a)): threading.Thread(target=carry, args=pair, daemon=True).start()
    door = socket.create_server(('127.0.0.1', port))
    threading.Thread(target=serve, daemon=True).start()

def stop(p):
    p.send_signal(signal.SIGTERM)
    p.wait(30)
    running.remove(p)

class Player(online_client.Online):
    """`frm`: the address it connects from."""
    def __init__(self, name, port=PROXY, frm='127.0.0.1'):
        self.logins, self.infos, self.packs, self.early, self.over, self.why = 0, [], [], [], False, b''
        javabot.HOST, javabot.PORT, javabot.FROM = '127.0.0.1', port, (frm, 0)
        super().__init__(name, uuid.UUID(bytes=uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes, version=4), f'{DIR}/heard/{name}-{port}', services.allow)

    def on_packet(self, pid, data):
        if self.state == 'login' and pid == 4:  # (what a game says to a question of no known channel)
            return self.send(2, vi(rvi(data, 0)[0]) + b'\0')
        if self.state == 'login' and pid == 0:
            self.why = data
            raise EOFError
        if self.state == 'config' and pid == PACK:  # (through Velocity: the game fetches it from the server itself)
            n, i = rvi(data, 16)
            self.packs.append(urllib.request.build_opener(urllib.request.ProxyHandler({})).open(data[i:i+n].decode(), timeout=5).read(2))
            for said in (3, 4, 0): self.send(6, data[:16] + vi(said))
            return
        if self.state == 'config':
            self.there = False
            # (A game takes its time over the registries; what the servers say meanwhile has to wait.)
            if pid == FINISH: time.sleep(0.5)
            if pid == EARLY_EFFECTS: self.early.append('post effects')
        if self.state == 'play':
            # (The game leaves at any word about a world that it isn't in yet. Velocity clears the tab list first.)
            if not self.there and pid not in (LOGIN, TAB_LIST): self.early.append(pid)
            if pid == LOGIN: self.logins, self.there = self.logins + 1, True
            elif pid == PLAYER_INFO: self.infos.append(data)
        super().on_packet(pid, data)

    def until(self, done, secs=15):
        end = time.time() + secs
        try:
            while not done() and time.time() < end:
                self.pump(0.05)
                if self.state == 'play': self.send(13)
        except (EOFError, ConnectionError, OSError): self.over = True
        return done()

    def into(self, nth):
        """In the world of the nth server, and the land is there."""
        self.pos = None
        return self.until(lambda: self.logins >= nth and self.pos and self.state == 'play')

    def stays(self, secs):
        self.until(lambda: False, secs)
        return not self.over

    def command(self, text):
        self.send(7, st(text))
        return True

    def close(self): self.sock.close()

def console(p, line):
    p.stdin.write((line + '\n').encode()); p.stdin.flush()

def main():
    lobby, games = flint('lobby', 'a secret of both'), flint('games', 'a secret of both', f'java_pack_address = "127.0.0.1:{PORTS["games"]}"\n[looks]\nstyle = "bedrock"\n')
    velocity()
    far(FAR, 0.06, '127.0.0.77')
    at = {n: f'{DIR}/{n}' for n in PORTS}
    good = []
    for i in range(JOINS):
        # (Every other one is 120 ms away: then a server's words overtake the answers that they wait for.)
        p = Player(f'Alex{i}', FAR) if i % 2 else Player(f'Alex{i}', frm='127.0.0.77')
        first = p.into(1)
        second = first and p.command('server games') and p.into(2)
        third = second and p.command('server lobby') and p.into(3)
        good.append(bool(third and p.stays(0.3) and not p.early))
        if p.early: print('before the world:', p.early)
        if i == 0:
            who = str(p.account)
            log = said(at['lobby'])
            check(first, 'joins through Velocity')
            check(f'{p.name}[/127.0.0.77' in log, 'the server knows the address the player has')
            check(wait(lambda: any(who in f for _, _, l in os.walk(at['lobby'] + '/world') for f in l), 2), 'and the UUID of the account')
            check(any(b'textures' in d for d in p.infos), 'and the skin')
            check(second and third, 'goes to another server and back')
            check(p.packs == [b'PK'], 'and has the pack of the one that has one')
        p.close()
        time.sleep(0.1)
    check(all(good), f'{sum(good)} of {len(good)} joined, went to another server and came back')

    p = Player('Steve'); p.into(1)
    console(lobby, 'transfer games 25565 Steve')
    check(p.into(2), '/transfer with the name of a server takes the player there')
    # A live update: the connection stays, and what is known of the player with it.
    console(games, 'op Steve')
    games.send_signal(signal.SIGHUP)
    done = wait(lambda: 'stayed connected' in said(at['games']), 1) or p.until(lambda: 'stayed connected' in said(at['games']), 60)
    check(done and p.stays(1), 'stays through a live update of a server')
    p.command('transfer lobby')
    check(p.into(3), 'and goes back by the same command')
    p.close()

    p = Player('Bea', PORTS['lobby'])
    p.until(lambda: p.over, 10)
    check(p.over and b"network's own address" in p.why and p.logins == 0, f'nobody joins past the proxy: {p.why[:120]}')

    stop(lobby)
    lobby = flint('lobby', 'another secret')
    p = Player('Cleo'); p.until(lambda: p.over, 10)
    check(not p.logins and 'is not signed with velocity_secret' in said(at['lobby']), 'nor through one with another secret')
    return ok

shutil.rmtree(DIR, ignore_errors=True)
os.makedirs(DIR)
services = fake_services.Services(SERVICES, fake_services.new_key(2048))
try: fine = main()
finally:
    for p in running: p.kill()
    # (A live update goes on in another process, which the log names.)
    for name in PORTS:
        for pid in re.findall(r'\(process (\d+)\)', said(f'{DIR}/{name}')) if os.path.exists(f'{DIR}/{name}') else []:
            try: os.kill(int(pid), signal.SIGKILL)
            except ProcessLookupError: pass
print('ok' if fine else 'FAILED')
sys.exit(not fine)
