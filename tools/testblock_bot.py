# Java check of the test block and test instance block screens against a creative-mode
# Flint (or a vanilla server: the run prints a report, and the two reports should match):
# the test block screen sets the block's mode and message, the test instance block screen
# answers Query with the test's description and its structure's size, and Set, Save,
# Reset and Run store the screen's fields and act on the test.
#
# The server runs offline, on a flat world, with RCON on (the bot makes itself an operator
# in creative mode through it):
#   python3 tools/testblock_bot.py host port rcon_port rcon_password outdir
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity'))
import javabot
from javabot import vi, st, pos_long
from interactbot import Bot, ITEM, nbt, plain, nbt_string
from vanilla_run import Rcon

SET_TEST_BLOCK, TEST_INSTANCE_ACTION, TEST_INSTANCE_STATUS = 61, 65, 130
INIT, QUERY, SET, RESET, SAVE, EXPORT, RUN = range(7)

class TestBot(Bot):
    def extra(self, pid, data):
        if pid == TEST_INSTANCE_STATUS:
            c, j = nbt(data)
            size = None
            if data[j]:
                v = []; j += 1
                for _ in range(3):
                    n, j = javabot.rvi(data, j); v.append(n)
                size = tuple(v)
            self.events.append(('status', plain(c), size))
        super().extra(pid, data)

def instance_action(bot, pos, action, test=None, size=(0, 0, 0), rotation=0, ignore_entities=False, status=0, error=None):
    bot.send(TEST_INSTANCE_ACTION, pos_long(*pos) + vi(action)
             + (b'\x01' + st(test) if test else b'\x00')
             + b''.join(vi(n) for n in size) + vi(rotation) + bytes([ignore_entities]) + vi(status)
             + (b'\x01' + nbt_string(error) if error is not None else b'\x00'))

def report(bot, what):
    bot.pump(0.6)
    seen = []
    for e in bot.events:
        if e[0] == 'status': seen.append(f'status {e[1]!r} size {e[2]}')
        elif e[0] == 'chat': seen.append(f'chat {e[1]!r}')
        elif e[0] == 'block_update':
            o = bot.origin
            seen.append(f'block {tuple(e[1][i] - o[i] for i in range(3))} {javabot_state(e[2])}')
        elif e[0] == 'block_entity':
            o = bot.origin
            d = nbt(e[3])[0]
            if isinstance(d, dict): d = {k: v for k, v in sorted(d.items())}
            seen.append(f'block_entity {tuple(e[1][i] - o[i] for i in range(3))} {d}')
    print(f'== {what}')
    for s in seen: print('  ', s)
    bot.fresh()

def javabot_state(sid):
    from interactbot import STATE
    s = STATE.get(sid)
    return f'{s[0]}{sorted(s[1].items())}' if s else sid

def main():
    host, port, rport, rpass, out = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5]
    javabot.setup(host, port, out, ITEM)
    rc = Rcon(rport, rpass)
    a = TestBot('Tester', f'{out}/Tester').join()
    rc.cmd('op Tester'); rc.cmd('gamemode creative Tester')
    x, y, z = a.origin
    T, I, G = (x + 2, y, z), (x + 2, y, z + 4), (x + 3, y + 1, z + 5)
    rc.cmd(f'fill {x+1} {y} {z-2} {x+8} {y+5} {z+10} air')
    rc.cmd(f'setblock {T[0]} {T[1]} {T[2]} test_block')
    rc.cmd(f'setblock {I[0]} {I[1]} {I[2]} test_instance_block')
    a.pump(0.5); a.fresh()

    a.send(SET_TEST_BLOCK, pos_long(*T) + vi(2) + st('it broke')); report(a, 'test block: fail, message')
    a.send(SET_TEST_BLOCK, pos_long(*T) + vi(3) + st('')); report(a, 'test block: accept, no message')
    a.send(SET_TEST_BLOCK, pos_long(*I) + vi(1) + st('x')); report(a, 'test block screen on another block')

    instance_action(a, I, QUERY, 'minecraft:always_pass'); report(a, 'query always_pass')
    instance_action(a, I, INIT, 'minecraft:always_pass'); report(a, 'init always_pass')
    instance_action(a, I, QUERY); report(a, 'query with no test')
    instance_action(a, I, QUERY, 'bot:none'); report(a, 'query an unknown test')
    instance_action(a, I, SET, 'minecraft:always_pass', (1, 1, 1), 1, True, 2); report(a, 'set')
    instance_action(a, I, SET, 'bot:saved', (2, 1, 2), 0, True, 0); report(a, 'set a test nobody has')
    rc.cmd(f'setblock {G[0]} {G[1]} {G[2]} gold_block'); a.pump(0.3); a.fresh()
    instance_action(a, I, SAVE, 'bot:saved', (2, 1, 2), 0, True, 0); report(a, 'save')
    instance_action(a, I, EXPORT, 'bot:saved', (2, 1, 2), 0, True, 0); report(a, 'export')
    instance_action(a, I, RESET, 'bot:saved', (2, 1, 2), 0, True, 0); report(a, 'reset with the saved structure')
    instance_action(a, I, RUN, None, (2, 1, 2), 0, True, 0); report(a, 'run with no test')
    instance_action(a, I, RUN, 'minecraft:always_pass', (1, 1, 1), 0, True, 0); a.pump(1.5); report(a, 'run always_pass')

    rc.cmd('gamemode survival Tester'); a.pump(0.3); a.fresh()
    instance_action(a, I, QUERY, 'minecraft:always_pass'); report(a, 'query by a player in survival')
    a.send(SET_TEST_BLOCK, pos_long(*T) + vi(0) + st('no')); report(a, 'test block by a player in survival')

if __name__ == '__main__':
    main()
