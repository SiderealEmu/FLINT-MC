# Scripted Java 26.4.1 test of live updates against a creative-mode, flat-world Flint: two
# bots stay connected while the server hands itself over to a new process (twice, so the
# second update goes through a relay chain), and once while an update is called off.
#
#   python3 tools/upgrade_bot.py <host> <port> <out-dir> <server log> [bad-binary]
#
# The server log is where the script finds the server's process ids ("Flint ready", "process
# N"); the update is asked for with SIGHUP, so the test runs on the server's machine.
# `bad-binary` is a program that answers --upgrade-check like Flint and then fails to start:
# the update must be called off before the game is even paused, so the bots notice nothing.
# After that the script lets the real binary fail once the old process has paused for it
# (FLINT_TEST_UPGRADE_FAIL): the update is called off and both bots carry on with the old
# process, shown the world again as after an update.
import os, re, signal, struct, sys, time
import javabot
from javabot import expect, rvi, vi, st, unpos

HOST, PORT, OUT, LOG = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
BAD = sys.argv[5] if len(sys.argv) > 5 else None
ITEM = {'stone': 1, 'dirt': 67, 'diamond': 1035}
javabot.setup(HOST, PORT, OUT, ITEM)
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

def log_text():
    return open(LOG, errors='replace').read()

def packets(c, since, pid):
    """Bodies of the packets with this id the bot recorded after sequence number `since`."""
    out = []
    for f in sorted(os.listdir(c.out)):
        seq, state, p = f[:-4].split('_')
        if int(seq) > since and state == 'play' and int(p, 16) == pid:
            out.append(open(f'{c.out}/{f}', 'rb').read())
    return out

def pump_both(a, b, secs):
    end = time.time() + secs
    while time.time() < end:
        for c in (a, b):
            c.pump(0.05)
            if c.state == 'play': c.send(13)  # client_tick_end: the game always has something to say

def chat(c, text):
    c.send(9, st(text) + struct.pack('>q', int(time.time() * 1000)) + struct.pack('>q', 0) + b'\x00' + vi(0) + b'\x00\x00\x00' + b'\x00')

def saw_chat(c, since, text):
    # As player chat, or as a system message from versions that sent chat that way.
    return any(text.encode() in d for pid in (67, 125) for d in packets(c, since, pid))

def server_pid():
    """The process that runs the game now: the last one the log names."""
    pids = re.findall(r'\(process (\d+)\)', log_text())
    return int(pids[-1]) if pids else FIRST_PID

def update(a, b, label, pid, expect_fail=None, paused=True):
    """Ask process `pid` for a live update and check what both bots see of it. `paused`:
    the game was paused and handed over (or taken back), so the bots are shown it again."""
    before = (a.seq, b.seq)
    n_done = log_text().count('player(s) stayed connected')
    n_fail = log_text().count('Update failed')
    t0 = time.time()
    os.kill(pid, signal.SIGHUP)
    done = False
    while time.time() - t0 < 30 and not done:
        try:
            pump_both(a, b, 0.2)
        except EOFError:
            check(False, f'{label}: a bot was disconnected')
            return False
        text = log_text()
        done = text.count('player(s) stayed connected') > n_done or text.count('Update failed') > n_fail
    try:
        pump_both(a, b, 1.5)
    except EOFError:
        check(False, f'{label}: a bot was disconnected after the update')
        return False
    failed = log_text().count('Update failed') > n_fail
    if expect_fail:
        check(failed, f'{label}: the update was called off')
    else:
        check(done and not failed, f'{label}: the server reports the update done ({time.time() - t0:.1f} s)')
    for c, since, other in ((a, before[0], b), (b, before[1], a)):
        who = f'{label}: {c.name}'
        check(not packets(c, since, 33), f'{who} got no disconnect packet')
        check(not packets(c, since, 51), f'{who} got no second login packet')
        check(not packets(c, since, 85), f'{who} got no respawn packet')
        check(not packets(c, since, 74), f'{who} was not teleported')
        gone = [e for d in packets(c, since, 79) for e in removed(d)]
        if not paused:
            check(other.id not in gone and not packets(c, since, 47), f'{who} noticed nothing (the other player stays, no chunks are sent again)')
            continue
        check(other.id in gone, f'{who} was told to forget the other player (entity {other.id})')
        again = [rvi(d, 0)[0] for d in packets(c, since, 1)]
        check(other.id in again, f'{who} was shown the other player again with the same entity id')
        chunks = packets(c, since, 47)
        check(len(chunks) >= 100, f'{who} got its chunks again ({len(chunks)})')
        check(len(packets(c, since, 19)) >= 1, f'{who} got its inventory again')
    return True

def removed(d):
    n, j = rvi(d, 0); out = []
    for _ in range(n):
        e, j = rvi(d, j); out.append(e)
    return out

def block_updates(c, since):
    out = {}
    for d in packets(c, since, 9):
        p = struct.unpack('>q', d[:8])[0]
        out[unpos(p)] = rvi(d, 8)[0]
    for d in packets(c, since, 87):
        out.update(javabot.section_blocks(d))
    return out

def play_checks(a, b, label, x):
    """Things only a working game answers: blocks, movement, chat, inventory."""
    since = (a.seq, b.seq)
    a.place('stone', x, -60, 3)
    pump_both(a, b, 0.6)
    check(block_updates(b, since[1]).get((x, -60, 3), 0) != 0, f'{label}: Bob sees the block Alice places at {x} -60 3')
    a.move(1.5 + (x % 3) * 0.25, -60.0, 0.5)
    pump_both(a, b, 0.6)
    moved = [d for d in packets(b, since[1], 36) + packets(b, since[1], 55) + packets(b, since[1], 56) if rvi(d, 0)[0] == a.id]
    check(len(moved) > 0, f'{label}: Bob sees Alice move')
    text = f'hello {label.replace(" ", "-")}'
    chat(a, text)
    pump_both(a, b, 0.6)
    check(saw_chat(b, since[1], text), f'{label}: Bob gets Alice\'s chat message')

FIRST_PID = int(re.search(r'server pid (\d+)', log_text()).group(1)) if 'server pid' in log_text() else None
if FIRST_PID is None:
    sys.exit('the server log must start with a line "server pid <n>"')

a = javabot.join('Alice')
b = javabot.join('Bob')
check(a.id and b.id and a.id != b.id, f'both bots joined (entities {a.id}, {b.id})')
ids = (a.id, b.id)
# New players appear somewhere around the spawn point (the respawn_radius game rule): the
# script works at the spawn point itself. They walk there: more than ten blocks in one go is
# "moved too quickly", and the server puts them back.
starts = [list(c.pos) for c in (a, b)]
for step in range(1, 6):
    for c, (x, _, z) in zip((a, b), starts):
        c.move(x + (0.5 - x) * step / 5, -60.0, z + (0.5 - z) * step / 5)
    pump_both(a, b, 0.1)
pump_both(a, b, 0.3)
a.creative(37, 'diamond', 7)
pump_both(a, b, 0.3)
play_checks(a, b, 'before', 2)

if BAD:
    # A new binary that answers the check and then fails to start: the game is never paused.
    target = os.readlink(f'/proc/{FIRST_PID}/exe')
    saved = target + '.good'
    os.rename(target, saved)
    try:
        import shutil
        shutil.copy(BAD, target); os.chmod(target, 0o755)
        update(a, b, 'broken binary', FIRST_PID, expect_fail=True, paused=False)
        check(server_pid() == FIRST_PID, 'broken binary: the old process still runs the game')
        play_checks(a, b, 'after broken binary', 7)
        # The real binary, failing after the old process paused and saved for it: the old
        # process takes the game and both connections back.
        with open(target, 'w') as f:
            f.write(f'#!/bin/sh\nif [ "$1" = "--upgrade-check" ]; then exec "{saved}" "$@"; fi\nFLINT_TEST_UPGRADE_FAIL=1 exec "{saved}" "$@"\n')
        os.chmod(target, 0o755)
        update(a, b, 'failed update', FIRST_PID, expect_fail=True)
    finally:
        os.replace(saved, target)
    check(server_pid() == FIRST_PID, 'failed update: the old process still runs the game')
    play_checks(a, b, 'after failed update', 3)

update(a, b, 'update 1', server_pid())
pid1 = server_pid()
check(pid1 != FIRST_PID, f'update 1: a new process runs the game ({FIRST_PID} -> {pid1})')
check((a.id, b.id) == ids, 'update 1: entity ids are unchanged')
play_checks(a, b, 'after update 1', 4)
since = b.seq
a.dig(2, -60, 3)
pump_both(a, b, 0.6)
check(block_updates(b, since).get((2, -60, 3), 1) == 0, 'after update 1: the block placed before the update is there to break')
since = a.seq
a.creative(38, 'dirt', 3); a.pump(0.3)

update(a, b, 'update 2', pid1)
pid2 = server_pid()
check(pid2 not in (FIRST_PID, pid1), f'update 2: a third process runs the game ({pid1} -> {pid2})')
play_checks(a, b, 'after update 2', 5)

# Leaving still works through two relays: Bob is told Alice left.
since = b.seq
a.sock.close()
b.pump(1.5)
gone = [e for d in packets(b, since, 79) for e in removed(d)]
check(a.id in gone, 'after update 2: Bob sees Alice leave')
check(len(packets(b, since, 71)) >= 1, 'after update 2: Alice leaves the tab list')
# A player who joins now talks to the new process directly.
c = javabot.join('Carol')
check(c.id is not None and c.id not in ids, f'after update 2: a new player joins (entity {c.id})')
since = b.seq
chat(c, 'hello from carol')
pump_both(b, c, 0.6)
check(saw_chat(b, since, 'hello from carol'), 'after update 2: Bob (relayed) hears Carol (direct)')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
