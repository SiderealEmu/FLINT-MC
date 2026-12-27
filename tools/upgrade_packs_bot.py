# Live updates after plugins and data packs changed under the running server (Java 26.4.1):
# are they told again of what their games learned on joining, and does live-updates.log say why an
# update did not happen? (For Bedrock, and for updates that have to wait: bedrock_tests/brejoin.js.)
#
#   python3 tools/upgrade_packs_bot.py <flint> <cache folder> <new folder> <java port> <plugins folder>
#
# It starts Flint itself, in the new folder. The plugins folder is where the example plugins
# were built (plugin-sdk/target/wasm32-wasip2/release: `runes` brings enchantments).
import json, os, re, shutil, signal, struct, subprocess, sys, time
import javabot
from javabot import expect, rvi, st, vi

FLINT, CACHE, DIR, PORT, PLUGINS = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5]
os.makedirs(DIR)
DIR = os.path.abspath(DIR)
shutil.copytree(CACHE, f'{DIR}/cache')
shutil.copy(FLINT, f'{DIR}/flint')
os.makedirs(f'{DIR}/plugins')
open(f'{DIR}/flint.toml', 'w').write(f'''online_mode = false
level_type = "flat"
gamemode = "creative"
[java]
bind = "127.0.0.1:{PORT}"
[bedrock]
bind = "127.0.0.1:{PORT}"
lan_visibility = false
nethernet = false
''')
PLUGINS = os.path.abspath(PLUGINS)
LAMPS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'plugin-sdk', 'js', 'examples')
javabot.setup('127.0.0.1', PORT, f'{DIR}/packets', {'stone': 1})
ok = True

answer = javabot.Client.on_packet

def on_packet(self, pid, data):
    if self.state == 'config' and pid == 9:
        self.send(6, data[:16] + b'\x00')  # the pack built from what plugins add: loaded
        self.has_pack = data[:16]
    if self.state == 'config' and pid == 8:
        self.packs.append(('gone', data[1:17]))
    if self.state == 'config' and pid == 7:
        # The entries of a registry, by their names.
        n, j = rvi(data, 0); of = data[j:j + n].decode(); j += n
        count, j = rvi(data, j)
        n, j = rvi(data, j)
        self.told.append((of, count, data))
    if self.state == 'play' and pid == 51:
        self.logins += 1
    if self.state == 'play' and pid == 108:
        self.hand = data[0]
    if self.state == 'play' and pid == 83:
        # Another one, after an update: loaded as well.
        self.packs.append(('new', data[:16])); self.has_pack = data[:16]
        self.send(50, data[:16] + b'\x00')
    if self.state == 'play' and pid == 82:
        self.packs.append(('gone', data[1:17]))
    if pid == (1 if self.state == 'config' else 25) and data[1:].startswith(b'flint:blocks'):
        # The plugins' blocks, for the companion mod: {name: (what carries it, hardness)}.
        self.tables.append(table(data))
        if self.has_mod:
            self.send(2 if self.state == 'config' else 22, st('flint:hello') + vi(rvi(data, 13)[0]))
    answer(self, pid, data)

def table(data):
    _, j = rvi(data, 13)
    count, j = rvi(data, j)
    blocks = {}
    for _ in range(count):
        n, j = rvi(data, j); name = data[j:j + n].decode(); j += n
        carrier, j = rvi(data, j); _, j = rvi(data, j)
        hardness = round(struct.unpack('>f', data[j:j + 4])[0], 3); j += 5
        n, j = rvi(data, j); j += n
        _, j = rvi(data, j); j += 1
        blocks.setdefault(name, []).append((carrier, hardness))
    return blocks

# Whether the bots answer as a game with the companion mod does, and what they were told of blocks.
javabot.Client.has_mod = False
javabot.Client.tables = property(lambda self: self.__dict__.setdefault('_tables', []))
# The pack it has, and those that came and went as it played.
javabot.Client.has_pack = None
javabot.Client.packs = property(lambda self: self.__dict__.setdefault('_packs', []))

# How often it was let into the world, and the registries it was told of: (name, how many, all).
javabot.Client.logins = 0
javabot.Client.told = property(lambda self: self.__dict__.setdefault('_told', []))

javabot.Client.on_packet = on_packet

def enchantments(bot):
    """What the bot was told of them last."""
    return next((data for of, _, data in reversed(bot.told) if of == 'minecraft:enchantment'), b'')

def check(cond, what):
    global ok
    ok &= bool(expect(cond, what))

def text(name):
    try:
        return open(f'{DIR}/{name}', errors='replace').read()
    except FileNotFoundError:
        return ''

server = subprocess.Popen(['./flint', 'flint.toml'], cwd=DIR, stdin=subprocess.DEVNULL, stderr=open(f'{DIR}/server.log', 'w'))
end = time.time() + 60
while 'Flint ready' not in text('server.log') and time.time() < end:
    time.sleep(0.1)

def pid():
    """The process that runs the game now."""
    pids = re.findall(r'\(process (\d+)\)', text('server.log'))
    return int(pids[-1]) if pids else server.pid

def update(bot=None):
    """Ask for an update; what the file says came of it."""
    before, t0 = len(text('live-updates.log')), time.time()
    os.kill(pid(), signal.SIGHUP)
    while time.time() - t0 < 60:
        bot.pump(0.1) if bot else time.sleep(0.1)
        said = text('live-updates.log')[before:].splitlines()
        if any('] Updated to' in l or '] Update failed' in l for l in said):
            break
    if bot:
        bot.pump(1)
    print('   ', *said, sep='\n    ')
    return said[-1] if said else ''

def put(more=b''):
    """The program in place in one step, as an installer does it; with `more` at its end it is another one."""
    shutil.copy(FLINT, f'{DIR}/flint.new')
    open(f'{DIR}/flint.new', 'ab').write(more)
    os.rename(f'{DIR}/flint.new', f'{DIR}/flint')

def pack(sharpness):
    """A data pack in the world that changes how good Sharpness can be."""
    p = f'{DIR}/world/datapacks/p'
    os.makedirs(f'{p}/data/minecraft/enchantment', exist_ok=True)
    json.dump({'pack': {'min_format': 129, 'max_format': 129, 'description': 'test'}}, open(f'{p}/pack.mcmeta', 'w'))
    json.dump({'description': 'Sharpness', 'supported_items': 'minecraft:diamond_sword', 'weight': 10, 'max_level': sharpness, 'anvil_cost': 1, 'slots': ['mainhand'],
               'min_cost': {'base': 1, 'per_level_above_first': 11}, 'max_cost': {'base': 21, 'per_level_above_first': 11}}, open(f'{p}/data/minecraft/enchantment/sharpness.json', 'w'))

def disconnected(bot):
    try:
        bot.pump(0.5)
        return any(f.split('_')[1] == 'play' and int(f[:-4].split('_')[2], 16) == 33 for f in os.listdir(bot.out))
    except (EOFError, OSError):
        return True

try:
    a = javabot.join('Alice')
    check('Updated to' in update(a), 'nothing changed: the update goes ahead')
    pack(7)
    check('Updated to' in update(a), 'a pack changes what an enchantment does: the update goes ahead with a player online')
    check(not disconnected(a), 'the player stayed')

    check(a.logins == 1 and b'runes:' not in enchantments(a), 'and was told nothing again so far')

    # What a game was told on joining is another thing now: it is told again, and stays connected.
    def stays(bot, what, again):
        """An update with the bot online: whether it went through the lists again."""
        name, was, chat, told, at = bot.name, bot.logins, len(text('server.log')), bot.id, list(bot.pos)
        said = update(bot)
        check('Updated to' in said and ('told anew' in said) == again, f'{what}: the update goes ahead')
        end = time.time() + 10
        while time.time() < end and bot.logins < was + again:
            bot.pump(0.2)
        bot.pump(1)
        check(not disconnected(bot) and bot.state == 'play', f'{name} stayed connected')
        check(bot.logins == was + again, f'{name} was ' + ('let into the world again' if again else 'told nothing again'))
        check(bot.id == told and max(abs(p - q) for p, q in zip(bot.pos, at)) < 0.1, f'{name} is who and where they were')
        lines = [l for l in text('server.log')[chat:].splitlines() if 'the game' in l and name in l]
        check(not lines, f'nobody hears that {name} left or joined: {lines}')
        return said

    b = javabot.join('Bob')
    # (A slot of the hotbar that is not the first, which a new world begins with.)
    a.send(54, struct.pack('>h', 4))
    a.pump(0.5)
    shutil.copy(f'{PLUGINS}/runes.wasm', f'{DIR}/plugins/runes.wasm')
    a.hand = None
    stays(a, 'a plugin brings enchantments', True)
    check(a.hand == 4, 'what they had in hand is in their hand')
    check(b'runes:' in enchantments(a), 'the player\'s game knows of them now')
    b.pump(3)
    check(b.logins == 2 and b'runes:' in enchantments(b) and not disconnected(b), 'and so does the other one\'s')
    b.sock.close()
    a.pump(1)
    stays(a, 'nothing changed', False)
    os.remove(f'{DIR}/plugins/runes.wasm')
    stays(a, 'without the plugin the numbers of the others move', True)
    check(b'runes:' not in enchantments(a), 'the player\'s game has forgotten them')
    shutil.copy(f'{PLUGINS}/runes.wasm', f'{DIR}/plugins/runes.wasm')
    stays(a, 'they come back', True)
    a.sock.close()
    time.sleep(1)
    b = javabot.join('Bob')

    # What stops the new version is told by the old one, not only that it stopped.
    settings = text('flint.toml')
    open(f'{DIR}/flint.toml', 'w').write('online_mode = "perhaps"\n')
    said = update(b)
    open(f'{DIR}/flint.toml', 'w').write(settings)
    check('Update failed' in said and 'online_mode' in said, 'settings that cannot be read: the reason is in the file')
    check('online_mode' in text('server.log').split('Update failed')[-1], 'and in what the server says')
    check(not disconnected(b), 'the player stayed')

    # The companion mod is told of plugins' blocks when a player joins, and again by a new
    # version that has others: it stands in nobody's way.
    b.sock.close()
    time.sleep(1)
    javabot.Client.has_mod = True
    c = javabot.join('Carol')
    check(c.tables == [], 'without plugin blocks a game with the companion mod is told of none')
    lamps = open(f'{LAMPS}/lamps.js').read()
    open(f'{DIR}/plugins/lamps.js', 'w').write(lamps)
    check('Updated to' in update(c), 'a plugin brings blocks: the update goes ahead')
    first = c.tables[-1] if c.tables else {}
    check(len(c.tables) == 1 and len(first.get('lamps:lamp', [])) == 4, f'the mod is told of them as it plays: {sorted(first)}')
    check([k for k, _ in c.packs][:1] == ['new'], 'and the game is given the pack that shows them')
    came = len(c.packs)
    check('Updated to' in update(c) and len(c.tables) == 1 and len(c.packs) == came, 'nothing changed: the mod is not told again, and no pack comes')
    open(f'{DIR}/plugins/lamps.js', 'w').write(lamps.replace('hardness: 0.3', 'hardness: 2.5'))
    check('Updated to' in update(c) and len(c.tables) == 2 and c.tables[-1]['lamps:lamp'][0][1] == 2.5, 'they are harder now: it is told again')
    open(f'{DIR}/plugins/lamps.js', 'w').write(lamps.replace('block/cut_copper', 'block/gold_block'))
    check('Updated to' in update(c) and len(c.packs) == came, 'one looks different: that waits until the player joins again')
    c.packs.clear()
    had = c.has_pack
    open(f'{DIR}/plugins/ahead.js', 'w').write(lamps)
    check('Updated to' in update(c), 'blocks come that push others from the states they had')
    check([k for k, _ in c.packs] == ['new', 'gone'] and c.packs[1][1] == had, 'the game is given the new pack, and the old one goes')
    check(len(c.tables) == 4 and len(c.tables[-1]) == 4, 'and the mod is told of them all')
    os.remove(f'{DIR}/plugins/ahead.js')
    os.remove(f'{DIR}/plugins/lamps.js')
    check('Updated to' in update(c) and c.tables[4:] == [{}], 'the plugin is gone: so are the blocks')
    check(not disconnected(c), 'the player stayed')

    # An update that Flint started by itself goes on when nobody stands in its way any more.
    open(f'{DIR}/flint.toml', 'a').write('[upgrade]\nwatch = true\n')
    check('Updated to' in update(c), 'from here on Flint looks at its file by itself')
    now, before = pid(), len(text('live-updates.log'))
    put()
    c.pump(8)
    check(pid() == now and text('live-updates.log')[before:] == '' and 'is what runs here already' in text('server.log'), 'the same program written again is no update')
    # Blocks and enchantments at once: the game loads the new pack on the way.
    os.remove(f'{DIR}/plugins/runes.wasm')
    open(f'{DIR}/plugins/lamps.js', 'w').write(lamps)
    was, came = c.logins, c.has_pack
    put(b'\0')
    end = time.time() + 30
    while time.time() < end and c.logins == was:
        c.pump(0.5)
    c.pump(1)
    check('] Updated to' in text('live-updates.log')[before:] and 'Update failed' not in text('live-updates.log')[before:], 'a new file, and all of it changes: the update goes on by itself')
    check(c.logins == was + 1 and not disconnected(c) and c.has_pack != came and len(c.tables[-1]) == 4, 'the player has the lists, the pack and the blocks of now')
finally:
    os.kill(pid(), signal.SIGTERM)
    server.wait(20)
print('ALL PASS' if ok else 'FAILED')
sys.exit(not ok)
