#!/usr/bin/env python3
"""Builds Flint's release server the way the downloads are made: first a build that counts which code runs how often, then
some minutes of play on it, then the real one, which the compiler lays out by what it has seen. Busy code lies close
together and the rest out of its way, so ticks are about a tenth shorter and all of the server needs about a tenth less CPU.

usage: profiled_build.py [--new] [more options for cargo]

The server is target/release/flint, as ever. What was seen is kept in target-profiling/flint.profdata and used again the next
time: changed code is then built as without it, so after many changes (or a new Rust, or other versions of libraries) it is
time for --new. Needs rustup's `llvm-tools` (`rustup component add llvm-tools`). If the play goes wrong, it says so and builds
the server without it."""
import os, re, shutil, socket, subprocess, sys, threading, time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(REPO, 'tools', 'benchmarks'))
import scenes

WORK = os.path.join(REPO, 'target-profiling')
PROFILE = os.path.join(WORK, 'flint.profdata')
EXE = '.exe' if os.name == 'nt' else ''
BENCH = os.path.join(REPO, 'tools', 'bench', 'target', 'release', 'flint-bench' + EXE)
# (As one piece instead of 16 it took 39 minutes and 12 GB of memory with the counters in it.)
PARTS = ['--config', 'profile.release.lto="thin"', '--config', 'profile.release.codegen-units=16']
SETTINGS = '''view_distance = 10
simulation_distance = 10
gamemode = "creative"
level_type = "{world}"
seed = "12345"
online_mode = false
spawn_protection = 0
max_tick_time = 0
fit_to_machine = false
[tuning]
adaptive = false
[java]
bind = "127.0.0.1:{java}"
lan_visibility = false
[bedrock]
bind = "127.0.0.1:{bedrock}"
lan_visibility = false
'''


def cargo(flags, options, folder=None):
    # (Cargo gives the symbols the same names whatever RUSTFLAGS says, but not with other options or another profile.)
    env = os.environ | {'CARGO_ENCODED_RUSTFLAGS': '\x1f'.join(flags)}
    # (The compiler's plugins count too, and would leave their numbers wherever they run.)
    env['LLVM_PROFILE_FILE'] = os.path.join(WORK, 'of-the-build', '%m.profraw')
    where = ['--target-dir', folder] if folder else []
    subprocess.run(['cargo', 'build', '--release', '--locked', '--bin', 'flint', *PARTS, *where, *options], cwd=REPO, env=env, check=True)


def profdata_tool():
    about = subprocess.run(['rustc', '--print', 'sysroot'], cwd=REPO, capture_output=True, text=True, check=True).stdout.strip()
    host = re.search(r'host: (\S+)', subprocess.run(['rustc', '-vV'], cwd=REPO, capture_output=True, text=True, check=True).stdout)[1]
    tool = os.path.join(about, 'lib', 'rustlib', host, 'bin', 'llvm-profdata' + EXE)
    if not os.path.exists(tool):
        raise RuntimeError('llvm-profdata is missing: rustup component add llvm-tools')
    return tool


def free_port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


class Server:
    """The counting server in a world of its own."""

    def __init__(self, binary, world):
        self.dir, self.marks, self.log, self.bots = os.path.join(WORK, 'play-' + world), 0, [], 0
        shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(self.dir)
        self.port = free_port()
        with open(os.path.join(self.dir, 'flint.toml'), 'w') as f:
            f.write(SETTINGS.format(world=world, java=self.port, bedrock=free_port()))
        # (%m and %p: each server writes a file of its own as it ends.)
        env = os.environ | {'LLVM_PROFILE_FILE': os.path.join(WORK, 'seen', '%m-%p.profraw')}
        self.p = subprocess.Popen([binary], cwd=self.dir, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding='utf-8', errors='replace', bufsize=1)
        threading.Thread(target=self.read, daemon=True).start()
        self.wait_for('Flint ready', 0, 240)

    def read(self):
        for line in self.p.stdout:
            self.log.append(line)

    def wait_for(self, text, since, seconds):
        end = time.time() + seconds
        while not any(text in line for line in self.log[since:]):
            if self.p.poll() is not None or time.time() > end:
                raise RuntimeError(f'the server did not say "{text}":\n' + ''.join(self.log[-30:]))
            time.sleep(0.05)

    def ask(self, *commands):
        """Runs commands, and waits until all are done."""
        since, self.marks = len(self.log), self.marks + 1
        mark = f'profile:mark{self.marks}x'
        self.p.stdin.write(''.join(c + '\n' for c in (*commands, 'function ' + mark)))
        self.p.stdin.flush()
        self.wait_for(mark, since, 180)

    def play(self, n, mode, seconds, wait=True):
        """So many players come and do that."""
        self.bots += 1
        p = subprocess.Popen([BENCH, f'127.0.0.1:{self.port}', str(n), str(seconds), mode, '50', f'p{self.bots}x'], stdout=subprocess.PIPE, stderr=subprocess.STDOUT if wait else subprocess.DEVNULL, text=True)
        if wait:
            said = p.communicate(timeout=seconds + 120)[0]
            if f'"joined":{n},' not in said:
                raise RuntimeError(f'not all of {n} players came in: {said[-500:]}')
        return p

    def stop(self):
        self.p.stdin.write('stop\n')
        self.p.stdin.flush()
        if self.p.wait(120) != 0:
            raise RuntimeError('the server did not end well')


def on_land(binary):
    """What most servers do most of the time: players on land that is made as they go."""
    s = Server(binary, 'normal')
    try:
        for n, mode, seconds in ((20, 'explore', 20), (40, 'hover:40', 25), (30, 'walk', 20)):
            s.play(n, mode, seconds)
        s.ask('save-all')
        s.stop()
    finally:
        s.p.kill()


def on_a_field(binary):
    """The scenes of the stress tests, a few seconds each."""
    s = Server(binary, 'flat')
    watchers = None
    try:
        y, low, high = scenes.Y, scenes.LOW, scenes.HIGH
        s.ask('gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule max_block_modifications 2000000', 'gamerule advance_time false',
              f'forceload add {low} {low} {high} {high}', 'time set noon')
        watchers = s.play(10, 'hover:45', 900, wait=False)
        time.sleep(4)
        for name, scene in scenes.SCENES.items():
            s.ask('tick freeze', 'kill @e[type=!player]', 'gamerule random_tick_speed 0',
                  *(f'fill {low} {h} {low} {high} {min(h + 6, scenes.TOP)} {high} air strict' for h in range(y, scenes.TOP + 1, 7)),
                  f'fill {low} {y - 3} {low} {high} {y - 1} {high} stone', 'kill @e[type=!player]', *scene.build(), 'tick unfreeze')
            if scene.bots:
                s.play(*scene.bots, 12)
            pause, what = scene.every or (4, lambda n: [])
            for n in range(int(4 / pause)):
                s.ask(*what(n))
                time.sleep(pause)
        s.stop()
    finally:
        s.p.kill()
        if watchers:
            watchers.kill()


def look(options):
    """Makes the profile."""
    tool, seen = profdata_tool(), os.path.join(WORK, 'seen')
    for d in (seen, os.path.join(WORK, 'of-the-build')):
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
    cargo(['-Cprofile-generate=' + seen], options, os.path.join(WORK, 'target'))
    subprocess.run(['cargo', 'build', '--release', '--locked', '--manifest-path', os.path.join('tools', 'bench', 'Cargo.toml')], cwd=REPO, check=True)
    binary = os.path.join(WORK, 'target', 'release', 'flint' + EXE)
    began = time.time()
    on_land(binary)
    on_a_field(binary)
    files = [os.path.join(seen, f) for f in os.listdir(seen)]
    if len(files) < 2:
        raise RuntimeError('the servers left no numbers')
    subprocess.run([tool, 'merge', '--sparse', '-o', PROFILE + '.new', *files], check=True)
    os.replace(PROFILE + '.new', PROFILE)
    print(f'{time.time() - began:.0f} seconds of play, profile of {os.path.getsize(PROFILE) / 1e6:.1f} MB', flush=True)


def main():
    options = sys.argv[1:]
    if options and options[0] in ('-h', '--help'):
        sys.exit(__doc__)
    new = '--new' in options
    options = [o for o in options if o != '--new']
    os.makedirs(WORK, exist_ok=True)
    if new or not os.path.exists(PROFILE):
        try:
            look(options)
        except Exception as e:
            text = str(e).replace('\n', '%0A') if os.environ.get('GITHUB_ACTIONS') else str(e)
            print(f"{'::warning::' if os.environ.get('GITHUB_ACTIONS') else ''}No profile, the server is built without: {text}", flush=True)
            if os.path.exists(PROFILE):
                os.remove(PROFILE)
    cargo(['-Cprofile-use=' + PROFILE] if os.path.exists(PROFILE) else [], options)


if __name__ == '__main__':
    main()
