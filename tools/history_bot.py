# Scripted Java 26.4.1 test of the history of the world and of rollbacks on a running server.
#
#   python3 tools/history_bot.py <host> <port> <out-dir> <rcon port> <rcon password> [bedrock]
#
# For a creative-mode, flat-world Flint in offline mode with `[history] enabled = true` and a new
# world and `spawn_protection = 0`. With "bedrock" the script waits until tools/bedrock_tests/bhistory.js has done its part.
import socket, struct, sys, time
import javabot
from javabot import expect, st

HOST, PORT, OUT, RCON, SECRET = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4]), sys.argv[5]
BEDROCK = len(sys.argv) > 6
javabot.setup(HOST, PORT, OUT, {'stone': 1, 'dirt': 67, 'diamond': 1035})
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

class Bot(javabot.Client):
    """One who remembers what the chat said."""
    said = b''
    def on_packet(self, pid, data):
        if self.state == 'play' and pid == 125:
            self.said += data
        super().on_packet(pid, data)
    def command(self, line, secs=0.6):
        self.said = b''
        self.send(7, st(line))
        pump(secs)
        return self.said.decode('utf8', 'replace')

def rcon(*lines):
    out = []
    with socket.create_connection((HOST, RCON), 20) as s:
        def ask(ty, text):
            b = struct.pack('<ii', 7, ty) + text.encode() + b'\0\0'
            s.sendall(struct.pack('<i', len(b)) + b)
            n = struct.unpack('<i', s.recv(4, socket.MSG_WAITALL))[0]
            b = s.recv(n, socket.MSG_WAITALL)
            assert struct.unpack('<i', b[:4])[0] == 7, 'the password is wrong'
            return b[8:-2].decode()
        ask(3, SECRET)
        for l in lines:
            out.append(ask(2, l))
    return out if len(out) > 1 else out[0]

def pump(secs):
    end = time.time() + secs
    while time.time() < end:
        for c in bots: c.pump(0.03)

def until(what, f, secs=20):
    end = time.time() + secs
    while time.time() < end:
        pump(0.1)
        try:
            if f(): return True
        except (OSError, struct.error, AssertionError): pass
    check(False, f'in time: {what}')
    return False

def block(x, y, z, name):
    return 'passed' in rcon(f'execute if block {x} {y} {z} {name}')

def join(name):
    c = Bot(name, f'{OUT}/{name}')
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.4)
    return c

def seen(c, since, *pids):
    """Whether the bot got one of these packets in play since then."""
    import os
    return any(int(f.split('_')[0]) > since and f.split('_')[1] == 'play' and int(f[:-4].split('_')[2], 16) in pids for f in os.listdir(c.out))

bots = []
a = join('hist_a'); bots.append(a)
b = join('hist_b'); bots.append(b)
if BEDROCK:
    until('the Bedrock player is here', lambda: 'bed_h' in rcon('list'), 60)
    rcon('op bed_h')
start = {c.name: c.seq for c in bots}
rcon('gamerule spawn_mobs false', 'gamerule respawn_radius 0', 'gamerule random_tick_speed 0', 'tp hist_a 1.5 -60 1.5', 'tp hist_b 3.5 -60 5.5',
     'setblock 3 -60 3 chest', 'item replace block 3 -60 3 container.4 with diamond 7', 'fill 4 -60 0 8 -57 4 oak_planks hollow', 'op hist_b')
pump(1)

# One of them breaks, builds and steals; the other one builds.
a.pos, b.pos = [1.5, -60, 1.5], [3.5, -60, 5.5]
for x in range(4, 7):
    a.dig(x, -59, 0); pump(0.1)
a.dig(1, -61, 3); a.dig(2, -61, 3); pump(0.2)
a.place('dirt', 0, -60, 3); a.place('dirt', -1, -60, 3)
b.place('stone', 1, -61, 3); b.place('stone', 4, -60, 6)
a.use_on(3, -60, 3); pump(0.4)
a.click(4, mode=1); pump(0.3); a.close(); pump(0.3)
check('diamond' not in rcon('data get block 3 -60 3'), 'the diamonds are stolen')
check(all(block(*p) for p in [(4, -59, 0, 'air'), (6, -59, 0, 'air'), (2, -61, 3, 'air'), (1, -61, 3, 'stone'), (0, -60, 3, 'dirt'), (4, -60, 6, 'stone')]), 'both changed blocks')

told = b.command('history player hist_a')
check('took 7 diamond' in told and 'at 3 -60 3' in told and 'placed dirt' in told, 'an operator sees who did it')
check('took 7' not in a.command('history player hist_a'), 'others do not')
b.command('history inspect')
b.dig(4, -60, 6); pump(0.6)
check('placed stone' in b.said.decode('utf8', 'replace') and block(4, -60, 6, 'stone'), 'a click tells what happened to a block, and leaves it')
check(seen(b, start['hist_b'], 5), 'and the click is answered')
b.command('history inspect')

was = a.seq
said = b.command('rollback player hist_a 1h', 1.5)
print('   ', ''.join(c if 31 < ord(c) < 127 else ' ' for c in said))
check('Taken back' in said and '1 more was left alone' in said, 'the rollback says what it did')
check(all(block(*p) for p in [(4, -59, 0, 'oak_planks'), (6, -59, 0, 'oak_planks'), (2, -61, 3, 'grass_block'), (0, -60, 3, 'air'), (-1, -60, 3, 'air')]), 'what one did is taken back')
check(all(block(*p) for p in [(1, -61, 3, 'stone'), (4, -60, 6, 'stone')]), 'what the other one built stays')
check('diamond' in rcon('data get block 3 -60 3'), 'the diamonds are back in the chest')
check(seen(a, was, 9, 87), 'the players see it')
print('   ', rcon('rollback undo')); pump(1)
check(block(4, -59, 0, 'air') and block(0, -60, 3, 'dirt') and 'diamond' not in rcon('data get block 3 -60 3'), 'and it can be undone')
rcon('rollback player hist_a 1h'); pump(1)
check(block(4, -59, 0, 'oak_planks'), 'and done again')

# A larger one: the ground of nine chunks, from far away, where nobody is.
rcon('execute as hist_b run say hello')
rcon('tp hist_a 805.5 -60 5.5'); pump(1.5)
rcon('op hist_a')
a.command('fill 800 -61 0 847 -61 47 gold_block', 1)
check(block(800, -61, 0, 'gold_block'), 'a command of a player')
rcon('tp hist_a 1.5 -60 1.5'); pump(1)
t = time.time()
rcon('rollback player hist_a 1h')
until('a far one is done', lambda: 'grass_block' in rcon('execute positioned 800 -61 0 run forceload add 800 0') or block(847, -61, 47, 'grass_block'))
print(f'    2,304 blocks far away: {time.time() - t:.1f} s')
rcon('forceload remove all')

if BEDROCK:
    until('the Bedrock player has done its part', lambda: 'tag' in rcon('tag @a[name=bed_h] list') and 'dug' in rcon('tag @a[name=bed_h] list'), 40)
    check(block(12, -61, 2, 'air') and block(13, -60, 2, 'emerald_block'), 'the Bedrock player changed blocks')
    check('removed grass block at 12 -61 2' in rcon('history player bed_h'), 'it is known by its name')
    rcon('rollback player bed_h 1h'); pump(1)
    check(block(12, -61, 2, 'grass_block') and block(13, -60, 2, 'air'), 'what the Bedrock player did is taken back')
# After going back to a backup, what came later has not happened; and another process has the
# history now, which goes on in it.
rcon('backup now')
until('there is a backup', lambda: rcon('backup list').count('#') == 1)
pump(1.2)
a.dig(1, -61, 1); pump(1.5)
check('removed grass block at 1 -61 1' in rcon('history player hist_a').split('taken back')[0], 'a last change')
since = a.seq
rcon('backup restore 1', 'backup restore 1 confirm')
until('another process has the world', lambda: seen(a, since, 47))
pump(1)
last = [l for l in rcon('history player hist_a').split('hist_a ') if 'at 1 -61 1' in l]
check(block(1, -61, 1, 'grass_block') and last and 'taken back' in last[0], 'the history knows of the restore')
a.dig(2, -61, 1); pump(1.5)
last = [l for l in rcon('history player hist_a').split('hist_a ') if 'at 2 -61 1' in l]
check(last and 'taken back' not in last[0], 'and goes on after it')
for c in bots:
    check(not seen(c, start[c.name], 33, 51), f'{c.name} stayed connected')
print('ALL OK' if ok else 'FAILED')
sys.exit(0 if ok else 1)
