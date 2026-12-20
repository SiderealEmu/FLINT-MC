# Java plugin test: two bots play on a server running the showcase plugin
# (plugin-sdk/examples/showcase) and check that what it does reaches them: welcome message
# and title, its commands in the command tree, replies, tab completion, the chat filter,
# protected gold blocks, no TNT, timers, saved data, /plugins and reload.
#
# The server runs in offline mode on a flat creative world with the plugin in plugins/ and
# ops.json naming PlugOp at level 4:
#   python3 tools/plugin_bot.py ops > <server folder>/ops.json
#   python3 tools/plugin_bot.py host port outdir <server folder>
import sys, os, json, struct, time
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, st
from command_bot import Bot, offline_uuid, text

RESULTS = []

def expect(cond, what):
    RESULTS.append(bool(cond))
    return javabot.expect(cond, what)

def join(name, out):
    b = Bot(name, f'{out}/{name}')
    for _ in range(80):
        b.pump(0.05)
        if b.pos and b.id: break
    b.pump(0.6)
    return b

def suggestions(bot, line, tr=9):
    bot.pk.clear()
    bot.send(15, vi(tr) + st(line))
    bot.pump(0.5)
    sug = bot.got(16)
    if not sug: return None
    d = sug[-1]; t, j = rvi(d, 0); start, j = rvi(d, j); ln, j = rvi(d, j); n, j = rvi(d, j)
    names = []
    for _ in range(n):
        k, j = rvi(d, j); names.append(d[j:j+k].decode()); j += k
        if d[j]: _, j = text(d, j + 1)
        else: j += 1
    return start, names

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('PlugOp'), 'name': 'PlugOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out, folder = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
    javabot.setup(host, port, out, {})
    joins_file = os.path.join(folder, 'plugins', 'showcase', 'joins.txt')
    joins_before = int(open(joins_file).read().strip() or 0) if os.path.exists(joins_file) else 0

    op = join('PlugOp', out)
    welcome = [c for c in op.chat if 'Welcome, PlugOp!' in c]
    expect(welcome and 'Java Edition' in welcome[0], f'the plugin welcomes a Java player ({op.chat})')
    titles = [d for p, d in op.pk if p == 117]
    expect(titles and 'Hi PlugOp' in text(titles[-1], 0)[0], 'the welcome title shows')
    trees = [d for p, d in op.pk if p == 17]
    tree = trees[-1] if trees else b''
    expect(all(st(n) in tree for n in ['hello', 'spawn', 'kit', 'later', 'where', 'whereami', 'setblock-here', 'plugins']), 'plugin commands are in the command tree')

    r = op.run('hello')
    expect('Hello, PlugOp!' in ''.join(r), f'/hello replies ({r})')
    r = op.run('hello Steve')
    expect('Hello, Steve!' in ''.join(r), f'/hello takes an argument ({r})')

    user = join('PlugUser', out)
    expect(any('Welcome, PlugUser!' in c for c in user.chat), f'a second player is welcomed ({user.chat})')
    utree = ([d for p, d in user.pk if p == 17] or [b''])[-1]
    expect(st('hello') in utree and st('setblock-here') not in utree, 'a regular player sees the open commands but not the operator one')
    r = user.run('setblock-here minecraft:stone')
    expect(any('Unknown or incomplete command' in x for x in r), f'a regular player cannot use the operator command ({r})')

    s = suggestions(op, '/hello Plug')
    expect(s and s[0] == 7 and s[1] == ['PlugOp', 'PlugUser'], f'tab completion asks the plugin ({s})')
    s = suggestions(op, '/plugins ')
    expect(s and s[1] == ['list', 'reload'], f'/plugins completes its subcommands ({s})')

    r = op.run('where')
    expect(any(x.startswith('You are at ') and 'Creative' in x for x in r), f'/where reads the player ({r})')
    r = op.run('whereami')
    expect(any(x.startswith('You are at ') for x in r), f'aliases work ({r})')

    op.chat.clear(); user.chat.clear()
    op.send(9, st('oh darn it'))
    op.pump(0.5); user.pump(0.2)
    expect(any('<PlugOp> oh d*rn it' in c for c in user.chat), f'the plugin rewrites chat ({user.chat})')
    op.chat.clear(); user.chat.clear()
    op.send(9, st('!just me'))
    op.pump(0.5); user.pump(0.2)
    expect(any('(only you can see this) just me' in c for c in op.chat) and not any('just me' in c for c in user.chat), f'the plugin keeps a message private (op {op.chat}, user {user.chat})')

    r = op.run('kit', 0.8)
    expect(any('You now have 3 diamonds' in x for x in r), f'/kit gives items ({r})')
    slots = [d for p, d in op.pk if p == 21]
    expect(len(slots) >= 2, f'/kit updates inventory slots ({len(slots)})')

    r = op.run('later', 1.2)
    expect(any('See you in half a second' in x for x in r) and any('Later!' in x for x in r), f'a plugin timer fires ({r})')

    # Protected gold block: break it in creative, the server puts it back.
    y = int(op.pos[1]) - 1
    op.run(f'setblock 4 {y} 4 minecraft:gold_block')
    op.pk.clear()
    op.dig(4, y, 4)
    op.pump(0.6)
    back = [d for d in op.got(9) if javabot.unpos(struct.unpack('>q', d[:8])[0]) == (4, y, 4)]
    bar = [text(d, 0)[0] for p, d in op.pk if p == 125 and d[-1] == 1]
    expect(back and any('Gold blocks are protected' in b for b in bar), f'breaking a gold block is cancelled (updates {len(back)}, action bar {bar})')
    r = op.run(f'execute if block 4 {y} 4 minecraft:gold_block')
    expect(any('Test passed' in x for x in r), f'the gold block is still there ({r})')
    op.run(f'setblock 5 {y} 5 minecraft:stone')
    op.pk.clear()
    op.dig(5, y, 5)
    op.pump(0.6)
    r = op.run(f'execute if block 5 {y} 5 minecraft:air')
    expect(any('Test passed' in x for x in r), f'other blocks still break ({r})')

    # No TNT: placing it is cancelled and the item stays.
    op.run('clear')
    op.run('give PlugOp minecraft:tnt')
    op.pump(0.3)
    op.chat.clear()
    op.use_on(1, y, 2, 1)
    op.pump(0.6)
    tnt_msg = list(op.chat)
    r = op.run(f'execute if block 1 {y + 1} 2 minecraft:air')
    expect(any('No TNT here!' in c for c in tnt_msg) and any('Test passed' in x for x in r), f'placing TNT is cancelled ({tnt_msg} {r})')
    r = op.run('clear PlugOp minecraft:tnt')
    expect(any('Removed 1 item' in x for x in r), f'the TNT stays in the inventory ({r})')

    r = op.run('setblock-here minecraft:glass')
    expect(any('Now minecraft:glass' in x for x in r), f'the plugin sets and reads blocks ({r})')

    r = op.run('plugins')
    expect(any('showcase 0.1.0' in x for x in r), f'/plugins lists the plugin ({r})')

    op.run(f'tp PlugOp 20 {y + 5} 20', 0.4)
    r = op.run('spawn', 0.8)
    expect(any('Whoosh!' in x for x in r) and op.pos and abs(op.pos[0] - 20) > 5, f'/spawn teleports ({r}, {op.pos})')

    # Fall damage is cancelled (after spawn protection runs out): fall ten blocks.
    op.run('gamemode survival')
    op.pump(3.2)
    x, y0, z = op.pos
    op.run(f'tp PlugOp {x} {y0 + 10} {z}', 0.5)
    op.chat.clear()
    for k in range(1, 11):
        op.move(x, y0 + 10 - k, z, ground=(k == 10)); op.pump(0.06)
    op.pump(0.5)
    saved = [c for c in op.chat if 'No fall damage here' in c]
    expect(saved and getattr(op, 'health', 20.0) == 20.0, f'the plugin cancels fall damage ({saved}, health {getattr(op, "health", None)})')
    op.run('gamemode creative')
    # Other damage still happens: /kill reaches the plugin's death event.
    op.run('kill PlugUser', 0.6)
    log = open(os.path.join(folder, 'flint.log')).read() if os.path.exists(os.path.join(folder, 'flint.log')) else ''
    expect('[showcase] PlugUser died: PlugUser was killed' in log, 'the plugin hears about deaths')

    joins_now = int(open(joins_file).read().strip()) if os.path.exists(joins_file) else -1
    expect(joins_now == joins_before + 2, f'the plugin saves data in its folder ({joins_before} -> {joins_now})')

    r = op.run('plugins reload', 1.0)
    expect(any('Reloaded 1 plugin(s)' in x for x in r), f'/plugins reload ({r})')
    r = op.run('hello')
    expect('Hello, PlugOp!' in ''.join(r), f'commands work after a reload ({r})')
    r = user.run('plugins reload')
    expect(not any('Reloaded' in x for x in r), f'a regular player cannot reload ({r})')

    op.sock.close(); user.sock.close()

if __name__ == '__main__':
    main()
    if RESULTS:
        print(f'{sum(RESULTS)}/{len(RESULTS)} passed')
        sys.exit(0 if all(RESULTS) else 1)
