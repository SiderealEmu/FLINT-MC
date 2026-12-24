#!/usr/bin/env python3
"""Calls everything the plugin API has with random values, on a server of its own.

    python3 tools/plugin_fuzz/run.py target/release/flint --seed 5 --secs 60 [--skip kick,explode]

See README.md. The folder (--dir) is made anew each time, but for the plugin and Mojang's files.
"""
import argparse, json, os, re, shutil, signal, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(REPO, 'tools'))

CONFIG = '''fit_to_machine = false
online_mode = false
level_type = "flat"
gamemode = "creative"
difficulty = "easy"
view_distance = 6
[java]
bind = "127.0.0.1:{java}"
[bedrock]
bind = "127.0.0.1:{bedrock}"
'''


def words(cache):
    """The names of items, blocks and so on, from the texts in Flint's cache."""
    version = max(d for d in os.listdir(cache) if d.startswith('vanilla-'))
    with open(os.path.join(cache, version, 'lang_en.json'), encoding='utf-8') as f:
        texts = json.load(f)
    found = {}
    for key in texts:
        if m := re.fullmatch(r'(item|block|entity|effect|enchantment|biome)\.minecraft\.([a-z0-9_]+)', key):
            found.setdefault(m[1], []).append('minecraft:' + m[2])
    return {k: sorted(v) for k, v in found.items()}


def build(work, cache):
    """The plugin, with a copy of the SDK that lets NaN through, as a plugin in Rust could."""
    sdk = os.path.join(work, 'plugin-sdk')
    shutil.rmtree(sdk, ignore_errors=True)
    shutil.copytree(os.path.join(REPO, 'plugin-sdk/js'), os.path.join(sdk, 'js'), symlinks=True)
    shutil.copytree(os.path.join(REPO, 'plugin-sdk/wit'), os.path.join(sdk, 'wit'))
    shutil.copy(os.path.join(REPO, 'plugin-sdk/defaults.json'), sdk)
    convert = os.path.join(sdk, 'js/sdk/convert.js')
    with open(convert) as f:
        text = f.read()
    refused = " || Number.isNaN(value)"
    assert refused in text, 'convert.js refuses NaN in another way now'
    with open(convert, 'w') as f:
        f.write(text.replace(refused, ''))
    mess = os.path.join(work, 'mess')
    shutil.copytree(HERE, mess, dirs_exist_ok=True, ignore=shutil.ignore_patterns('*.py', '*.md', '__pycache__'))
    with open(os.path.join(mess, 'words.json'), 'w') as f:
        json.dump(words(cache), f)
    subprocess.run(['node', 'flint-plugin.mjs', 'build', mess, '--out', os.path.join(work, 'mess.wasm')], cwd=os.path.join(sdk, 'js'), check=True)


def player(port, end, out):
    """A Java player who stands there, so that calls have somebody to be about."""
    import javabot
    javabot.HOST, javabot.PORT = '127.0.0.1', port

    class Bot(javabot.Client):
        # (The bots' own way keeps every packet as a file.)
        def pump(self, secs):
            stop = time.time() + secs
            while time.time() < stop:
                try:
                    data = self.sock.recv(1 << 16)
                    if not data:
                        raise EOFError('the server hung up')
                    self.buf += data
                except TimeoutError:
                    pass
                for pid, data in self.frames():
                    try:
                        self.on_packet(pid, data)
                    except (EOFError, OSError):
                        raise
                    except Exception as e:
                        print('the player cannot read packet', pid, repr(e)[:100], data[:40].hex(), flush=True)
                self.events.clear()
                self.sounds.clear()
    while time.time() < end:
        try:
            bot = Bot('Alex', out)
            while time.time() < end:
                bot.pump(0.5)
                if bot.state == 'play' and getattr(bot, 'health', 20) <= 0:
                    bot.send(12, b'\0')
                    bot.health = 20
        except (EOFError, OSError) as e:
            print('the player was sent away:', repr(e)[:100], flush=True)
            time.sleep(1)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('flint')
    p.add_argument('--dir', default='/tmp/flint_plugin_fuzz')
    p.add_argument('--cache', default=os.path.join(REPO, 'cache'), help="a server's cache folder, with Mojang's files")
    p.add_argument('--java', type=int, default=25590)
    p.add_argument('--bedrock', type=int, default=19190)
    p.add_argument('--secs', type=int, default=60)
    p.add_argument('--seed', type=int, default=1)
    p.add_argument('--each', type=int, default=20, help='calls a tick')
    p.add_argument('--from', type=int, default=0, dest='first', help='the number of the first call')
    p.add_argument('--until', type=int, default=0, help='and of the last (0: none)')
    p.add_argument('--skip', default='', help='calls to leave out: explode,runCommandAs')
    p.add_argument('--only', default='', help='the only calls to make')
    p.add_argument('--with', nargs='*', default=[], dest='others', help='other plugins (*.wasm) to have there too')
    p.add_argument('--alone', action='store_true', help='no player of its own: join it yourself')
    a = p.parse_args()
    os.makedirs(a.dir, exist_ok=True)
    build(a.dir, a.cache)
    for left in ['world', 'plugins', 'permissions.json']:
        path = os.path.join(a.dir, left)
        shutil.rmtree(path) if os.path.isdir(path) else os.path.exists(path) and os.remove(path)
    if not os.path.exists(os.path.join(a.dir, 'cache')):
        os.symlink(os.path.abspath(a.cache), os.path.join(a.dir, 'cache'))
    os.makedirs(os.path.join(a.dir, 'plugins/mess'))
    for plugin in [os.path.join(a.dir, 'mess.wasm'), *a.others]:
        shutil.copy(plugin, os.path.join(a.dir, 'plugins'))
    lists = {k: json.dumps([n for n in getattr(a, k).split(',') if n]) for k in ['skip', 'only']}
    with open(os.path.join(a.dir, 'plugins/mess/config.toml'), 'w') as f:
        f.write(f'seed = {a.seed}\nfrom = {a.first}\nuntil = {a.until}\neach = {a.each}\nskip = {lists["skip"]}\nonly = {lists["only"]}\n')
    with open(os.path.join(a.dir, 'flint.toml'), 'w') as f:
        f.write(CONFIG.format(java=a.java, bedrock=a.bedrock))
    log = os.path.join(a.dir, 'log.txt')
    with open(log, 'w') as out:
        flint = subprocess.Popen([os.path.abspath(a.flint)], cwd=a.dir, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT)
    end = time.time() + a.secs
    if not a.alone:
        time.sleep(3)
        threading.Thread(target=player, args=(a.java, end, a.dir), daemon=True).start()
    while time.time() < end and flint.poll() is None:
        time.sleep(0.5)
    gone = flint.poll()
    if gone is None:
        flint.stdin.write(b'mess\n')
        flint.stdin.flush()
        time.sleep(2)
        flint.send_signal(signal.SIGTERM)
        flint.wait(60)
    with open(log, encoding='utf-8', errors='replace') as f:
        lines = f.read().splitlines()
    calls = [l for l in lines if re.search(r'\[mess\] #\d+ ', l)]
    odd = [l for l in lines if re.search(r'panicked|ERROR|SLOW|behind|MY OWN', l) and not re.search(r'\[mess\] (#|CAME)', l)]
    print(f'{len(calls)} calls, seed {a.seed}' + (f': THE SERVER ENDED ({gone}), the last was {calls[-1][:300]}' if gone is not None else ''))
    print('\n'.join(l[:300] for l in odd[:40]))
    sys.exit(1 if gone is not None or odd else 0)


main()
