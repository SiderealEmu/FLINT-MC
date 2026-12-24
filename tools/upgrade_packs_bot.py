# Live updates after plugins and data packs changed under the running server (Java 26.4.1):
# when does the update go ahead, when is it refused, and does live-updates.log say why?
#
#   python3 tools/upgrade_packs_bot.py <flint> <cache folder> <new folder> <java port> <plugins folder>
#
# It starts Flint itself, in the new folder. The plugins folder is where the example plugins
# were built (plugin-sdk/target/wasm32-wasip2/release: `runes` brings enchantments).
import json, os, re, shutil, signal, subprocess, sys, time
import javabot
from javabot import expect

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
javabot.setup('127.0.0.1', PORT, f'{DIR}/packets', {'stone': 1})
ok = True

answer = javabot.Client.on_packet

def on_packet(self, pid, data):
    if self.state == 'config' and pid == 9:
        self.send(6, data[:16] + b'\x00')  # the pack built from what plugins add: loaded
    answer(self, pid, data)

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
finally:
    os.kill(pid(), signal.SIGTERM)
    server.wait(20)
print('ALL PASS' if ok else 'FAILED')
sys.exit(not ok)
