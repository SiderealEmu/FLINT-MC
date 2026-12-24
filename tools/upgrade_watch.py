# A Java 26.4.1 bot that stays connected while something else updates the server (the
# Bedrock check tools/bedrock_tests/bupgrade.js, for a run with both editions online), then
# reports what it saw: no disconnect, no second login, and the Bedrock players' chat from
# after each update.
#
#   python3 tools/upgrade_watch.py <host> <port> <out-dir> <stay seconds>
import os, struct, sys, time
import javabot
from javabot import expect, st, vi

HOST, PORT, OUT, STAY = sys.argv[1], int(sys.argv[2]), sys.argv[3], float(sys.argv[4])
javabot.setup(HOST, PORT, OUT, {})
ok = True

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

def packets(c, pid):
    out = []
    for f in sorted(os.listdir(c.out)):
        seq, state, p = f[:-4].split('_')
        if state == 'play' and int(p, 16) == pid:
            out.append(open(f'{c.out}/{f}', 'rb').read())
    return out

c = javabot.join('JavaWatcher')
check(bool(c.id), f'the Java bot joined (entity {c.id})')
end = time.time() + STAY
alive, n = True, 0
while time.time() < end and alive:
    try:
        c.pump(0.5)
    except EOFError:
        alive = False
    n += 1
    if n % 4 == 0:
        text = f'java still here {n // 4}'
        c.send(9, st(text) + struct.pack('>q', int(time.time() * 1000)) + struct.pack('>q', 0) + b'\x00' + vi(0) + b'\x00\x00\x00' + b'\x00')
check(alive, 'the Java bot stayed connected the whole time')
check(not packets(c, 33), 'it got no disconnect packet')
check(len(packets(c, 51)) == 1, 'it got no second login packet')
check(not packets(c, 85), 'it got no respawn packet')
# (As player chat, or as a system message from versions that sent chat that way.)
chat = b'\n'.join(packets(c, 67) + packets(c, 125))
for k in (1, 2):
    check(f'hello after update {k}'.encode() in chat, f'it got a Bedrock player\'s chat after update {k}')
check(len(packets(c, 47)) >= 300, f'its chunks came again after each update ({len(packets(c, 47))} chunk packets)')
sys.exit(0 if ok else 1)
