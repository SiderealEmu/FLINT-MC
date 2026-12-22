#!/usr/bin/env python3
# Java online mode check (26.4 login): the stand-in for Mojang's session server
# (tools/fake_services.py) plus a scripted client (tools/online_client.py) that joins.
# Start Flint with online_mode = true and [java] session_server = "http://127.0.0.1:<session
# port>", then: tools/online_bot.py <session port> <flint port> <name> [good|badsig|wrongid]
#   good     joins and reaches play with the account's UUID
#   badsig   sends a wrong signature: Flint must close before asking the session server
#   wrongid  the session server refuses the id: Flint must say "Failed to verify username!"
# Needs the Python `cryptography` package.
import os, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fake_services, javabot, online_client

SESSION_PORT, MC_PORT, NAME = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
MODE = sys.argv[4] if len(sys.argv) > 4 else 'good'
ACCOUNT = uuid.UUID('069a79f4-44e9-4726-a5be-fca90e38aaf5')
services = fake_services.Services(SESSION_PORT, fake_services.new_key(2048))

class Bot(online_client.Online):
    quiet = False
    bad_signature = MODE == 'badsig'

OUT = os.environ.get('OUT', '/tmp/cap')
javabot.setup('127.0.0.1', MC_PORT, OUT, {})
joined = False
try:
    allow = services.allow if MODE != 'wrongid' else lambda *a: None
    c = Bot(NAME, ACCOUNT, os.path.join(OUT, NAME), allow)
    for _ in range(100):
        c.pump(0.05)
        if c.pos and c.id: break
    joined = bool(c.pos and c.id)
    print('joined=%s state=%s entity=%s pos=%s' % (joined, c.state, c.id, c.pos))
except (EOFError, ConnectionError, OSError) as e:
    print('disconnected: %r' % e)
want = {'good': (True, 1), 'badsig': (False, 0), 'wrongid': (False, 1)}[MODE]
ok = (joined, len(services.asked)) == want
print('%s %s: joined=%s, session server asked %d time(s)' % ('PASS' if ok else 'FAIL', MODE, joined, len(services.asked)))
sys.exit(0 if ok else 1)
