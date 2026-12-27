#!/usr/bin/env python3
"""Benchmark Flint against other Minecraft servers, and write the results into the docs.

usage: compare.py setup  [options]   fetch every server and get its settings ready; forgets earlier
                                     measurements
       compare.py run    [options]   measure them (what is already measured is skipped)
       compare.py report [options]   write docs/benchmarks/<date>.json, docs/benchmarks.md and
                                     the tables in README.md and docs/technical.md
       compare.py pages              write the pages again from the results in docs/benchmarks

options: --work DIR       where servers, worlds and raw results go (default ~/flint-bench)
         --flint BIN      a Flint to measure instead of the published development build
         --servers LIST   default: all of them (SERVERS below)
         --rounds N       how often everything is measured (default 3); the docs show the median
         --minutes N      `run` starts nothing new after N minutes, so that a long run can be
                          done in pieces: exit code 3 means there is more to do
         --port N         the port the servers listen on (default 25565; `setup` writes it down)
         --machine NAME   which machine this is (WHERE below, default cloud): each has a page and
                          results of its own

What is measured: the newest development build of Flint, and the newest build of every other
server for the Minecraft version that Flint supports, all in offline mode with the same view
distance, seed and bots. A server without a build for that version is left out, and the page says
so. A round measures every server on a superflat and on a generated world, a new one each time; the
order changes from round to round.

The machine has to be free: before every start `run` waits until nothing else uses the CPU, and
what was measured while something did is measured again. If that does not end, it stops (exit code
4) and says what it was; run it again to carry on. Nothing outside --work is changed, and the
servers can only be reached from the machine itself.

Needs Linux on x86-64, a Java new enough for the vanilla server (Ubuntu: openjdk-25-jre-headless;
or one unpacked in the folder java of --work) and tools/bench built (cargo build --release
--manifest-path tools/bench/Cargo.toml).
"""
import datetime, glob, gzip, hashlib, json, os, platform, re, resource, shutil, socket, statistics, subprocess, sys, textwrap, time
import urllib.error, urllib.request, xml.etree.ElementTree, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import run_bench

PORT = 25565
SEED = '20261221'
VIEW = 10
SERVERS = ['flint', 'vanilla', 'fabric', 'paper', 'purpur', 'folia', 'canvas', 'pumpkin', 'minestom']
NAMES = {'flint': 'Flint', 'vanilla': 'Vanilla', 'fabric': 'Fabric with mods', 'paper': 'Paper', 'purpur': 'Purpur', 'folia': 'Folia', 'canvas': 'Canvas',
         'pumpkin': 'Pumpkin', 'minestom': 'Minestom'}
READY = dict.fromkeys(SERVERS, r'Done \(') | {'flint': 'Flint ready', 'pumpkin': 'Started server'}
# What to ask a server for its tick time. Folia has a tick for every region, and tells the slowest.
TICK_COMMAND = dict.fromkeys(SERVERS, 'tick query') | {'folia': 'tps', 'canvas': 'tps'}
# Made from Paper, with its settings.
PAPER_KIN = ('paper', 'purpur', 'folia', 'canvas')
# A library for building games, not a game: only measured on the superflat world, where standing and
# walking is all there is to do, and never in one table with the others.
LIBRARY = 'minestom'
HEAP = ['-Xms1G', '-Xmx4G']
# What the bots do on each world, and what the results call it.
WORLDS = {
    'flat': [('walk100', '100@walk'), ('run50', '50@explore')],
    'terrain': [('near25', '25@hover:40'), ('near100', '100@hover:40'), ('fly10', '10@fly:280:10')],
}
# The machines this has run on. The results of HOME are the ones in the README.
HOME = 'cloud'
WHERE = {HOME: 'a virtual machine in the cloud', 'desktop': 'a desktop computer'}
# In percent of one core: what may be used by others while a server is measured.
QUIET = 25
# A server too busy to follow the bots sends them back now and then. More often than the first of
# these (times per bot) the page says so; more often than the second it did little else, and the part
# is left out.
MANY_CORRECTIONS, MAX_CORRECTIONS = 10, 100
# Pumpkin's nightly build is made on a newer Ubuntu than most machines run. Where it does not
# start, it gets the C library of this one (and nothing else of it).
NEWER_UBUNTU = 'resolute'

DEV_BUILD = 'https://api.github.com/repos/SiderealEmu/FLINT-MC/releases/tags/dev-build'
VANILLA_VERSIONS = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'
PAPER_BUILDS = 'https://fill.papermc.io/v3/projects/{}/versions/{}/builds'
PURPUR = 'https://api.purpurmc.org/v2/purpur/{}'
CANVAS = 'https://canvasmc.io/api/v2/builds?project=canvas&experimental=true'
FABRIC = 'https://maven.fabricmc.net/'
MODRINTH = 'https://api.modrinth.com/v2/project/{}/version'
# Google's copy of Maven Central, which does not mind being asked for many files at once.
MAVEN = 'https://maven-central.storage-download.googleapis.com/maven2/'
# The mods that make a Fabric server faster and leave the game as it is, those that work together.
FABRIC_MODS = ['lithium', 'c2me-fabric', 'scalablelux', 'vmp-fabric', 'ferrite-core', 'alternate-current', 'servercore', 'fabric-api']
UBUNTU = 'https://archive.ubuntu.com/ubuntu/'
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

class LeftOut(Exception):
    """There is nothing to measure of a server, and why."""

def supported_version():
    """The Java Edition version this Flint speaks."""
    with open(os.path.join(REPO, 'src', 'java', 'mod.rs')) as f:
        return re.search(r'VERSION_NAME: &str = "([^"]+)"', f.read()).group(1)

def find_java(work, major):
    """The newest Java installed here or unpacked in work/java, if it is at least `major`: (its path, its version)."""
    best = (0, None, None)
    for j in {os.path.realpath(p) for p in glob.glob('/usr/lib/jvm/*/bin/java') + glob.glob(os.path.join(work, 'java', '**', 'bin', 'java'), recursive=True) + [shutil.which('java') or ''] if p}:
        m = re.search(r'version "((\d+)[^"]*)"', subprocess.run([j, '-version'], capture_output=True, text=True).stderr)
        if m and int(m.group(2)) > best[0]:
            best = (int(m.group(2)), j, m.group(1))
    if best[0] < major:
        sys.exit(f'needs Java {major} (Ubuntu: apt-get install openjdk-{major}-jre-headless; or unpack one in {work}/java)')
    return best[1], best[2]

def newer_libc(work):
    """The command prefix that runs a program with NEWER_UBUNTU's C library."""
    d = os.path.join(work, 'libc')
    root = os.path.join(d, 'root', 'usr', 'lib', 'x86_64-linux-gnu')
    loader = os.path.join(root, 'ld-linux-x86-64.so.2')
    if not os.path.exists(loader):
        d = empty_folder(d)
        os.makedirs(os.path.join(d, 'root'))
        packages = gzip.decompress(fetch(f'{UBUNTU}dists/{NEWER_UBUNTU}/main/binary-amd64/Packages.gz')).decode()
        for name in ('libc6', 'libgcc-s1'):
            about = dict(re.findall(r'^(\S+): (.*)', re.search(rf'^Package: {re.escape(name)}\n(?:.+\n)+', packages, flags=re.M).group(0), flags=re.M))
            deb = os.path.join(d, name + '.deb')
            download(UBUNTU + about['Filename'], deb, 'sha256', about['SHA256'])
            unpack_deb(deb, os.path.join(d, 'root'))
    return [loader, '--library-path', root]

def unpack_deb(deb, folder):
    """The files of an Ubuntu package, also where there is no dpkg."""
    if shutil.which('dpkg-deb'):
        subprocess.run(['dpkg-deb', '-x', deb, folder], check=True)
        return
    with open(deb, 'rb') as f:
        f.read(8)
        while head := f.read(60):  # (an `ar` archive: name, times and owners, size)
            name, size = head[:16].decode().strip(' /'), int(head[48:58])
            data = f.read(size + size % 2)[:size]
            if name.startswith('data.tar'):
                with open(os.path.join(os.path.dirname(deb), name), 'wb') as out:
                    out.write(data)
                subprocess.run(['tar', '-xf', out.name, '-C', folder], check=True)

def maven_jars(name, folder):
    """Download a library of Maven Central ("group:artifact:version") and all it needs: the jars."""
    jars, seen, todo = [], set(), [name.split(':')]
    while todo:  # (breadth first: of two versions, the one asked for closer to `name` counts)
        group, artifact, version = todo.pop(0)
        if (group, artifact) in seen:
            continue
        seen.add((group, artifact))
        base = f"{MAVEN}{group.replace('.', '/')}/{artifact}/{version}/{artifact}-{version}"
        pom = xml.etree.ElementTree.fromstring(fetch(base + '.pom'))
        for e in pom.iter():
            e.tag = e.tag.split('}')[-1]
        if pom.findtext('packaging') != 'pom':
            jars.append(os.path.join(folder, f'{artifact}-{version}.jar'))
            download(base + '.jar', jars[-1])
        for d in pom.findall('dependencies/dependency'):
            if d.findtext('scope', 'compile') in ('compile', 'runtime') and d.findtext('optional') != 'true':
                todo.append((d.findtext('groupId'), d.findtext('artifactId'), d.findtext('version').replace('${project.version}', version)))
    return jars

def empty_folder(*path):
    d = os.path.join(*path)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    return d

def fabric(bin_dir, mc, vanilla):
    """Mojang's server with the newest Fabric and the mods for speed: (what it is, what Java is to run)."""
    d = empty_folder(bin_dir, 'fabric')
    loader = re.search(r'<release>([^<]+)', fetch(FABRIC + 'net/fabricmc/fabric-loader/maven-metadata.xml').decode()).group(1)
    needs = fetch_json(f'{FABRIC}net/fabricmc/fabric-loader/{loader}/fabric-loader-{loader}.json')
    jars, mods, names = [], [], []
    for lib in needs['libraries']['common'] + needs['libraries'].get('server', []) + [{'name': f'net.fabricmc:fabric-loader:{loader}'}]:
        group, artifact, version = lib['name'].split(':')
        jars.append(os.path.join(d, f'{artifact}-{version}.jar'))
        download(f"{lib.get('url', FABRIC)}{group.replace('.', '/')}/{artifact}/{version}/{artifact}-{version}.jar", jars[-1])
    for mod in FABRIC_MODS:
        builds = fetch_json(MODRINTH.format(mod) + f'?loaders=%5B%22fabric%22%5D&game_versions=%5B%22{mc}%22%5D')
        if not builds:
            print(f'no {mod} for {mc}')
            continue
        build = max(builds, key=lambda b: b['date_published'])
        file = next((f for f in build['files'] if f['primary']), build['files'][0])
        mods.append(os.path.join(d, os.path.basename(file['filename'])))
        download(file['url'], mods[-1], 'sha512', file['hashes']['sha512'])
        with zipfile.ZipFile(mods[-1]) as z:
            about = json.loads(z.read('fabric.mod.json'), strict=False)
        names.append(f"{about.get('name', mod)} {about['version'].split('+')[0]}")
    if not mods:
        raise LeftOut(f'none of the mods has a build for {mc} yet')
    with open(os.path.join(d, 'mods.txt'), 'w') as f:
        f.write('\n'.join(mods) + '\n')
    return f"{mc}, Fabric {loader} with {', '.join(names)}", [
        f'-Dfabric.gameJarPath={vanilla}', f'-Dfabric.addMods=@{d}/mods.txt', '-cp', ':'.join(jars), needs['mainClass']['server'], '--nogui']

def minestom(bin_dir, mc, java):
    """The newest Minestom with the little server in bench/minestom: (what it is, what Java is to run)."""
    d = empty_folder(bin_dir, 'minestom')
    versions = re.findall(r'<version>([^<]+)', fetch(MAVEN + 'net/minestom/minestom/maven-metadata.xml').decode())
    version = next((v for v in reversed(versions) if v.endswith('-' + mc)), None)
    if not version:
        raise LeftOut(f'no build for {mc} yet')
    jars = maven_jars('net.minestom:minestom:' + version, d)
    # A compiler that a Java without one can run.
    ecj = re.search(r'<release>([^<]+)', fetch(MAVEN + 'org/eclipse/jdt/ecj/maven-metadata.xml').decode()).group(1)
    compiler = os.path.join(d, 'ecj.jar')
    download(f'{MAVEN}org/eclipse/jdt/ecj/{ecj}/ecj-{ecj}.jar', compiler)
    done = subprocess.run([java, '-jar', compiler, '-25', '-nowarn', '-proc:none', '-cp', ':'.join(jars), '-d', d, os.path.join(HERE, 'minestom', 'Flat.java')], capture_output=True, text=True)
    if done.returncode:
        sys.exit('bench/minestom does not compile any more:\n' + done.stdout + done.stderr)
    return version, [f'-Dminestom.chunk-view-distance={VIEW}', f'-Dminestom.entity-view-distance={VIEW}', '-cp', ':'.join([d, *jars]), 'Flat', str(PORT)]

def fetch_server(work, s, mc, flint, vanilla, java, java_version):
    """Download one server: {what it is, the command that starts it, ...}."""
    bin_dir = os.path.join(work, 'bin')
    def on_java(about, args):
        return {'about': f'{about}, Java {java_version}', 'cmd': [java, *HEAP, *args]}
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
        return {'about': about, 'cmd': [path], 'env': {'FLINT_SERVER_JAR': vanilla}, 'size_mb': round(os.path.getsize(path) / 1e6)}
    if s == 'vanilla':
        return on_java(mc, ['-jar', vanilla, '--nogui'])
    if s == 'fabric':
        return on_java(*fabric(bin_dir, mc, vanilla))
    if s in ('paper', 'folia'):
        try:
            build = max(fetch_json(PAPER_BUILDS.format(s, mc)), key=lambda b: b['id'], default=None)
        except urllib.error.HTTPError as e:
            if e.code != 404:
                raise
            build = None
        if not build:
            raise LeftOut(f'no build for {mc} yet')
        d = build['downloads']['server:default']
        path = os.path.join(bin_dir, os.path.basename(d['name']))
        download(d['url'], path, 'sha256', d['checksums']['sha256'])
        channel = '' if build['channel'] == 'STABLE' else f" ({build['channel'].lower()})"
        return on_java(f"{mc} build {build['id']}{channel}", ['-jar', path, '--nogui'])
    if s == 'purpur':
        try:
            build = fetch_json(PURPUR.format(mc) + '/latest')
        except urllib.error.HTTPError as e:
            if e.code != 404:
                raise
            raise LeftOut(f'no build for {mc} yet')
        path = os.path.join(bin_dir, 'purpur.jar')
        download(PURPUR.format(mc) + f"/{build['build']}/download", path, 'md5', build['md5'])
        kind = build['metadata'].get('type')
        return on_java(f"{mc} build {build['build']}" + (f' ({kind})' if kind else ''), ['-jar', path, '--nogui'])
    if s == 'canvas':
        builds = [b for b in fetch_json(CANVAS)['builds'] if b['channelVersion'] == mc and b['result'] == 'SUCCESS' and b['downloadUrl']]
        if not builds:
            raise LeftOut(f'no build for {mc} yet')
        build = max(builds, key=lambda b: b['buildNumber'])
        path = os.path.join(bin_dir, 'canvas.jar')
        download(build['downloadUrl'], path)
        channel = '' if build['channelName'] == 'stable' else f" ({build['channelName']})"
        # (Its log asks for the first of these.)
        return on_java(f"{mc} build {build['buildNumber']}{channel}", ['--add-modules=jdk.incubator.vector', '-jar', path, '--nogui'])
    if s == 'pumpkin':
        path = os.path.join(bin_dir, 'pumpkin')
        download(PUMPKIN + '/releases/download/nightly/pumpkin-X64-Linux', path)
        commit = subprocess.run(['git', 'ls-remote', PUMPKIN + '.git', 'refs/tags/nightly'], capture_output=True, text=True).stdout[:8]
        ldd = subprocess.run(['ldd', path], capture_output=True, text=True)
        missing = 'not found' in ldd.stdout + ldd.stderr
        return {'about': f'nightly build of commit {commit}', 'cmd': (newer_libc(work) if missing else []) + [path]}
    if s == 'minestom':
        return on_java(*minestom(bin_dir, mc, java))
    raise LeftOut('not known')

def fetch_servers(work, servers, flint):
    """Download what is measured. What each server is and how to start it goes in servers.json, and
    why there is nothing of one in absent.json."""
    os.makedirs(os.path.join(work, 'bin'), exist_ok=True)
    mc, out, absent = supported_version(), {}, {}
    wanted = next((v for v in fetch_json(VANILLA_VERSIONS)['versions'] if v['id'] == mc), None)
    if not wanted:
        sys.exit(f'Mojang has no version {mc}')
    info = fetch_json(wanted['url'])
    java, java_version = find_java(work, info['javaVersion']['majorVersion'])
    vanilla = os.path.join(work, 'bin', f'vanilla-{mc}.jar')
    download(info['downloads']['server']['url'], vanilla, 'sha1', info['downloads']['server']['sha1'])
    for s in servers:
        print('fetching', s, flush=True)
        try:
            out[s] = fetch_server(work, s, mc, flint, vanilla, java, java_version)
        except LeftOut as e:
            print(f'{NAMES[s]} left out: {e}')
            absent[s] = str(e)
    for name, new in (('servers.json', out), ('absent.json', absent)):
        path, others = os.path.join(work, name), {}
        if os.path.exists(path):
            with open(path) as f:
                others = {s: v for s, v in json.load(f).items() if s not in servers}
        with open(path, 'w') as f:
            json.dump(others | new, f, indent=1)
    return out

def write_settings(d, server, world):
    flat, bedrock = world == 'flat', PORT - 25565 + 19132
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

[java]
bind = "127.0.0.1:{PORT}"
lan_visibility = false

[bedrock]
bind = "127.0.0.1:{bedrock}"
lan_visibility = false
'''
    elif server == 'pumpkin':
        name, text = 'pumpkin.toml', f'''seed = "{SEED}"
default_gamemode = "{mode.capitalize()}"
spawn_protection = 0
allow_flight = true

[networking.java]
address = "127.0.0.1:{PORT}"
encryption = false
online_mode = false
max_players = 300
view_distance = {VIEW}
simulation_distance = {VIEW}

[networking.bedrock.nethernet]
address = "127.0.0.1:{bedrock}"

[telemetry]
enabled = false
'''
    elif server == LIBRARY:
        return  # (its settings are in its command and its code)
    else:
        name, text = 'server.properties', f'''motd=bench
server-ip=127.0.0.1
server-port={PORT}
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

def worlds(server):
    """What is measured on a server: {world: [(name in the results, `<bots>@<mode>`)]}."""
    return {w: phases for w, phases in WORLDS.items() if server != LIBRARY or w == 'flat'}

def use_port(work, port):
    """Take the port asked for (writing it down), or the one that was written down before."""
    global PORT
    path = os.path.join(work, 'port')
    if port:
        PORT = int(port)
        with open(path, 'w') as f:
            f.write(port)
    elif os.path.exists(path):
        with open(path) as f:
            PORT = int(f.read())
    for kind in (socket.SOCK_STREAM, socket.SOCK_DGRAM):
        for p in (PORT, PORT - 25565 + 19132):
            with socket.socket(socket.AF_INET, kind) as test:
                if kind == socket.SOCK_STREAM:
                    test.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                try:
                    test.bind(('0.0.0.0', p))
                except OSError:
                    sys.exit(f'port {p} is in use: give another with `setup --port N`')

def setup(work, servers, flint):
    # What was measured before was another build.
    for s in servers:
        for old in glob.glob(os.path.join(work, 'results', f'*-{s}-*.json*')):
            os.remove(old)
        shutil.rmtree(os.path.join(work, 'run', f'{s}-stress'), ignore_errors=True)
    about = fetch_servers(work, servers, flint)
    # Vanilla first: Pumpkin's superflat world is made from its.
    for s in sorted(about, key=lambda s: s != 'vanilla'):
        for w in worlds(s):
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
            if s in PAPER_KIN:
                # All bots come from one address.
                p = os.path.join(d, 'config', 'paper-global.yml')
                with open(p) as f:
                    text, n = re.subn(r'(\n  connection-throttle:) -?\d+', r'\1 -1', f.read())
                if n != 1:
                    sys.exit(f'{s}: no connection-throttle setting found')
                with open(p, 'w') as f:
                    f.write(text)


# ---- run ----

def cpu_used():
    """Seconds of CPU that all programs of this machine have used, since it was started."""
    with open('/proc/stat') as f:
        user, nice, system = f.readline().split()[1:4]
    return (int(user) + int(nice) + int(system)) / run_bench.TICK

class Others:
    """How much CPU everything but the benchmark uses, from when this is made. (Its own programs
    count when they have ended, so ask when the server and the bots have.)"""
    def __init__(self):
        self.t0, self.all0, self.own0 = time.time(), cpu_used(), self.own()

    def own(self):
        use = [resource.getrusage(who) for who in (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN)]
        return sum(u.ru_utime + u.ru_stime for u in use)

    def percent(self):
        """In percent of one core."""
        return round(100 * (cpu_used() - self.all0 - (self.own() - self.own0)) / (time.time() - self.t0), 1)

def busiest(seconds=3):
    """The programs that use the most CPU right now, to say what is in the way."""
    def look():
        out = {}
        for pid in filter(str.isdigit, os.listdir('/proc')):
            try:
                with open(f'/proc/{pid}/comm') as f:
                    out[pid] = (run_bench.proc_cpu(pid), f.read().strip())
            except OSError:
                pass  # it has ended
        return out
    before = look()
    time.sleep(seconds)
    used = sorted(((t - before[pid][0], name) for pid, (t, name) in look().items() if pid in before), reverse=True)
    return ', '.join(f'{name} {100 * t / seconds:.0f} %' for t, name in used[:4] if t > 0)

def wait_until_free(minutes=10):
    """Return when nothing else uses the CPU; if that takes too long, stop the benchmark."""
    end = time.time() + 60 * minutes
    while True:
        others = Others()
        time.sleep(4)
        if others.percent() <= QUIET:
            return
        if time.time() > end:
            print(f'Something else is using this machine ({busiest()}). Stopped; run this again when it is free, to carry on.')
            sys.exit(4)
        time.sleep(4)

def undisturbed(measure, tries=3):
    """measure(), when nothing else uses the machine, and again if something did meanwhile:
    (its result, how much of a core others used)."""
    for _ in range(tries):
        wait_until_free()
        others = Others()
        got = measure()
        used = others.percent()
        if used <= QUIET:
            return got, used
        print(f'others used {used} % of a core meanwhile ({busiest()}): once more', flush=True)
    print('Something else keeps using this machine. Stopped; run this again when it is free, to carry on.')
    sys.exit(4)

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

def measure(work, about, server, world):
    """Everything on one new world of a server: (the results, its log)."""
    d = new_world(work, server, world)
    os.environ.update(about.get('env', {}))
    first = None
    try:
        if world == 'terrain':
            first = first_player(about, server, d)
            new_world(work, server, world)
            time.sleep(3)
        res, log = run_bench.measure(server, PORT, READY[server], d, about['cmd'], [p for _, p in WORLDS[world]], tick_cmd=TICK_COMMAND[server])
    except Exception as e:  # it died while it was being measured
        res, log = {'server': server, 'error': repr(e)}, []
    if first is not None:
        res['first_player_s'] = first
    return res, log

def run(work, servers, rounds, minutes):
    if not os.path.exists(run_bench.BENCH):
        sys.exit('build the bots first: cargo build --release --manifest-path tools/bench/Cargo.toml')
    with open(os.path.join(work, 'servers.json')) as f:
        about = json.load(f)
    servers = [s for s in servers if s in about]
    t0, out = time.time(), results_dir(work)
    for r in range(rounds):
        order = servers[r % len(servers):] + servers[:r % len(servers)]
        for w in WORLDS:
            for s in order:
                path = os.path.join(out, f'{r + 1}-{s}-{w}.json')
                if w not in worlds(s) or os.path.exists(path):
                    continue
                if minutes and time.time() - t0 > minutes * 60:
                    print('out of time, run again for the rest')
                    sys.exit(3)
                (res, log), others = undisturbed(lambda: measure(work, about[s], s, w))
                res['others_cpu_pct'] = others
                with open(path + '.log', 'w') as f:
                    f.writelines(log)
                with open(path, 'w') as f:
                    json.dump(res, f)
                print(time.strftime('%H:%M:%S'), f'round {r + 1}: {s} on {w}:', res.get('error') or summary(res), flush=True)

def summary(res):
    return ', '.join(f"{p['bots']}@{p['mode']} {p['cpu_pct']:.0f}% {p['rss_mb_avg']:.0f} MB {p.get('tick_ms_avg')} ms" for p in res['phases'])


# ---- report ----

def scenarios(work, server, r):
    """One round of one server: {scenario: {metric: number}}, what went wrong, and where it fell behind."""
    out, wrong, behind = {}, [], []
    for w, phases in worlds(server).items():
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
            if c['corrections'] > MANY_CORRECTIONS * p['bots']:
                behind.append((name, c['corrections']))
            out[name] = {
                'cpu_pct': p['cpu_pct'], 'ram_mb': p['rss_mb_avg'], 'ram_peak_mb': p['rss_mb_peak'], 'tick_ms': p.get('tick_ms_avg'),
                'tick_p95_ms': p.get('tick_ms_p95'), 'join_ms': c['join_ms_p50'], 'world_ms': c.get('view_ms_p50'),
                'sent_mb_s': round(c['rx_mb'] / c['elapsed_s'], 2), 'chunks_s': c.get('chunks_per_s_late'), 'bots_cpu_pct': c.get('bots_cpu_pct'),
            }
    return out, wrong, behind

def machine():
    with open('/proc/cpuinfo') as f:
        info = f.read()
    cpu = re.search(r'model name\s*:\s*(.+)', info)
    cores = len(set(re.findall(r'physical id\s*:\s*(\d+).*?core id\s*:\s*(\d+)', info, flags=re.S)))
    with open('/proc/meminfo') as f:
        ram = int(re.search(r'MemTotal:\s*(\d+)', f.read()).group(1)) / 1024 ** 2
    virtual = re.search(r'^flags\s*:.*\bhypervisor\b', info, flags=re.M)
    count = f'{os.cpu_count()} vCPUs' if virtual or not cores else f'{cores} cores, {os.cpu_count()} threads'
    return f"{count} ({cpu.group(1).strip() if cpu else 'unknown'}), {ram:.0f} GB of memory"

def system():
    """The operating system, and how the CPU's clock is governed where that can be seen."""
    out = [platform.freedesktop_os_release().get('PRETTY_NAME', 'Linux'), f"kernel {platform.release().split('-')[0]}"]
    try:
        with open('/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor') as f:
            out.append(f'CPU governor "{f.read().strip()}"')
    except OSError:
        pass
    return ', '.join(out)

def collect(work, servers, rounds, where):
    with open(os.path.join(work, 'servers.json')) as f:
        about = json.load(f)
    with open(os.path.join(work, 'absent.json')) as f:
        absent = json.load(f)
    doc = {'date': datetime.date.today().isoformat(), 'minecraft': supported_version(), 'where': where, 'machine': machine(), 'system': system(), 'rounds': rounds,
           'servers': {}, 'absent': {s: absent[s] for s in servers if s in absent}, 'results': {}, 'left_out': {}, 'behind': {}}
    for s in servers:
        if s not in about:
            continue
        doc['servers'][s] = {k: about[s][k] for k in ('about', 'size_mb') if k in about[s]}
        seen, wrong, behind = {}, [], {}
        for r in range(1, rounds + 1):
            one, w, late = scenarios(work, s, r)
            wrong += w
            for name, times in late:
                behind.setdefault(name, []).append(times)
            for name, metrics in one.items():
                for m, v in metrics.items():
                    if v is not None:
                        seen.setdefault(name, {}).setdefault(m, []).append(v)
        # Each number: the median of the rounds, the lowest and the highest.
        doc['results'][s] = {n: {m: [round(statistics.median(v), 2), min(v), max(v)] for m, v in ms.items()} for n, ms in seen.items()}
        if wrong:
            doc['left_out'][s] = wrong
        if behind:
            doc['behind'][s] = behind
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

# The row of the library, which has only been on the superflat world.
LIBRARY_ROWS = [('Starting up, new superflat world', 'start-flat', 'startup_s', 's'), ('Memory with nobody online', 'start-flat', 'ram_mb', 'MB')] + [
    (f'{a}, {what}', name, b, c) for name, what in (('walk100', '100 players walking'), ('run50', '50 players running apart')) for a, b, c in LOAD]
# Servers that people ask about and that are not measured. (Looked up on December 24, 2026.)
NOT_HERE = """- **Leaf, Pufferfish, Leaves, Gale, DivineMC** (made from Paper) and **Luminol** (made from Folia): none has
  a build for 26.4 yet.
- **Horizon** (made from Purpur by one person) has a build; the servers it is made from stand for it.
- **SteelMC** (written in Rust, like Flint): its newest build is for 26.3, and it says itself that
  survival mode is not finished.
- **Forge and NeoForge:** made for mods that add to the game, not for speed."""

TITLES = {'walk100': '100 players on a superflat world', 'run50': '50 players running apart', 'near25': '25 players joining a new world', 'near100': '100 players on a normal world', 'fly10': '10 players flying'}
BOTS = {name: int(spec.split('@')[0]) for phases in WORLDS.values() for name, spec in phases}
# How many chunks a second come into view of the players who travel: each crosses a chunk's 16 blocks
# at 10 blocks a second, and their view is 2 * VIEW + 1 chunks wide.
NEW_LAND = {name: bots * (2 * VIEW + 1) * 10 / 16 for name, bots in (('fly10', 10), ('run50', 50))}

def land_missing(doc, server, scenario):
    """Whether a server sent travelling players less than half of what came into their view."""
    sent = doc['results'][server].get(scenario, {}).get('chunks_s')
    return scenario in NEW_LAND and sent is not None and sent[0] < NEW_LAND[scenario] / 2

def full_servers(doc):
    """The servers of a benchmark that one can play vanilla on, which are compared with each other."""
    return [s for s in SERVERS if s in doc['results'] and s != LIBRARY]

def row(doc, servers, scenario, metric):
    """One row of a table: ({server: number}, who left out much of the work, the best number). The
    best is the lowest of those who did the work, and None for what is no contest."""
    v = {s: doc['results'][s].get(scenario, {}).get(metric, [None])[0] for s in servers}
    missing = {s for s in servers if land_missing(doc, s, scenario)}
    best = min((x for s, x in v.items() if x is not None and s not in missing), default=None) if metric not in ('sent_mb_s', 'chunks_s') else None
    return v, missing, best

def table(doc, rows, servers=None):
    """A markdown table; the best of each row is bold (where less is better). Whoever leaves out
    much of the work cannot be the best at it, and it says so."""
    servers = [s for s in servers if s in doc['results']] if servers else full_servers(doc)
    out = ['| | ' + ' | '.join(NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for label, scenario, metric, unit in rows:
        v, missing, best = row(doc, servers, scenario, metric)
        if not any(x is not None for x in v.values()):
            continue  # not measured yet back then
        cells = ['n/a' if v[s] is None else UNITS[unit](v[s]) + (' (land missing)' if metric == 'cpu_pct' else '') if s in missing else
                 f'**{UNITS[unit](v[s])}**' if v[s] == best else UNITS[unit](v[s]) for s in servers]
        out.append(f'| {label} | ' + ' | '.join(cells) + ' |')
    return '\n'.join(out)

def first_of_all(doc):
    """Whether Flint is the best in every row where there is a best."""
    rows = [row(doc, full_servers(doc), scenario, metric) for _, group in FULL for _, scenario, metric, _ in group]
    return all(v['flint'] == best for v, _, best in rows if best is not None)

def words(names):
    return ' and '.join([', '.join(names[:-1]), names[-1]] if len(names) > 1 else names)

def standing(newest):
    """What the README says of Flint's place among the others: no more than the numbers allow."""
    home = newest[HOME]
    others = rivals(home)
    where = words([WHERE[w] for w in desk_first(newest)])
    if all(first_of_all(d) for d in newest.values()):
        text = f"""**Flint is the fastest full Minecraft server we've tested.** In our benchmark for {home['minecraft']}, on {where},
it had the shortest ticks and used the least CPU and memory of all servers that did the whole work. The others were {others}."""
    else:
        text = f'Flint next to {others}, on {where}. The best of each row is bold.'
    import stress  # (which needs this file, too)
    limits = []
    if found := results_of(HOME, 'stress'):
        lost, scenes = stress.lost(found[0])
        there = [in_text(s) for s in stress.SERVERS if s in found[0]['results'] and s != 'flint']
        if lost:
            who = '; '.join(f"{title} ({'all of them' if len(better) == len(there) else words([in_text(s) for s in better])})" for title, better in lost)
            limits.append(f'In {len(lost)} of the {scenes} [stress scenes](docs/stress.md), measured with {words(there)}, another server is faster: {who}.')
    if LIBRARY in home['results']:
        limits.append('[Minestom](docs/benchmarks.md#next-to-a-library-minestom) has shorter ticks on flat land. It is a library to build a server with, not one to play vanilla on.')
    out = [textwrap.fill(' '.join(text.split()), 100, break_long_words=False, break_on_hyphens=False)]
    if limits:
        out.append("It is our own benchmark, and Flint doesn't win everything:")
        out.append('\n'.join(textwrap.fill(l, 100, initial_indent='- ', subsequent_indent='  ', break_long_words=False, break_on_hyphens=False) for l in limits))
    return '\n\n'.join(out)

def rivals(doc):
    """The names of the full servers that Flint was measured with."""
    return words([in_text(s) for s in full_servers(doc) if s != 'flint'])

def in_text(server):
    """A server's name within a sentence."""
    return {'vanilla': 'vanilla', 'fabric': 'Fabric with mods for speed'}.get(server, NAMES[server])

def desk_first(machines):
    """The machines in the order of the README: a real computer says more than one in the cloud."""
    return sorted(machines, key=lambda w: w == HOME)

def short_tables(docs):
    """The most important rows of each machine; the desktop's come first and the others fold up."""
    out = []
    for w in desk_first(docs):
        d = docs[w]
        day = datetime.date.fromisoformat(d['date'])
        title = f"On {WHERE[w]}: {d['machine']}. Measured on {day:%B} {day.day}, {day.year}."
        t = table(d, SHORT)
        if 'land missing' in t:
            t += '\n\n"Land missing": the server sent flying players less than half of the land that came into view.'
        out.append(f'{title}\n\n{t}' if not out else f'<details>\n<summary>{title}</summary>\n\n{t}\n\n</details>')
    return '\n\n'.join(out)

def processor(machine):
    """The short name of the processor in what machine() says."""
    name = re.search(r'\((.+)\),', machine)
    return re.sub(r'\(R\)|\(TM\)| Processor|\d+-Core| CPU', '', name.group(1)).strip() if name else 'unknown'

def history(docs, folder):
    """What each benchmark found with 100 players on a normal world, newest first."""
    servers = [s for s in SERVERS if any('near100' in d['results'].get(s, {}) for d in docs)]
    out = ['| Date | Processor | ' + ' | '.join(NAMES[s] for s in servers) + ' |', '|---|---|' + '---:|' * len(servers)]
    for d in docs:
        cells = [processor(d['machine'])]
        for s in servers:
            m = d['results'].get(s, {}).get('near100')
            cells.append('n/a' if not m else ' · '.join(UNITS[u](m[k][0]) for k, u in (('cpu_pct', '%'), ('ram_mb', 'MB'), ('tick_ms', 'ms')) if k in m))
        out.append(f"| [{d['date']}]({folder}/{d['date']}.json) | " + ' | '.join(cells) + ' |')
    return '\n'.join(out)

def page(docs, where, others):
    """The page of one machine. `others`: the machines that have one too."""
    d = docs[0]
    folder = 'benchmarks' + ('' if where == HOME else '/' + where)
    versions = '\n'.join(f"- **{NAMES[s]}:** {a['about']}" + (f" ({a['size_mb']} MB download)" if 'size_mb' in a else '') for s, a in d['servers'].items())
    tables = '\n\n'.join(f'### {title}\n\n{table(d, rows)}' for title, rows in FULL)
    left = ''.join(f'\n- {NAMES[s]}, {w}' for s, ws in d['left_out'].items() for w in ws)
    left = f'\n\nLeft out, because the server did not keep up with the bots or failed:\n{left}' if left else ''
    behind = ''.join(f"\n- {NAMES[s]}, {TITLES[n]}: about {round(statistics.median(times) / BOTS[n])} times per player{'' if len(times) == d['rounds'] else f' (in {len(times)} of {d["rounds"]} rounds)'}"
                     for s, parts in d.get('behind', {}).items() for n, times in parts.items())
    behind = f'''\n\nToo busy to follow its players, so that it kept moving them back to where it last saw them:\n{behind}''' if behind else ''
    library = '' if LIBRARY not in d['results'] else f"""

## Next to a library: Minestom

[Minestom](https://minestom.net) is not a server to play vanilla on but a library to build one of your
own with, and it is known for being light. It brings no mobs, no crafting, no redstone, no terrain, no
furnaces or chests that work and no saved worlds: whoever uses it writes what their game needs. So it
stands apart here, with a [server of 80 lines](../bench/minestom/Flat.java) that has vanilla's
superflat world and nothing else, and only with players who walk about on it. Flint runs its whole
game meanwhile, mobs included.

{table(d, LIBRARY_ROWS, ['flint', LIBRARY])}"""
    absent = ''.join(f'\n- **{NAMES[s]}:** {why}.' for s, why in d.get('absent', {}).items())
    rounds = 'Each server was measured once, so treat small differences as noise.'
    if d['rounds'] > 1:
        rounds = f"Each server was measured {d['rounds']} times, taking turns, and the tables show the median."
    hired = " The cloud lends out\nmachines with different processors, so only the servers within a row can be compared." if where == HOME else ''
    seen_from = 'measured again every week' if where == HOME else f'on {WHERE[where]}'
    stress = page_name(where if results_of(where, 'stress') else HOME, 'stress')
    elsewhere = ''.join(f'\nThe same on {WHERE[o]}: [{page_name(o)}]({page_name(o)}).' for o in others)
    return f'''# Benchmarks{'' if where == HOME else f': {WHERE[where]}'}

Flint next to Mojang's own server (vanilla) and the fastest other servers for the same version of
Minecraft, {seen_from}. This page is written by
[`bench/compare.py`](../bench/compare.py); the numbers behind it are in [`{folder}/`]({folder}). Big
redstone machines, blasts, floods and crowds of mobs have a page of their own:
[stress scenes]({stress}).{elsewhere}

## {d['date']}, Minecraft {d['minecraft']}

{versions}

CPU is in percent of one core, so 100 % is one core fully busy. A server keeps up with the game
as long as a tick takes less than 50 ms. The best of each row is bold.
Chunks are 16 blocks wide. "Land missing": the server sent travelling players less than half of the
chunks that came into their view ({', '.join(f'{n:.0f} a second for the {what}' for n, what in ((NEW_LAND['fly10'], '10 who fly'), (NEW_LAND['run50'], '50 who run')))}),
so they moved into nothing. That saves a server most of the work, so it cannot be the best of such a row.

{tables}{left}{behind}{library}

## Not measured

What a table does not show, it says nothing about. Missing for Minecraft {d['minecraft']}:
{absent}
{NOT_HERE}

## Over time

100 players near spawn on a normal world: CPU, memory and average time per tick.{hired}

{history(docs, folder)}

## How it is measured

- **Same work for everyone.** Bots join over the network like real Java players, get every chunk
  in view and move around. All servers run in offline mode with view and simulation distance
  {VIEW} and the same seed, and each run starts on a new world. The other settings are the
  servers' own defaults, apart from the ones that would throw out or slow down a crowd of bots.
- **Starting up** ends when the server says that it is ready. That does not mean the same
  everywhere: some servers are ready while they still look for a new world's spawn point. The
  row for the first player is the time from the start until somebody who joins at once is in.
- **The builds people download:** Flint's development build, Pumpkin's nightly build and the newest
  build of the others, on Java with `{' '.join(HEAP)}`. "Fabric with mods" is Mojang's server with the
  mods people add to make it faster, all that have a build for this version and work together.
- **Same machine:** {d['machine']}{', ' + d['system'] if 'system' in d else ''}.
  It is {WHERE[where]}, and the bots run on it too. {rounds}
  Whatever else ran on it used less than a quarter of one core meanwhile; if it was more, the
  server was measured again.
  Machines and days differ: compare the servers within one table first, and a server's own numbers
  from different days hardly at all.
- **A small machine.** A server that uses about as much CPU as the bots leave of the machine is
  out of breath. Its ticks take long because of that, and would take less on a bigger machine.
- **Not exactly the same game.** No feature of vanilla is known to be missing from Flint, but small
  differences remain ([what is left](../TODO.md)). Pumpkin lists parts of vanilla as still
  [in progress](https://github.com/Pumpkin-MC/Pumpkin#features). Paper and what is made from it
  change some of vanilla's rules to save time. The bots on this
  page only move: they do not fight, build or run farms. The [stress scenes]({stress}) show how
  the servers do with big machines, building and crowds of mobs.

To run it yourself: `bench/compare.py setup`, `run` and `report` (its first lines say what it needs).
'''

def page_name(where, page='benchmarks'):
    return f'{page}.md' if where == HOME else f'{page}-{where}.md'

def put_between(path, text, name='benchmark'):
    """Replace what is between two markers of a page."""
    with open(path) as f:
        old = f.read()
    new, n = re.subn(rf'(<!-- {name}:start[^>]*-->(\n?)).*?(<!-- {name}:end -->)', lambda m: m.group(1) + text + m.group(2) + m.group(3), old, flags=re.S)
    if n != 1:
        sys.exit(f'{path}: no {name} markers')
    with open(path, 'w') as f:
        f.write(new)

def folder_of(where, page='benchmarks'):
    """Where the published results of one machine are."""
    d = os.path.join(REPO, 'docs', page, *([] if where == HOME else [where]))
    os.makedirs(d, exist_ok=True)
    return d

def results_of(where, page='benchmarks'):
    """The published results of one machine, newest first."""
    docs = []
    for p in sorted(glob.glob(os.path.join(REPO, 'docs', page, *([] if where == HOME else [where]), '*.json')), reverse=True):
        with open(p) as f:
            docs.append(json.load(f))
    return docs

def report(work, servers, rounds, where):
    doc = collect(work, servers, rounds, where)
    with open(os.path.join(folder_of(where), doc['date'] + '.json'), 'w') as f:
        json.dump(doc, f, indent=1)
        f.write('\n')
    write_pages()

def write_pages():
    docs_dir = os.path.join(REPO, 'docs')
    docs = {w: found for w in WHERE if (found := results_of(w))}
    for w in docs:
        with open(os.path.join(docs_dir, page_name(w)), 'w') as f:
            f.write(page(docs[w], w, [o for o in docs if o != w]))
    # (A machine that has not measured the newest version of Minecraft yet has nothing to say here.)
    newest = {w: found[0] for w, found in docs.items() if found[0]['minecraft'] == docs[HOME][0]['minecraft']}
    short = short_tables(newest)
    readme = os.path.join(REPO, 'README.md')
    put_between(readme, f'''{standing(newest)}

{short}

The players are bots on a normal world; 100 % CPU is one core fully busy. No feature of vanilla is
known to be missing from Flint, but small differences remain. The [benchmark page](docs/benchmarks.md)
is updated every week and has more numbers, how they are measured, and which servers are missing.''')
    first = all(first_of_all(d) for d in newest.values())
    claim = f" It is the fastest full Minecraft server [we've tested](#how-it-compares), ahead of {rivals(newest[HOME])}."
    put_between(readme, claim if first else '', 'benchmark-claim')
    put_between(os.path.join(docs_dir, 'technical.md'), short)


def main():
    a = sys.argv[1:]
    if not a or a[0] not in ('setup', 'run', 'report', 'pages') or len(a) % 2 == 0:
        sys.exit(__doc__)
    opts = {'--work': os.path.expanduser('~/flint-bench'), '--flint': '', '--servers': ','.join(SERVERS), '--rounds': '3', '--minutes': '0', '--port': '', '--machine': HOME}
    for k, v in zip(a[1::2], a[2::2]):
        if k not in opts:
            sys.exit(__doc__)
        opts[k] = v
    work, servers, rounds = os.path.abspath(opts['--work']), opts['--servers'].split(','), int(opts['--rounds'])
    if opts['--machine'] not in WHERE:
        sys.exit(f"--machine is one of {', '.join(WHERE)} (WHERE in compare.py has them)")
    if a[0] == 'pages':
        return write_pages()
    os.makedirs(work, exist_ok=True)
    if a[0] == 'report':
        return report(work, servers, rounds, opts['--machine'])
    use_port(work, opts['--port'])
    if a[0] == 'setup':
        setup(work, servers, opts['--flint'] and os.path.abspath(opts['--flint']))
    else:
        run(work, servers, rounds, float(opts['--minutes']))

if __name__ == '__main__':
    main()
