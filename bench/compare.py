#!/usr/bin/env python3
"""Benchmark Flint against vanilla, Paper and Pumpkin, and write the results into the docs.

usage: compare.py setup  [options]   fetch every server and get its settings ready; forgets earlier
                                     measurements
       compare.py run    [options]   measure them (what is already measured is skipped)
       compare.py report [options]   write docs/benchmarks/<date>.json, docs/benchmarks.md and
                                     the tables in README.md and docs/technical.md
       compare.py pages              write the pages again from the results in docs/benchmarks

options: --work DIR       where servers, worlds and raw results go (default ~/flint-bench)
         --flint BIN      a Flint to measure instead of the published development build
         --servers LIST   default flint,vanilla,paper,pumpkin
         --rounds N       how often everything is measured (default 3); the docs show the median
         --minutes N      `run` starts nothing new after N minutes, so that a long run can be
                          done in pieces: exit code 3 means there is more to do

What is measured: the newest development build of Flint, Mojang's server of the version Flint
supports, Paper's newest build for that version and Pumpkin's newest nightly build, all in
offline mode with the same view distance, seed and bots. A round measures every server on a
superflat and on a generated world, a new one each time; the order changes from round to round.

Needs Linux on x86-64, a Java new enough for the vanilla server (Ubuntu: openjdk-25-jre-headless)
and tools/bench built (cargo build --release --manifest-path tools/bench/Cargo.toml).
"""
import datetime, glob, hashlib, json, os, re, shutil, statistics, subprocess, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import run_bench

PORT = 25565
SEED = '20261221'
VIEW = 10
SERVERS = ['flint', 'vanilla', 'paper', 'pumpkin']
NAMES = {'flint': 'Flint', 'vanilla': 'Vanilla', 'paper': 'Paper', 'pumpkin': 'Pumpkin'}
READY = {'flint': 'Flint ready', 'vanilla': r'Done \(', 'paper': r'Done \(', 'pumpkin': 'Started server'}
HEAP = ['-Xms1G', '-Xmx4G']
# What the bots do on each world, and what the results call it.
WORLDS = {
    'flat': [('walk100', '100@walk'), ('run50', '50@explore')],
    'terrain': [('near25', '25@hover:40'), ('near100', '100@hover:40'), ('fly10', '10@fly:280:10')],
}
# A server too busy to follow the bots sends them back now and then. More often than this (times per
# bot) it spends its time on that instead of on the same work as the others, and the part is left out.
MAX_CORRECTIONS = 20
# Pumpkin's nightly build is made on a newer Ubuntu than most machines run. Where it does not
# start, it gets the C library of this one (and nothing else of it).
NEWER_UBUNTU = 'resolute'

DEV_BUILD = 'https://api.github.com/repos/SiderealEmu/FLINT-MC/releases/tags/dev-build'
VANILLA_VERSIONS = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'
PAPER_BUILDS = 'https://fill.papermc.io/v3/projects/paper/versions/{}/builds'
PUMPKIN = 'https://github.com/Pumpkin-MC/Pumpkin'


# ---- setup ----

def fetch(url):
    req = urllib.request.Request(url, headers={'User-Agent': 'flint-bench'})
    with urllib.request.urlopen(req, timeout=120) as r:
        return r.read()

def fetch_json(url):
    return json.loads(fetch(url))

def download(url, path, algo=None, digest=None):
    data = fetch(url)
    if algo and hashlib.new(algo, data).hexdigest() != digest:
        sys.exit(f'{url}: wrong {algo}')
    with open(path, 'wb') as f:
        f.write(data)
    os.chmod(path, 0o755)

def supported_version():
    """The Java Edition version this Flint speaks."""
    with open(os.path.join(REPO, 'src', 'java', 'mod.rs')) as f:
        return re.search(r'VERSION_NAME: &str = "([^"]+)"', f.read()).group(1)

def find_java(major):
    """The newest installed Java, if it is at least `major`: (its path, its version)."""
    best = (0, None, None)
    for j in {os.path.realpath(p) for p in glob.glob('/usr/lib/jvm/*/bin/java') + [shutil.which('java') or ''] if p}:
        m = re.search(r'version "((\d+)[^"]*)"', subprocess.run([j, '-version'], capture_output=True, text=True).stderr)
        if m and int(m.group(2)) > best[0]:
            best = (int(m.group(2)), j, m.group(1))
    if best[0] < major:
        sys.exit(f'needs Java {major} (Ubuntu: apt-get install openjdk-{major}-jre-headless)')
    return best[1], best[2]

def newer_libc(work):
    """The command prefix that runs a program with NEWER_UBUNTU's C library."""
    d = os.path.join(work, 'libc')
    root = os.path.join(d, 'root', 'usr', 'lib', 'x86_64-linux-gnu')
    loader = os.path.join(root, 'ld-linux-x86-64.so.2')
    if not os.path.exists(loader):
        for sub in ('state/lists/partial', 'cache/archives/partial'):
            os.makedirs(os.path.join(d, sub), exist_ok=True)
        with open(os.path.join(d, 'sources.list'), 'w') as f:
            f.write(f'deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] http://archive.ubuntu.com/ubuntu {NEWER_UBUNTU} main\n')
        apt = ['apt-get', '-q', '-o', f'Dir::Etc::sourcelist={d}/sources.list', '-o', 'Dir::Etc::sourceparts=-', '-o', f'Dir::State={d}/state',
               '-o', 'Dir::State::status=/var/lib/dpkg/status', '-o', f'Dir::Cache={d}/cache']
        subprocess.run(apt + ['update'], check=True, cwd=d)
        subprocess.run(apt + ['download', 'libc6', 'libgcc-s1'], check=True, cwd=d)
        for deb in glob.glob(os.path.join(d, '*.deb')):
            subprocess.run(['dpkg-deb', '-x', deb, os.path.join(d, 'root')], check=True)
    return [loader, '--library-path', root]

def fetch_servers(work, servers, flint):
    """Download what is measured. What each server is and how to start it goes in servers.json."""
    bin_dir = os.path.join(work, 'bin')
    os.makedirs(bin_dir, exist_ok=True)
    mc, out = supported_version(), {}
    wanted = next((v for v in fetch_json(VANILLA_VERSIONS)['versions'] if v['id'] == mc), None)
    if not wanted:
        sys.exit(f'Mojang has no version {mc}')
    info = fetch_json(wanted['url'])
    java, java_version = find_java(info['javaVersion']['majorVersion'])
    vanilla = os.path.join(bin_dir, f'vanilla-{mc}.jar')
    download(info['downloads']['server']['url'], vanilla, 'sha1', info['downloads']['server']['sha1'])
    for s in servers:
        print('fetching', s, flush=True)
        if s == 'flint':
            path = os.path.join(bin_dir, 'flint')
            if flint:
                shutil.copy(flint, path)
                about = 'a local build'
            else:
                rel = fetch_json(DEV_BUILD)
                asset = next(a for a in rel['assets'] if a['name'] == 'flint-linux-x86_64')
                download(asset['browser_download_url'], path, *asset['digest'].split(':'))
                about = 'development build of commit ' + rel['target_commitish'][:8]
            # (The jar is handed to it so that every world folder does not download it again.)
            out[s] = {'about': about, 'cmd': [path], 'env': {'FLINT_SERVER_JAR': vanilla}, 'size_mb': round(os.path.getsize(path) / 1e6)}
        elif s == 'vanilla':
            out[s] = {'about': f'{mc}, Java {java_version}', 'cmd': [java, *HEAP, '-jar', vanilla, '--nogui']}
        elif s == 'paper':
            build = max(fetch_json(PAPER_BUILDS.format(mc)), key=lambda b: b['id'], default=None)
            if not build:
                print(f'Paper has no build for {mc}: left out')
                continue
            d = build['downloads']['server:default']
            path = os.path.join(bin_dir, d['name'])
            download(d['url'], path, 'sha256', d['checksums']['sha256'])
            channel = '' if build['channel'] == 'STABLE' else f" ({build['channel'].lower()})"
            out[s] = {'about': f"{mc} build {build['id']}{channel}, Java {java_version}", 'cmd': [java, *HEAP, '-jar', path, '--nogui']}
        elif s == 'pumpkin':
            path = os.path.join(bin_dir, 'pumpkin')
            download(PUMPKIN + '/releases/download/nightly/pumpkin-X64-Linux', path)
            commit = subprocess.run(['git', 'ls-remote', PUMPKIN + '.git', 'refs/tags/nightly'], capture_output=True, text=True).stdout[:8]
            ldd = subprocess.run(['ldd', path], capture_output=True, text=True)
            missing = 'not found' in ldd.stdout + ldd.stderr
            out[s] = {'about': f'nightly build of commit {commit}', 'cmd': (newer_libc(work) if missing else []) + [path]}
    known = os.path.join(work, 'servers.json')
    others = {}
    if os.path.exists(known):
        with open(known) as f:
            others = {s: v for s, v in json.load(f).items() if s not in servers}
    with open(known, 'w') as f:
        json.dump(others | out, f, indent=1)
    return out

def write_settings(d, server, world):
    flat = world == 'flat'
    mode = 'survival' if flat else 'creative'
    if server == 'flint':
        name, text = 'flint.toml', f'''motd = "bench"
max_players = 300
view_distance = {VIEW}
simulation_distance = {VIEW}
gamemode = "{mode}"
level_type = "{'flat' if flat else 'normal'}"
seed = "{SEED}"
generate_structures = {str(not flat).lower()}
online_mode = false
spawn_protection = 0
allow_flight = true
max_tick_time = 0
fit_to_machine = false

[tuning]
adaptive = false
'''
    elif server == 'pumpkin':
        name, text = 'pumpkin.toml', f'''seed = "{SEED}"
default_gamemode = "{mode.capitalize()}"
spawn_protection = 0
allow_flight = true

[networking.java]
encryption = false
online_mode = false
max_players = 300
view_distance = {VIEW}
simulation_distance = {VIEW}

[telemetry]
enabled = false
'''
    else:
        name, text = 'server.properties', f'''motd=bench
max-players=300
view-distance={VIEW}
simulation-distance={VIEW}
gamemode={mode}
level-type=minecraft\\:{'flat' if flat else 'normal'}
level-seed={SEED}
generate-structures={str(not flat).lower()}
online-mode=false
enforce-secure-profile=false
white-list=false
spawn-protection=0
allow-flight=true
max-tick-time=-1
rate-limit=0
'''
        with open(os.path.join(d, 'eula.txt'), 'w') as f:
            f.write('eula=true\n')
    with open(os.path.join(d, name), 'w') as f:
        f.write(text)

def new_world(work, server, world):
    """Forget the server's world, so that the next start makes a new one."""
    d = os.path.join(work, 'run', f'{server}-{world}')
    for sub in ('world', 'world_nether', 'world_the_end', 'logs') + (('data',) if server == 'pumpkin' else ()):
        shutil.rmtree(os.path.join(d, sub), ignore_errors=True)
    if (server, world) == ('pumpkin', 'flat'):
        # Pumpkin has no setting for a superflat world, but it opens vanilla's.
        shutil.copytree(os.path.join(work, 'flat-template'), os.path.join(d, 'world'))
    return d

def start(about, server, d):
    os.environ.update(about.get('env', {}))
    return run_bench.Server(about['cmd'], d, re.compile(READY[server]))

def setup(work, servers, flint):
    # What was measured before was another build.
    for s in servers:
        for old in glob.glob(os.path.join(work, 'results', f'*-{s}-*.json*')):
            os.remove(old)
    about = fetch_servers(work, servers, flint)
    # Vanilla first: Pumpkin's superflat world is made from its.
    for s in sorted(about, key=lambda s: s != 'vanilla'):
        for w in WORLDS:
            print('first start of', s, w, flush=True)
            d = os.path.join(work, 'run', f'{s}-{w}')
            shutil.rmtree(d, ignore_errors=True)
            os.makedirs(d)
            write_settings(d, s, w)
            new_world(work, s, w)
            # The first start unpacks libraries and data: that is not what is measured.
            srv = start(about[s], s, d)
            while srv.startup is None:
                if srv.p.poll() is not None or time.time() - srv.t0 > 600:
                    srv.p.kill()
                    sys.exit(f'{s} did not start:\n' + ''.join(srv.log[-30:]))
                time.sleep(0.1)
            if not srv.stop():
                print(f'{s} did not stop when asked')
            if (s, w) == ('vanilla', 'flat'):
                t = os.path.join(work, 'flat-template')
                shutil.rmtree(t, ignore_errors=True)
                os.makedirs(os.path.join(t, 'data', 'minecraft'))
                for f in ('level.dat', 'data/minecraft/world_gen_settings.dat'):
                    shutil.copy(os.path.join(d, 'world', f), os.path.join(t, f))
            if s == 'paper':
                # All bots come from one address.
                p = os.path.join(d, 'config', 'paper-global.yml')
                with open(p) as f:
                    text, n = re.subn(r'(\n  connection-throttle:) -?\d+', r'\1 -1', f.read())
                if n != 1:
                    sys.exit('Paper: no connection-throttle setting found')
                with open(p, 'w') as f:
                    f.write(text)


# ---- run ----

def results_dir(work):
    d = os.path.join(work, 'results')
    os.makedirs(d, exist_ok=True)
    return d

def first_player(about, server, d):
    """Seconds from starting a server on a new world until a player who tries at once is in it.

    What a server's own "ready" means differs: some have the new world's spawn point by then,
    others take players in and let them wait for it."""
    srv = start(about, server, d)
    try:
        while srv.startup is None:
            if srv.p.poll() is not None or time.time() - srv.t0 > 600:
                return None
            time.sleep(0.002)
        t = time.time() - srv.t0
        bot = run_bench.run_bots(PORT, 1, 8, 'hover:0', 50, 'first')
        return round(t + bot['join_ms_p50'] / 1000, 2) if bot.get('joined') == 1 else None
    finally:
        srv.stop()

def run(work, servers, rounds, minutes):
    if not os.path.exists(run_bench.BENCH):
        sys.exit('build the bots first: cargo build --release --manifest-path tools/bench/Cargo.toml')
    with open(os.path.join(work, 'servers.json')) as f:
        about = json.load(f)
    servers = [s for s in servers if s in about]
    t0, out = time.time(), results_dir(work)
    for r in range(rounds):
        order = servers[r % len(servers):] + servers[:r % len(servers)]
        for w, phases in WORLDS.items():
            for s in order:
                path = os.path.join(out, f'{r + 1}-{s}-{w}.json')
                if os.path.exists(path):
                    continue
                if minutes and time.time() - t0 > minutes * 60:
                    print('out of time, run again for the rest')
                    sys.exit(3)
                while os.getloadavg()[0] > 1:  # the last server's work has died down
                    time.sleep(2)
                d = new_world(work, s, w)
                os.environ.update(about[s].get('env', {}))
                first = None
                try:
                    if w == 'terrain':
                        first = first_player(about[s], s, d)
                        new_world(work, s, w)
                        time.sleep(3)
                    res, log = run_bench.measure(s, PORT, READY[s], d, about[s]['cmd'], [p for _, p in phases])
                except Exception as e:  # it died while it was being measured
                    res, log = {'server': s, 'error': repr(e)}, []
                if first is not None:
                    res['first_player_s'] = first
                with open(path + '.log', 'w') as f:
                    f.writelines(log)
                with open(path, 'w') as f:
                    json.dump(res, f)
                print(time.strftime('%H:%M:%S'), f'round {r + 1}: {s} on {w}:', res.get('error') or summary(res), flush=True)

def summary(res):
    return ', '.join(f"{p['bots']}@{p['mode']} {p['cpu_pct']:.0f}% {p['rss_mb_avg']:.0f} MB {p.get('tick_ms_avg')} ms" for p in res['phases'])


# ---- report ----

def scenarios(work, server, r):
    """One round of one server: {scenario: {metric: number}}, and what went wrong."""
    out, wrong = {}, []
    for w, phases in WORLDS.items():
        path = os.path.join(results_dir(work), f'{r}-{server}-{w}.json')
        if not os.path.exists(path):
            continue
        with open(path) as f:
            res = json.load(f)
        if 'startup_s' not in res:
            wrong.append(f"round {r}: {res.get('error')} ({w} world)")
            continue
        if 'error' in res:
            wrong.append(f"round {r}: {res['error']}")
        out['start-' + w] = {'startup_s': res['startup_s'], 'ram_mb': res['idle']['rss_mb_avg'], 'cpu_pct': res['idle']['cpu_pct']}
        if 'first_player_s' in res:
            out['start-' + w]['first_player_s'] = res['first_player_s']
        for (name, _), p in zip(phases, res['phases']):
            c = p['client']
            if c.get('joined') != p['bots']:
                wrong.append(f"round {r}, {name}: {c.get('joined', 0)} of {p['bots']} bots joined")
                continue
            if c['corrections'] > MAX_CORRECTIONS * p['bots']:
                wrong.append(f"round {r}, {name}: sent the bots back {c['corrections']} times")
                continue
            out[name] = {
                'cpu_pct': p['cpu_pct'], 'ram_mb': p['rss_mb_avg'], 'ram_peak_mb': p['rss_mb_peak'], 'tick_ms': p.get('tick_ms_avg'),
                'tick_p95_ms': p.get('tick_ms_p95'), 'join_ms': c['join_ms_p50'], 'world_ms': c.get('view_ms_p50'),
                'sent_mb_s': round(c['rx_mb'] / c['elapsed_s'], 2), 'chunks_s': c.get('chunks_per_s_late'), 'bots_cpu_pct': c.get('bots_cpu_pct'),
            }
    return out, wrong

def machine():
    with open('/proc/cpuinfo') as f:
        cpu = re.search(r'model name\s*:\s*(.+)', f.read())
    with open('/proc/meminfo') as f:
        ram = int(re.search(r'MemTotal:\s*(\d+)', f.read()).group(1)) / 1024 ** 2
    return f"{os.cpu_count()} vCPUs ({cpu.group(1).strip() if cpu else 'unknown'}), {ram:.0f} GB of memory"

def collect(work, servers, rounds):
    with open(os.path.join(work, 'servers.json')) as f:
        about = json.load(f)
    doc = {'date': datetime.date.today().isoformat(), 'minecraft': supported_version(), 'machine': machine(), 'rounds': rounds, 'servers': {}, 'results': {}, 'left_out': {}}
    for s in servers:
        if s not in about:
            continue
        doc['servers'][s] = {k: about[s][k] for k in ('about', 'size_mb') if k in about[s]}
        seen, wrong = {}, []
        for r in range(1, rounds + 1):
            one, w = scenarios(work, s, r)
            wrong += w
            for name, metrics in one.items():
                for m, v in metrics.items():
                    if v is not None:
                        seen.setdefault(name, {}).setdefault(m, []).append(v)
        # Each number: the median of the rounds, the lowest and the highest.
        doc['results'][s] = {n: {m: [round(statistics.median(v), 2), min(v), max(v)] for m, v in ms.items()} for n, ms in seen.items()}
        if wrong:
            doc['left_out'][s] = wrong
    return doc

def num(v, unit, digits=0):
    return f'{v:,.{digits}f}{unit}'

UNITS = {'%': lambda v: num(v, ' %', 1 if v < 10 else 0), 'MB': lambda v: num(v, ' MB'), 'ms': lambda v: num(v, ' ms', 1 if v < 100 else 0),
         's': lambda v: num(v, ' s', 2 if v < 1 else 1), 'MB/s': lambda v: num(v, ' MB/s', 1), 'world': lambda v: num(v / 1000, ' s', 1), '/s': lambda v: num(v, ' a second')}
SHORT = [
    ('Starting up with a new world', 'start-terrain', 'startup_s', 's'),
    ('Until the first player is in the new world', 'start-terrain', 'first_player_s', 's'),
    ('Memory with nobody online', 'start-terrain', 'ram_mb', 'MB'),
    ('CPU with 100 players', 'near100', 'cpu_pct', '%'),
    ('Memory with 100 players', 'near100', 'ram_mb', 'MB'),
    ('Time per game tick with 100 players', 'near100', 'tick_ms', 'ms'),
    ('CPU with 10 players flying over new land', 'fly10', 'cpu_pct', '%'),
]
LOAD = [('CPU', 'cpu_pct', '%'), ('Memory', 'ram_mb', 'MB'), ('Time per tick, average', 'tick_ms', 'ms'), ('Time per tick, slowest 5 %', 'tick_p95_ms', 'ms'), ('Sent to the players', 'sent_mb_s', 'MB/s')]
CHUNKS = ('Chunks sent', 'chunks_s', '/s')
FULL = [
    ('Starting up, with nobody online', [
        ('Starting up, new superflat world', 'start-flat', 'startup_s', 's'), ('Starting up, new normal world', 'start-terrain', 'startup_s', 's'),
        ('Until the first player is in the new normal world', 'start-terrain', 'first_player_s', 's'),
        ('Memory, superflat world', 'start-flat', 'ram_mb', 'MB'), ('Memory, normal world', 'start-terrain', 'ram_mb', 'MB'), ('CPU, normal world', 'start-terrain', 'cpu_pct', '%')]),
    ('Normal world, 25 players join a new world at once', [('World around a player loaded after', 'near25', 'world_ms', 'world')] + [(a, 'near25', b, c) for a, b, c in LOAD]),
    ('Normal world, 100 players near spawn', [(a, 'near100', b, c) for a, b, c in LOAD]),
    ('Normal world, 10 players flying apart over new land (10 blocks a second)', [(a if b != 'ram_mb' else 'Memory, peak', 'fly10', 'ram_peak_mb' if b == 'ram_mb' else b, c) for a, b, c in LOAD + [CHUNKS]]),
    ('Superflat world, 100 players walking near spawn', [('Joining takes (median)', 'walk100', 'join_ms', 'ms')] + [(a, 'walk100', b, c) for a, b, c in LOAD]),
    ('Superflat world, 50 players running apart (10 blocks a second)', [(a, 'run50', b, c) for a, b, c in LOAD + [CHUNKS]]),
]

def table(doc, rows):
    """A markdown table; the best of each row is bold (where less is better)."""
    servers = [s for s in SERVERS if s in doc['results']]
    out = ['| | ' + ' | '.join(NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for label, scenario, metric, unit in rows:
        v = {s: doc['results'][s].get(scenario, {}).get(metric, [None])[0] for s in servers}
        if not any(x is not None for x in v.values()):
            continue  # not measured yet back then
        best = min((x for x in v.values() if x is not None), default=None) if metric not in ('sent_mb_s', 'chunks_s') else None
        cells = ['n/a' if v[s] is None else f'**{UNITS[unit](v[s])}**' if v[s] == best else UNITS[unit](v[s]) for s in servers]
        out.append(f'| {label} | ' + ' | '.join(cells) + ' |')
    return '\n'.join(out)

def history(docs):
    """What each benchmark found with 100 players on a normal world, newest first."""
    servers = SERVERS
    out = ['| Date | ' + ' | '.join(NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for d in docs:
        cells = []
        for s in servers:
            m = d['results'].get(s, {}).get('near100')
            cells.append('n/a' if not m else ' · '.join(UNITS[u](m[k][0]) for k, u in (('cpu_pct', '%'), ('ram_mb', 'MB'), ('tick_ms', 'ms')) if k in m))
        out.append(f"| [{d['date']}](benchmarks/{d['date']}.json) | " + ' | '.join(cells) + ' |')
    return '\n'.join(out)

def page(docs):
    d = docs[0]
    versions = '\n'.join(f"- **{NAMES[s]}:** {a['about']}" + (f" ({a['size_mb']} MB download)" if 'size_mb' in a else '') for s, a in d['servers'].items())
    tables = '\n\n'.join(f'### {title}\n\n{table(d, rows)}' for title, rows in FULL)
    left = ''.join(f'\n- {NAMES[s]}, {w}' for s, ws in d['left_out'].items() for w in ws)
    left = f'\n\nLeft out, because the server did not keep up with the bots or failed:\n{left}' if left else ''
    rounds = 'Each server was measured once, so treat small differences as noise.'
    if d['rounds'] > 1:
        rounds = f"Each server was measured {d['rounds']} times, taking turns, and the tables show the median."
    return f'''# Benchmarks

Flint next to Mojang's own server (vanilla), Paper and Pumpkin, measured again every week. This
page is written by [`bench/compare.py`](../bench/compare.py); the numbers behind it are in
[`benchmarks/`](benchmarks). Big redstone machines, blasts, floods and crowds of mobs have a page of
their own: [stress scenes](stress.md).

## {d['date']}, Minecraft {d['minecraft']}

{versions}

CPU is in percent of one core, so 100 % is one core fully busy. A server keeps up with the game
as long as a tick takes less than 50 ms. The best of each row is bold.
Chunks are 16 blocks wide; a server that sends more of them to running or flying players shows
them more of the world on the way.

{tables}{left}

## Week by week

100 players near spawn on a normal world: CPU, memory and average time per tick.

{history(docs)}

## How it is measured

- **Same work for everyone.** Bots join over the network like real Java players, get every chunk
  in view and move around. All servers run in offline mode with view and simulation distance
  {VIEW} and the same seed, and each run starts on a new world. The other settings are the
  servers' own defaults, apart from the ones that would throw out or slow down a crowd of bots.
- **Starting up** ends when the server says that it is ready. That does not mean the same
  everywhere: some servers are ready while they still look for a new world's spawn point. The
  row for the first player is the time from the start until somebody who joins at once is in.
- **The builds people download:** Flint's development build, Paper's newest build, Pumpkin's
  nightly build. Vanilla and Paper run with `{' '.join(HEAP)}`.
- **Same machine:** {d['machine']}.
  It is a virtual machine in the cloud, and the bots run on it too. {rounds}
  From one week to the next the machine can be faster or slower, so compare the servers within a
  week first, and a server's own weeks only roughly.
- **A small machine.** A server at 300 % CPU or more has used up what the bots leave of the
  machine. Its ticks take long because of that, and would take less on a bigger machine.
- **Not exactly the same game.** No feature of vanilla is known to be missing from Flint, but small
  differences remain ([what is left](../TODO.md)). Pumpkin lists parts of vanilla as still
  [in progress](https://github.com/Pumpkin-MC/Pumpkin#features). The bots on this
  page only move: they do not fight, build or run farms. The [stress scenes](stress.md) show how
  the servers do with big machines, building and crowds of mobs.

To run it yourself: `bench/compare.py setup`, `run` and `report` (its first lines say what it needs).
'''

def put_between(path, text):
    """Replace what is between the benchmark markers of a page."""
    with open(path) as f:
        old = f.read()
    new, n = re.subn(r'(<!-- benchmark:start[^>]*-->\n).*?(<!-- benchmark:end -->)', lambda m: m.group(1) + text + '\n' + m.group(2), old, flags=re.S)
    if n != 1:
        sys.exit(f'{path}: no benchmark markers')
    with open(path, 'w') as f:
        f.write(new)

def report(work, servers, rounds):
    docs_dir = os.path.join(REPO, 'docs')
    os.makedirs(os.path.join(docs_dir, 'benchmarks'), exist_ok=True)
    doc = collect(work, servers, rounds)
    with open(os.path.join(docs_dir, 'benchmarks', doc['date'] + '.json'), 'w') as f:
        json.dump(doc, f, indent=1)
        f.write('\n')
    write_pages()

def write_pages():
    docs_dir = os.path.join(REPO, 'docs')
    docs = []
    for p in sorted(glob.glob(os.path.join(docs_dir, 'benchmarks', '*.json')), reverse=True):
        with open(p) as f:
            docs.append(json.load(f))
    with open(os.path.join(docs_dir, 'benchmarks.md'), 'w') as f:
        f.write(page(docs))
    d = docs[0]
    day = datetime.date.fromisoformat(d['date'])
    short = table(d, SHORT)
    put_between(os.path.join(REPO, 'README.md'), f'''{short}

Measured on {day:%B} {day.day}, {day.year} with bots on a normal world; 100 % CPU is one
core fully busy. No feature of vanilla is known to be missing from Flint, but small differences
remain. The [benchmark page](docs/benchmarks.md) is updated every week and has more numbers and how
they are measured.''')
    put_between(os.path.join(docs_dir, 'technical.md'), f'{short}\n\nMeasured on {day:%B} {day.day}, {day.year}.')


def main():
    a = sys.argv[1:]
    if not a or a[0] not in ('setup', 'run', 'report', 'pages') or len(a) % 2 == 0:
        sys.exit(__doc__)
    opts = {'--work': os.path.expanduser('~/flint-bench'), '--flint': '', '--servers': ','.join(SERVERS), '--rounds': '3', '--minutes': '0'}
    for k, v in zip(a[1::2], a[2::2]):
        if k not in opts:
            sys.exit(__doc__)
        opts[k] = v
    work, servers, rounds = os.path.abspath(opts['--work']), opts['--servers'].split(','), int(opts['--rounds'])
    os.makedirs(work, exist_ok=True)
    if a[0] == 'setup':
        setup(work, servers, opts['--flint'] and os.path.abspath(opts['--flint']))
    elif a[0] == 'run':
        run(work, servers, rounds, float(opts['--minutes']))
    elif a[0] == 'report':
        report(work, servers, rounds)
    else:
        write_pages()

if __name__ == '__main__':
    main()
