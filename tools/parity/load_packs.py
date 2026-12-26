#!/usr/bin/env python3
"""Load real data packs, each alone with vanilla's own, on vanilla and on Flint, and compare which are taken and what the
logs say of each.

  load_packs.py FLINT_BINARY SERVER_JAR LIBRARIES WORK_FOLDER LIST

LIST: a file with the paths of the packs (.zip), one a line. LIBRARIES: the folder of the server's libraries.
JAVA: java's folder (Java 25). Vanilla loads the packs in one process (LoadPacks.java: a second a pack, instead of twenty for a
server); its log stays in WORK_FOLDER/vanilla.txt and is used again if the list is the same. WORKERS (2): how many of Flint's
servers run at once, on ports from PORT (27000) on. SHOW="name.zip ...": all that differs in these packs, the texts whole.
"""
import collections, glob, hashlib, os, re, shutil, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
WORKERS = int(os.environ.get('WORKERS', 2))
JAVA = os.environ.get('JAVA', '')
# Said by one side only, or differently on purpose.
PASSED = re.compile(r'^INFO |No key layers|Registry loading errors|Failed to load datapacks|\[Warning\]|Failed to get system info')


def vanilla(jar, libraries, work, packs, out):
    mark = hashlib.sha1('\n'.join(packs).encode()).hexdigest()
    if os.path.exists(out) and open(out, errors='replace').readline().strip() == mark:
        return
    path = ':'.join([jar, *glob.glob(f'{libraries}/**/*.jar', recursive=True)])
    tool = lambda name: os.path.join(JAVA, 'bin', name) if JAVA else name
    classes, run = f'{work}/classes', f'{work}/run'
    os.makedirs(classes, exist_ok=True)
    os.makedirs(run, exist_ok=True)
    subprocess.run([tool('javac'), '-cp', path, '-d', classes, f'{HERE}/LoadPacks.java'], check=True)
    with open(out + '.new', 'w') as f:
        f.write(mark + '\n')
        f.flush()
        subprocess.run([tool('java'), '-Xmx2G', '-cp', f'{path}:{classes}', 'LoadPacks', run, *packs], cwd=run, stdout=f, stderr=subprocess.DEVNULL, check=True)
    os.replace(out + '.new', out)


def flint(binary, work, i, pack):
    """The log of a start in a fresh world with this pack, as LoadPacks shows vanilla's."""
    name, at, port = os.path.basename(pack), f'{work}/f{i}', int(os.environ.get('PORT', 27000)) + 10 * (i % 60)
    shutil.rmtree(at, ignore_errors=True)
    os.makedirs(at + '/world/datapacks')
    shutil.copy(pack, at + '/world/datapacks/')
    with open(at + '/flint.toml', 'w') as f:
        f.write('online_mode = false\nfit_to_machine = false\nlevel_type = "flat"\ngenerate_structures = false\nseed = "1"\nview_distance = 3\n'
                f'initial_enabled_packs = "vanilla,file/{name}"\n[java]\nbind = "127.0.0.1:{port}"\n[bedrock]\nenabled = false\nbind = "127.0.0.1:{port + 4}"\n')
    log = at + '/log.txt'
    with open(log, 'wb') as out:
        server = subprocess.Popen([binary], cwd=at, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT)
    end, limit = 'no end', time.time() + 60
    while time.time() < limit and end == 'no end':
        if b'Flint ready' in open(log, 'rb').read():
            end = 'taken'
            time.sleep(0.3)  # (Advancements are made ready beside the first ticks.)
        elif server.poll() is not None:
            end = 'refused'
        else:
            time.sleep(0.05)
    if server.poll() is None:
        try:
            server.communicate(b'stop\n', timeout=20)
        except subprocess.TimeoutExpired:
            server.kill()
            end = 'did not stop'
    text = open(log, 'rb').read().decode(errors='replace')
    if 'starting with the vanilla' in text:
        end = 'refused'
    shutil.rmtree(at)
    return name, text.split('\n'), end


def packs_of(path):
    """Vanilla's log: each pack's lines, and how it ended."""
    out, name = {}, None
    for line in open(path, errors='replace', newline='\n'):
        line = line.rstrip('\n')
        m = re.match(r'^(?:\[[^\]]*\] \[main/INFO\]: )?==== (.*)$', line)
        if m and name is None:
            name = m[1]
            out[name] = ([], None)
        elif m:
            out[name] = (out[name][0], m[1])
            name = None
        elif name:
            out[name][0].append(line)
    return out


def said(lines, java):
    """What a log says: the registry entries that are wrong with their reasons, and the other lines (each with those that go on from it)."""
    entries, other, last, reg = {}, [], None, None
    for line in lines:
        if not line.strip() or re.match(r'^\s+at |^\s+\.\.\. |^See https', line):
            continue
        if m := re.match(r'^> Errors in registry (?:minecraft:)?(.*):$', line):
            reg, last = m[1], None
        elif m := re.match(r'^>> Errors in element (?:minecraft:)?([^ ]*)(?: \(data pack .*?\.zip\))?: ?(.*)$', line):
            last = (reg, m[1])
            entries[last] = m[2]
        elif not java and (m := re.match(r'^(?:minecraft:)?([a-z_/]+) (?:minecraft:)?([^ ]+?)(?: \(data pack [^)]*\))?: (.*)$', line)):
            last = (m[1], m[2])
            entries[last] = m[3]
        elif m := re.match(r'^\[[\d:]+\] \[[^/]*/(\w+)\]: (.*)$' if java else r'^\[[\d:]+ +(\w+)\] (.*)$', line):
            last = None
            other.append(f'{m[1]} {m[2]}')
        elif java and (m := re.match(r'^(Caused by: )?[\w.$]+(?:Exception|Error): ?(.*)$', line)):
            # The innermost reason is the one that says something.
            if last and (m[1] or not entries[last]):
                entries[last] = m[2]
            elif not last and other:
                other[-1] = re.sub(r'\0.*', '', other[-1], flags=re.S) + '\0' + m[2]
        elif last:
            entries[last] += '\n' + line
        elif other:
            other[-1] += '\n' + line
    return entries, other


def words(text):
    """The words of a message in no order, and numbers however they are written: Flint sorts the keys of JSON objects, and vanilla
    shows the numbers as they stand in the file."""
    text = re.sub(r"data pack file/\S+: |datapack: |(?<=fallback type: )file/.*?\.zip: |Can't parse function line \d+: '.*': ", '', text).replace('data pack', 'datapack')
    text = re.sub(r'in pack \S+(?=, ignoring)', 'in pack', text)
    text = text.replace('":', '" ')
    number = lambda w: f'{float(w):.12g}' if re.fullmatch(r'-?\d+(\.\d*)?([eE][-+]?\d+)?', w) else w
    return tuple(sorted(map(number, re.findall(r'-?\d+(?:\.\d*)?(?:[eE][-+]?\d+)?(?![\w:./#-])|[\w:./#-]+', text))))


def main():
    binary, jar, libraries, work, listed = sys.argv[1:]
    packs, show = open(listed).read().split(), os.environ.get('SHOW', '').split()
    work = os.path.abspath(work)
    os.makedirs(work, exist_ok=True)
    vanilla(os.path.abspath(jar), libraries, work, packs, work + '/vanilla.txt')
    theirs = packs_of(work + '/vanilla.txt')
    kinds, ends = collections.Counter(), collections.Counter()
    chosen = [p for p in packs if not show or os.path.basename(p) in show]
    with ThreadPoolExecutor(WORKERS) as pool:
        for name, lines, end in pool.map(lambda a: flint(os.path.abspath(binary), work, *a), enumerate(chosen)):
            differ = []
            (ve, vo), (fe, fo) = said(theirs[name][0], True), said(lines, False)
            for k in sorted({*ve, *fe}):
                v, f = ve.get(k), fe.get(k)
                if v is None or f is None or words(v) != words(f):
                    kinds[('only vanilla' if f is None else 'only Flint' if v is None else 'words') + ' ' + k[0]] += 1
                    differ.append((*k, f'\n     V {v}\n     F {f}'))
            vo, fo = ({words(t.replace('\0', ': ')): t for t in o if not PASSED.search(t)} for o in (vo, fo))
            for who, mine, other in ('V', vo, fo), ('F', fo, vo):
                for k in mine.keys() - other.keys():
                    kinds[f'{who} says'] += 1
                    differ.append((who, 'says', mine[k].replace('\0', ': ')))
            ends[(theirs[name][1], end)] += 1
            if theirs[name][1] != end:
                differ.insert(0, ('END', f'vanilla {theirs[name][1]}, Flint {end}', ''))
            if differ:
                print(f'## {name}: {len(differ)}')
                for d in differ if show else differ[:4]:
                    print('  ', ' '.join(d) if show else ' '.join(d)[:600])
                sys.stdout.flush()
    print(f'{len(chosen)} packs; vanilla and Flint:', ', '.join(f'{v}/{f} {n}' for (v, f), n in ends.items()))
    print('differ:', ', '.join(f'{k} {n}' for k, n in kinds.most_common()))


main()
