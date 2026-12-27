# Live updates after plugins and data packs changed under the running server (Java 26.4.1):
# when does the update go ahead, when is it refused, and does live-updates.log say why?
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

javabot.Client.on_packet = on_packet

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

    now = pid()
    shutil.copy(f'{PLUGINS}/runes.wasm', f'{DIR}/plugins/runes.wasm')
    said = update(a)
    check('Update failed' in said and 'the enchantment runes:' in said and 'Java players' in said, 'a plugin brings enchantments a player was never told of: refused, and the file says why')
    check(pid() == now and not disconnected(a), 'the old version runs on, and the player stayed')
    a.sock.close()
    time.sleep(1)
    check('Updated to' in update(), 'with nobody online the same update goes ahead')
    b = javabot.join('Bob')
    check(b.id is not None, 'a player joins the new version')
    check('Updated to' in update(b), 'whoever was told of them can be carried on')
    os.remove(f'{DIR}/plugins/runes.wasm')
    said = update(b)
    check('Update failed' in said, 'without the plugin the numbers of the others move: refused')
    shutil.copy(f'{PLUGINS}/runes.wasm', f'{DIR}/plugins/runes.wasm')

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
    os.remove(f'{DIR}/plugins/runes.wasm')
    put(b'\0')
    c.pump(12)
    said = text('live-updates.log')[before:]
    check(said.count('Update failed') == 1 and 'tries again by itself' in said, 'a new file, and a player who cannot go on: refused once, and said what comes')
    c.sock.close()
    end = time.time() + 30
    while time.time() < end and '] Updated to' not in text('live-updates.log')[before:]:
        time.sleep(0.2)
    print(text('live-updates.log')[before:])
    check('] Updated to' in text('live-updates.log')[before:], 'the player leaves, and the update goes on')
finally:
    os.kill(pid(), signal.SIGTERM)
    server.wait(20)
print('ALL PASS' if ok else 'FAILED')
sys.exit(not ok)
