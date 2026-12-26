"""Shows everything that plugins bring to a Bedrock player who reads strictly: their blocks, items, mobs and
commands (`show.js`), and what each server that has them sends along with it.

  python3 tools/plugin_fuzz/show.py target/release/flint plugins --reads tools/bedrock_diff/bedrock_diff

It fails when a packet is wrong, the player is sent away, a plugin does not run, or the server writes an error."""
import argparse, glob, os, re, shutil, signal, subprocess, sys, time, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
# Commands that end what is to be seen: the player's stay, their moves, the server.
LEAVES = 'kick ban banip ban-ip tempban tempbanip suicide stop restart jail togglejail sudo'


def looks(pack):
    """The looks of items that a resource pack for Java's game (a folder or a .zip) has: `frostfall:frost_wand`."""
    if os.path.isdir(pack):
        files = [os.path.relpath(f, pack) for f in glob.glob(f'{pack}/assets/*/items/**/*.json', recursive=True)]
    else:
        files = zipfile.ZipFile(pack).namelist()
    return sorted(':'.join(found.groups()) for f in files if (found := re.fullmatch(r'assets/([^/]+)/items/(.+)\.json', f)))


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('flint')
    p.add_argument('plugins', help="a folder with plugins (*.wasm, *.js, *.mcaddon, *.mcpack, *.zip)")
    p.add_argument('--reads', default=os.path.join(HERE, '../bedrock_diff/bedrock_diff'), help='the program that joins (tools/bedrock_diff)')
    p.add_argument('--dir', default='/tmp/flint_plugin_show')
    p.add_argument('--bedrock', type=int, default=19191)
    p.add_argument('--java', type=int, default=25591)
    p.add_argument('--secs', type=int, default=300, help='the longest it may take')
    a = p.parse_args()
    # (Plugins made ready for this machine stay in its folder cache.)
    for old in ('world', 'plugins'):
        shutil.rmtree(f'{a.dir}/{old}', ignore_errors=True)
    os.makedirs(a.dir + '/plugins')
    theirs = sorted(f for end in ('wasm', 'js', 'mcaddon', 'mcpack', 'zip') for f in glob.glob(f'{a.plugins}/*.{end}'))
    for f in [*theirs, HERE + '/show.js']:
        if os.path.isdir(f):
            shutil.copytree(f, f'{a.dir}/plugins/{os.path.basename(f)}')
        else:
            shutil.copy(f, a.dir + '/plugins')
    with open(a.dir + '/flint.toml', 'w') as f:
        f.write(f'online_mode = false\nfit_to_machine = false\nlevel_type = "flat"\n[java]\nbind = "127.0.0.1:{a.java}"\n'
                f'[bedrock]\nbind = "127.0.0.1:{a.bedrock}"\nlan_visibility = false\n')
    out = open(a.dir + '/flint.log', 'w')
    server = subprocess.Popen([os.path.abspath(a.flint), 'flint.toml'], cwd=a.dir, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT, text=True)
    log = lambda: open(a.dir + '/flint.log', errors='replace').read()
    end = time.time() + a.secs

    def wait(what):
        while not re.search(what, log()):
            if time.time() > end or server.poll() is not None:
                return False
            time.sleep(0.2)
        return True

    def say(line):
        server.stdin.write(line + '\n')
        server.stdin.flush()

    reader, wrong = None, []
    try:
        if not wait('Flint ready'):
            sys.exit('the server does not start:\n' + log()[-4000:])
        reader = subprocess.Popen([a.reads, 'listen', '-url', f'http://127.0.0.1:{a.bedrock}', '-for', f'{a.secs}s'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        if not wait(r'Listener\b.* joined'):
            sys.exit('nobody can join:\n' + log()[-4000:])
        time.sleep(2)
        say('op Listener')
        for look in [l for f in theirs if f.endswith('.zip') for l in looks(f)]:
            thing = look.split(':')[1] if look.startswith('minecraft:') else f'stick[item_model="{look}"]'
            for line in (f'give Listener {thing}', f'item replace entity Listener armor.head with {thing}', f'item replace entity Listener weapon.offhand with {thing}',
                         f'summon item 0 -58 3 {{Item:{{id:"stick",components:{{item_model:"{look}"}}}}}}',
                         f'summon item_display 2 -58 3 {{item:{{id:"stick",components:{{item_model:"{look}"}}}},item_display:"fixed"}}'):
                say(line)
        say(f'show Listener {LEAVES}')
        if not wait(r'\[show\] shown: '):
            wrong.append('it did not come to an end')
        reader.send_signal(signal.SIGTERM)
        said = reader.communicate(timeout=20)[0]
        print(said.strip())
        if reader.returncode or 'sent away' in said or 'cannot' in said:
            wrong.append('a Bedrock player reads something that is wrong')
        if (n := len(re.findall('Enabled plugin ', log()))) != len(theirs) + 1:
            wrong.append(f'{n - 1} of {len(theirs)} plugins run')
        if server.poll() is not None:
            wrong.append('the server has ended')
        else:
            say('stop')
            if server.wait(60):
                wrong.append(f'the server ended with {server.returncode}')
    finally:
        for one in (reader, server):
            if one and one.poll() is None:
                one.kill()
    lines = log().split('\n')
    print('\n'.join(l for l in lines if '[show] ' in l))
    if errors := [l[:300] for l in lines if ' ERROR]' in l or 'panicked' in l]:
        wrong.append(f'{len(errors)} errors:\n' + '\n'.join(errors[:20]))
    if wrong:
        sys.exit('\n'.join(wrong))


main()
