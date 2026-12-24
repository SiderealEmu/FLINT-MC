# Scripted Java 26.4.1 test of backups on a running server: takes one while players are on,
# lets the world change, and takes it back (and forward again) with everybody still connected.
#
#   python3 tools/backup_bot.py <host> <port> <out-dir> <rcon port> <rcon password> [bedrock clients]
#
# For a creative-mode, flat-world Flint in offline mode without backups yet. With a number of
# Bedrock clients the script waits until tools/bedrock_tests/bbackup.js has joined, and moves
# those about as well; that script says what they saw of it.
import os, socket, struct, sys, time
import javabot
from javabot import expect, st, vi

HOST, PORT, OUT, RCON, SECRET = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4]), sys.argv[5]
BEDROCK = int(sys.argv[6]) if len(sys.argv) > 6 else 0
javabot.setup(HOST, PORT, OUT, {'stone': 1, 'dirt': 67, 'diamond': 1035})
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

def rcon(*lines):
    """What the server answers to these commands. (A new connection each time: the server
    changes under us.)"""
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

def until(what, f, secs=30):
    end = time.time() + secs
    while time.time() < end:
        pump(0.2)
        try:
            if f(): return True
        except (OSError, struct.error, AssertionError): pass
    check(False, f'in time: {what}')
    return False

def backups():
    return [l for l in rcon('backup list all').split('\n') if l.startswith('#')] or rcon('backup list all').count('#') * ['?']

def where(name):
    dim = rcon(f'data get entity {name} Dimension').split('"')[-2]
    pos = rcon(f'data get entity {name} Pos').split('[')[-1].strip(']').split(',')
    return dim, [round(float(p.strip().rstrip('d')), 1) for p in pos]

def restore(n, what):
    seqs = [c.seq for c in bots]
    before = rcon('backup list all').count('#')
    check('back to how it was' in rcon(f'backup restore {n}'), f'{what}: asked first whether that is meant')
    print('   ', rcon(f'backup restore {n} confirm'))
    t = time.time()
    # (As it was just now is backed up first; then another process answers.)
    until(f'{what}: there is a backup from before', lambda: rcon('backup list all').count('#') > before)
    until(f'{what}: the new process has the world', lambda: all(any(p in seen(c, s) for p in (47,)) for c, s in zip(bots, seqs)))
    pump(2)
    print(f'    {what}: {time.time() - t:.1f} s')
    for c, s in zip(bots, seqs):
        check(not seen(c, s) & {33, 51}, f'{what}: {c.name} stayed connected')

def seen(c, since):
    """The packets (their numbers) a bot got in play after this one."""
    out = set()
    for f in os.listdir(c.out):
        seq, state, p = f[:-4].split('_')
        if int(seq) > since and state == 'play': out.add(int(p, 16))
    return out

def world():
    lines = [f'execute if block {x} -60 7 {b}' for x, b in BLOCKS] + ['data get block 3 -60 9 Items', 'data get entity @e[type=armor_stand,limit=1] CustomName']
    return rcon(*lines)

BLOCKS = [(3, 'stone'), (4, 'stone'), (3, 'air'), (4, 'air'), (900, 'gold_block')]
a, b = javabot.join('back_a'), javabot.join('back_b')
bots = [a, b]
if BEDROCK:
    until('the Bedrock clients are here', lambda: rcon('list').count('bed_') >= BEDROCK, 60)
rcon('gamerule spawn_mobs false', 'gamerule respawn_radius 0', 'gamerule random_tick_speed 0')
rcon('tp back_a 1.5 -60 1.5', 'tp back_b 5.5 -60 5.5', 'setblock 3 -60 7 stone', 'setblock 3 -60 9 chest',
     'item replace block 3 -60 9 container.0 with diamond 5', 'summon armor_stand 8.5 -60 8.5 {CustomName:"before"}',
     'forceload add 900 7', 'setblock 900 -60 7 gold_block', 'clear back_a', 'give back_a apple 3', 'xp set back_a 5 levels')
pump(1.5)
then, at = world(), {c.name: where(c.name) for c in bots}
print('   ', rcon('backup now the first one'))
until('the backup is there', lambda: '"the first one"' in rcon('backup list'))
print('   ', rcon('backup list'))
check(a.pump(0.1) is None and not seen(a, 0) & {33}, 'everybody played on')

# Everything changes: blocks, chests, mobs, where people are, what they have.
rcon('setblock 3 -60 7 air', 'setblock 4 -60 7 stone', 'setblock 900 -60 7 air', 'item replace block 3 -60 9 container.0 with dirt 1',
     'data modify entity @e[type=armor_stand,limit=1] CustomName set value "after"', 'tp back_a 300.5 -60 300.5',
     'execute in the_nether run tp back_b 20.5 100 20.5', 'clear back_a', 'xp set back_a 9 levels')
if BEDROCK:
    rcon('execute in the_nether run tp @a[name=bed_1] 25.5 100 20.5', 'tp @a[name=bed_0] 200.5 -60 200.5')
c = javabot.join('back_c')
bots.append(c)
rcon('tp back_c 60.5 -60 60.5')
pump(2)
now, moved = world(), {c.name: where(c.name) for c in bots}
check(now != then and moved['back_b'][0] == 'minecraft:the_nether', 'the world is another one now')

restore(1, 'back')
check(world() == then, 'the blocks, the chest and the mob are as they were')
for p in (a, b):
    check(where(p.name) == at[p.name], f'{p.name} is where it was: {where(p.name)}')
    check([round(v, 1) for v in p.pos] == at[p.name][1], f'and its client knows: {p.pos}')
check('has 5 experience levels' in rcon('xp query back_a levels'), 'the levels are as they were')
check('apple' in rcon('data get entity back_a Inventory'), 'and so are the things')
check(where('back_c')[0] == 'minecraft:overworld' and where('back_c')[1] != moved['back_c'][1], f'one who had not been there yet starts at the spawn: {where("back_c")}')
a.send(9, st('hello after') + struct.pack('>q', int(time.time() * 1000)) + struct.pack('>q', 0) + b'\x00' + vi(0) + b'\x00\x00\x00' + b'\x00')
s = b.seq
pump(1)
check(seen(b, s) & {67, 125}, 'they hear each other')
rcon('tp back_a 2.5 -60 2.5')
pump(0.5)
check([round(v, 1) for v in a.pos] == [2.5, -60.0, 2.5], 'and can be moved')

restore(2, 'forward')
check(world() == now, 'the world is as it was before the first restore')
for p in bots:
    check(where(p.name) == moved[p.name], f'{p.name} is where it was then: {where(p.name)}')
print('   ', rcon('backup list'))
print('   ', rcon('backup delete 1'))
until('the first one is gone', lambda: '"the first one"' not in rcon('backup list all'), 10)
print('ALL OK' if ok else 'FAILED')
sys.exit(not ok)
