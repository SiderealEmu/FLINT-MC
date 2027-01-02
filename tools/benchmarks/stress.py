#!/usr/bin/env python3
"""Stress scenes: the same big machines, blasts, floods and crowds on Flint and other servers.

usage: stress.py run    [options]   measure the scenes (what is already measured is skipped)
       stress.py check  [options]   look tick by tick whether each server's machines do what
                                    vanilla's do
       stress.py report [options]   write docs/stress/<date>.json and docs/stress.md
       stress.py page               write the page again from the newest results
       stress.py list               name the scenes

options: --work DIR       the folder `compare.py setup` made (default ~/flint-bench): run that first
         --servers LIST   default: those of compare.py that can (SERVERS below)
         --scenes LIST    default all of them
         --rounds N       how often everything is measured (default 3); the page shows the median
         --minutes N      `run` starts no other server after N minutes: exit code 3 means there is
                          more to do
         --machine NAME   which machine this is, as for compare.py

As with compare.py nothing else may use the CPU meanwhile (exit code 4 if something does).

Every scene is built by commands on a superflat world, in a field of 192 by 192 blocks around the
spawn point, while the game is frozen; ten players hover over it. The clocks start at the same
tick everywhere, so `check` can hold the machines of one server against another's. A server keeps
running from scene to scene (Java compiles as it goes), and one that dies is started again.

Two kinds of scene: a lasting one runs for some seconds, then it is measured. One that is over
soon (a blast, a flood) is done once to warm up, and measured from its first tick the second time.
Needs what compare.py needs and `ss` (Ubuntu: iproute2).
"""
import datetime, glob, json, os, re, shutil, statistics, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import compare, run_bench
from scenes import *

# Folia and Canvas have no `tick` command to freeze and step the game with, and Minestom has no
# redstone, no mobs and no blasts.
SERVERS = [s for s in compare.SERVERS if s not in ('folia', 'canvas', 'minestom')]
WATCHERS = 10
WARM_S, SAMPLE_S = 9, 12


# ---- a server and its field ----

class Field:
    def __init__(self, work, name):
        with open(os.path.join(work, 'servers.json')) as f:
            self.about = json.load(f)[name]
        self.work, self.name, self.bots, self.marks, self.playing = work, name, 0, 0, []
        d = os.path.join(work, 'run', f'{name}-stress')
        if not os.path.exists(d):
            shutil.copytree(os.path.join(work, 'run', f'{name}-flat'), d, ignore=shutil.ignore_patterns('world*', 'logs'))
            compare.write_settings(d, name, 'flat')
            config = {'flint': 'flint.toml', 'pumpkin': 'pumpkin.toml'}.get(name, 'server.properties')
            with open(os.path.join(d, config)) as f:
                text = f.read()
            with open(os.path.join(d, config), 'w') as f:
                f.write(re.sub(r'(gamemode"? ?= ?"?)survival', r'\1creative', text).replace('"Survival"', '"Creative"'))
        self.dir = d

    def start(self):
        for sub in ('world', 'world_nether', 'world_the_end', 'logs') + (('data',) if self.name == 'pumpkin' else ()):
            shutil.rmtree(os.path.join(self.dir, sub), ignore_errors=True)
        if self.name == 'pumpkin':
            shutil.copytree(os.path.join(self.work, 'flat-template'), os.path.join(self.dir, 'world'))
        self.srv = compare.start(self.about, self.name, self.dir)
        while self.srv.startup is None:
            if self.srv.p.poll() is not None or time.time() - self.srv.t0 > 300:
                raise RuntimeError('did not start')
            time.sleep(0.1)
        time.sleep(3)
        self.ask(*(f'gamerule {r}' for r in ('spawn_mobs false', 'spawn_patrols false', 'spawn_wandering_traders false', 'spawn_phantoms false', 'advance_time false',
                                            'advance_weather false', 'random_tick_speed 0', 'max_block_modifications 2000000', 'max_entity_cramming 0')))
        self.ask(f'forceload add {LOW} {LOW} {HIGH} {HIGH}', 'time set noon', 'difficulty hard')
        self.clear(everything=True)

    def ask(self, *commands, patience=120):
        """Run commands: the lines the server wrote until it had done them all."""
        self.marks += 1
        said, mark = len(self.srv.log), f'stress:mark{self.marks}x'
        for c in commands:
            self.srv.send(c)
        # (The complaint about a function that is not there comes after the answers before it.)
        self.srv.send('function ' + mark)
        until = time.time() + patience
        while time.time() < until:
            new = self.srv.log[said:]
            if any(mark in line for line in new):
                return new
            if self.srv.p.poll() is not None:
                raise RuntimeError('the server died: ' + ''.join(self.srv.log[-5:]))
            time.sleep(0.02)
        raise RuntimeError(f'no answer for {patience} s')

    def players(self, n, mode, seconds):
        self.bots += 1
        cmd = [run_bench.BENCH, f'127.0.0.1:{compare.PORT}', str(n), str(seconds), mode, '50', f's{self.bots}x']
        p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.playing.append(p)
        return p

    def stop(self):
        if self.srv.p.poll() is None:
            self.srv.stop(20)
        for p in self.playing:
            p.kill()
            p.wait()
        self.playing = []

    def clear(self, everything=False):
        self.ask('kill @e[type=!player]', 'gamerule random_tick_speed 0')
        step = 4 if everything else 7
        self.ask(*(f'fill {LOW} {y} {LOW} {HIGH} {min(y + step - 1, TOP)} {HIGH} air strict' for y in range(Y, TOP + 1, step)),
                 f'fill {LOW} {Y - 3} {LOW} {HIGH} {Y - 1} {HIGH} stone')
        self.ask('kill @e[type=!player]')

    def build(self, scene):
        """Clear the field and build a scene while the game stands still: what went wrong."""
        self.ask('tick unfreeze')
        self.clear()
        time.sleep(1)
        self.ask('tick freeze')
        said = self.ask(*scene.build())
        time.sleep(1)
        return [l.strip() for l in said if 'stress:mark' not in l and re.search(r'rror|nknown|xpected|ncorrect|nvalid|not loaded|Too many|HERE', l)][:5]

    def game_time(self):
        said = self.ask('time query gametime')
        for line in said:
            m = re.search(r'(?:ime is|ime:?|is) (\d+)', line)
            if m:
                return int(m.group(1)), time.time()
        raise RuntimeError(f'no game time in {said}')

    def ticks(self):
        """`tick query`: average and slowest of the last 100 ticks."""
        said = ''.join(self.ask('tick query'))
        avg, pct = run_bench.AVG.search(said), run_bench.PCT.search(said)
        return (float(avg.group(1)), float(pct.group(3))) if avg and pct else None

    def sent(self):
        """Bytes sent to the players so far."""
        out = subprocess.run(['ss', '-tinH', 'state', 'established', f'( sport = :{compare.PORT} )'], capture_output=True, text=True).stdout
        return sum(int(b) for b in re.findall(r'bytes_sent:(\d+)', out))

    def count(self, kind):
        m = re.search(r'Count: (\d+)', ''.join(self.ask(f'execute if entity @e[type={kind}]')))
        return int(m.group(1)) if m else 0

    def filled(self, box):
        """How many blocks of a box are not air."""
        x0, y0, z0, x1, y1, z1 = box
        m = re.findall(r'Count: (\d+)', ''.join(self.ask(*(f'execute if blocks {x0} {y} {z0} {x1} {y} {z1} {x0} {y} {z0} masked' for y in range(y0, y1 + 1)))))
        return sum(map(int, m))

    def measure(self, scene):
        out = {}
        wrong = self.build(scene)
        if wrong:
            out['wrong'] = wrong
        stop, ticker = threading.Event(), None
        if scene.every:
            pause, what = scene.every
            def go():
                n = 0
                while not stop.wait(pause):
                    for c in what(n):
                        self.srv.send(c)
                    n += 1
            ticker = threading.Thread(target=go, daemon=True)
            ticker.start()
        extra = self.players(*scene.bots, int(scene.wait + WARM_S + SAMPLE_S + 6)) if scene.bots else None
        time.sleep(scene.wait)
        try:
            self.ask('tick unfreeze')
            time.sleep(WARM_S)
            asks = (SAMPLE_S, SAMPLE_S * 2 - 1)
            if scene.soon_over:
                self.build(scene)
                time.sleep(5)  # `tick query` is about the last 100 ticks: none of them built this
                asks = (10, 20)
            pid = self.srv.pid
            g0, t0 = self.game_time()
            c0, s0, rss, asked = run_bench.proc_cpu(pid), self.sent(), [], []
            if scene.soon_over:
                self.ask('tick unfreeze')
            for i in range(SAMPLE_S * 2):
                time.sleep(max(0, t0 + (i + 1) / 2 - time.time()))
                rss.append(run_bench.proc_rss_mb(pid))
                if i + 1 in asks:
                    asked.append(self.ticks())
            g1, t1 = self.game_time()
            asked = [a for a in asked if a]
            out |= {
                'cpu_pct': round(100 * (run_bench.proc_cpu(pid) - c0) / (time.time() - t0), 1),
                'ram_mb': round(max(rss)),
                'tick_ms': round(statistics.mean(a for a, _ in asked), 2),
                'worst_ms': max(w for _, w in asked),
                # (Of the 20 there should be.)
                'tps': round(min(20, (g1 - g0) / (t1 - t0)), 2),
                'sent_mb_s': round((self.sent() - s0) / 1e6 / (t1 - t0), 2),
            }
            if scene.alive:
                out['alive'] = self.count(scene.alive[0])
            if scene.blocks:
                out['blocks'] = self.filled(scene.blocks)
        finally:
            stop.set()
        if ticker:
            ticker.join()
        if extra:
            extra.wait()
        return out

    def trace(self, scene, ticks=64):
        """Which of the scene's probes are true after each of the first ticks, as text."""
        self.build(scene)
        rows = []
        for _ in range(ticks):
            before, _t = self.game_time()
            self.ask('tick step 1')
            while self.game_time()[0] == before:
                pass
            said = [l for l in self.ask(*(f'execute if {p}' for p in scene.probes)) if 'Test ' in l]
            if len(said) != len(scene.probes):  # (Pumpkin does not say each time that a test failed.)
                said = [''.join(self.ask(f'execute if {p}')) for p in scene.probes]
            rows.append(''.join('1' if 'passed' in l else '0' for l in said))
        return rows

    def look_later(self, scene):
        self.build(scene)
        start = self.game_time()[0]
        self.ask('tick unfreeze')
        time.sleep(30)
        self.ask('tick freeze')
        places, may_be = scene.later
        said = self.ask(*(f'execute if {p}' for p in may_be))
        return {'ticks': self.game_time()[0] - start, 'so': sum('passed' in l for l in said), 'of': places}


# ---- run and check ----

def results(work, sub):
    d = os.path.join(work, sub)
    os.makedirs(d, exist_ok=True)
    return d

def each(field, scenes, seconds, use):
    """Call use(name, scene) for scenes on one server with watchers over them; one that fails is
    noted and the server started again."""
    out, up = {}, False
    try:
        for name in scenes:
            try:
                if not up:
                    field.start()
                    field.players(WATCHERS, 'hover:45', seconds)
                    time.sleep(12)
                    up = True
                out[name] = use(name, SCENES[name])
            except Exception as e:
                out[name] = {'error': str(e)[-300:]}
                if field.srv.p.poll() is None:
                    field.srv.p.kill()
                field.stop()
                up = False
                time.sleep(3)
            print(time.strftime('%H:%M:%S'), field.name, name, out[name] if isinstance(out[name], dict) else '', flush=True)
    finally:
        field.stop()
    return out

def run(work, servers, scenes, rounds, minutes):
    t0 = time.time()
    for r in range(rounds):
        order = servers[r % len(servers):] + servers[:r % len(servers)]
        for s in order:
            path = os.path.join(results(work, 'stress'), f'{r + 1}-{s}.json')
            old = {}
            if os.path.exists(path):
                with open(path) as f:
                    old = json.load(f)
            field = Field(work, s)
            # What was measured before may have been another build.
            if old.get('about') != field.about['about']:
                old = {'about': field.about['about']}
            todo = [n for n in scenes if n not in old]
            if not todo:
                continue
            if minutes and time.time() - t0 > minutes * 60:
                print('out of time, run again for the rest')
                sys.exit(3)
            new, _ = compare.undisturbed(lambda: each(field, todo, 60 * len(todo) + 60, lambda n, scene: field.measure(scene)))
            with open(path, 'w') as f:
                json.dump(old | new, f, indent=1)

def check(work, servers, scenes):
    def look(name, scene):
        out = {}
        if scene.probes:
            out['ticks'] = field.trace(scene)
        if scene.later:
            out['later'] = field.look_later(scene)
        return out
    scenes = [n for n in scenes if SCENES[n].probes or SCENES[n].later]
    for s in servers:
        field = Field(work, s)
        got = each(field, scenes, 120 * len(scenes), look)
        path = os.path.join(results(work, 'stress'), f'check-{s}.json')
        if os.path.exists(path):
            with open(path) as f:
                got = json.load(f) | got
        with open(path, 'w') as f:
            json.dump(got, f, indent=1)
    for n, r in same_ticks(work, servers).items():
        print(n, r)

def same_ticks(work, servers):
    """What `check` found: {scene: {server: {ticks just as in vanilla, of how many, later}}}."""
    seen, out = {}, {}
    for s in {'vanilla', *servers}:
        path = os.path.join(work, 'stress', f'check-{s}.json')
        if os.path.exists(path):
            with open(path) as f:
                seen[s] = json.load(f)
    for s, got in seen.items():
        for n, r in got.items():
            right = seen.get('vanilla', {}).get(n, {}).get('ticks')
            if n in SCENES and right and r.get('ticks'):
                out.setdefault(n, {}).setdefault(s, {})['same'] = [sum(a == b for a, b in zip(r['ticks'], right)), len(right)]
            if n in SCENES and r.get('later'):
                out.setdefault(n, {}).setdefault(s, {})['later'] = [r['later']['so'], r['later']['of']]
    return out


# ---- report ----

GROUPS = [
    ('Redstone and other machines', 'tick_ms', ['calm', 'contraption', 'dust', 'repeaters', 'pistons', 'bulbs', 'hoppers', 'storage', 'furnaces', 'streams', 'carts', 'crops']),
    ('Crowds of mobs', 'tick_ms', ['herd', 'crowd', 'siege', 'village']),
    ('Blasts, sand and floods', 'worst_ms', ['tnt_100', 'tnt_1000', 'sand', 'flood']),
    ('Building', 'cpu_pct', ['edits', 'builders']),
]
WHAT = {
    'tick_ms': 'Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.',
    'worst_ms': 'The slowest tick of all, which is the hitch players feel. The second table has the CPU over the first 12 seconds.',
    'cpu_pct': "CPU in percent of one core. (Flint carries out commands and clicks between its ticks and the others within them, so times per tick would not be fair here.)",
}

def collect(work, servers, rounds, where):
    with open(os.path.join(work, 'servers.json')) as f:
        about = json.load(f)
    doc = {'date': datetime.date.today().isoformat(), 'minecraft': compare.supported_version(), 'where': where, 'machine': compare.machine(), 'system': compare.system(), 'rounds': rounds,
           'servers': {s: about[s]['about'] for s in servers}, 'results': {}, 'failed': []}
    for s in servers:
        seen = {}
        for r in range(1, rounds + 1):
            path = os.path.join(work, 'stress', f'{r}-{s}.json')
            if not os.path.exists(path):
                continue
            with open(path) as f:
                for name, got in json.load(f).items():
                    if name == 'about':
                        continue
                    # (A server that cannot reach some web service of its maker says so whenever it likes.)
                    wrong = got.get('error') or [l for l in got.get('wrong', []) if 'UnknownHostException' not in l]
                    if wrong:
                        doc['failed'].append(f"{compare.NAMES[s]}, round {r}, {name}: {wrong}")
                    if 'error' not in got and name in SCENES:
                        for m, v in got.items():
                            if m != 'wrong':
                                seen.setdefault(name, {}).setdefault(m, []).append(v)
        # Each number: the median of the rounds, the lowest and the highest.
        doc['results'][s] = {n: {m: [round(statistics.median(v), 2), min(v), max(v)] for m, v in ms.items()} for n, ms in seen.items()}
    doc['check'] = same_ticks(work, servers)
    return doc

def not_done(doc, name, s):
    """Why a server's number is not for the same work as the others'."""
    if SCENES[name].soon_over and doc['results'][s][name].get('alive', [0])[0] > 0:
        return 'not finished'
    later = {k: r['later'][0] for k, r in doc['check'].get(name, {}).items() if 'later' in r}
    if later.get(s, 0) < later.get('vanilla', 0) / 2:
        return 'work not done'

def cell(metric, r, why):
    v = r[metric][0]
    text = f'{v:,.0f} %' if metric == 'cpu_pct' else f'{v:,.1f} ms' if v < 100 else f'{v:,.0f} ms'
    tps = r['tps'][0]
    return text + (f' ({why})' if why else f' ({tps:.1f} ticks a second)' if tps < 19 else '')

def row(doc, n, metric):
    """One scene: ({server: its numbers}, {server: why its number does not count}, who kept up and
    did the work, with the number of each)."""
    got = {s: doc['results'][s].get(n) for s in SERVERS if s in doc['results']}
    # (Whoever falls behind has not done the work: it cannot be the best.)
    why = {s: not_done(doc, n, s) for s, r in got.items() if r}
    return got, why, {s: r[metric][0] for s, r in got.items() if r and r['tps'][0] >= 19 and not why[s]}

def lost(doc):
    """The scenes in which another server was better than Flint, and who: ([(title, servers)], how
    many scenes there are)."""
    out, scenes = [], 0
    for _, metric, names in GROUPS:
        for n in names:
            got, _, kept_up = row(doc, n, metric)
            scenes += any(got.values())
            better = [s for s, v in kept_up.items() if s != 'flint' and v < kept_up.get('flint', float('inf'))]
            if better:
                out.append((SCENES[n].title, better))
    return out, scenes

def table(doc, names, metric):
    servers = [s for s in SERVERS if s in doc['results']]
    out = ['| | ' + ' | '.join(compare.NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for n in names:
        got, why, kept_up = row(doc, n, metric)
        if not any(got.values()):
            continue
        best = min(kept_up.values(), default=None)
        cells = ['failed' if not got[s] else f'**{cell(metric, got[s], why[s])}**' if kept_up.get(s) == best and best is not None else cell(metric, got[s], why[s]) for s in servers]
        out.append(f'| {SCENES[n].title} | ' + ' | '.join(cells) + ' |')
    return '\n'.join(out)

LATER = {'furnaces': 'furnaces that made 3 or 4 ingots in 30 seconds', 'crops': 'plants that have grown after 30 seconds'}

def work_done(doc):
    """What was left at the end of a scene, for those where it can be counted."""
    servers = [s for s in SERVERS if s in doc['results']]
    out = ['| | ' + ' | '.join(compare.NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for n, scene in SCENES.items():
        found = doc['check'].get(n, {})
        for key, label in (('same', 'ticks just as in vanilla'), ('later', LATER.get(n))):
            if any(key in r for r in found.values()):
                out.append(f'| {scene.title}: {label} | ' + ' | '.join('{} of {}'.format(*found[s][key]) if key in found.get(s, {}) else 'n/a' for s in servers) + ' |')
        for m, label in (('alive', {'tnt': 'TNT still to go off', 'falling_block': 'blocks still falling'}.get(scene.alive[0], 'still there') if scene.alive else ''), ('blocks', 'blocks there at the end')):
            v = {s: doc['results'][s].get(n, {}).get(m) for s in servers}
            if any(v.values()):
                out.append(f'| {scene.title}: {label} | ' + ' | '.join(f'{v[s][0]:,.0f}' if v[s] else 'n/a' for s in servers) + ' |')
    return '\n'.join(out)

def page(doc, where, others):
    """The page of one machine. `others`: the machines that have one too."""
    parts = []
    for title, metric, names in GROUPS:
        parts.append(f'## {title}\n\n{WHAT[metric]}\n\n{table(doc, names, metric)}')
        if metric == 'worst_ms':
            parts.append(table(doc, names, 'cpu_pct'))
    versions = '\n'.join(f'- **{compare.NAMES[s]}:** {a}' for s, a in doc['servers'].items())
    failed = ''.join(f'\n- {w}' for w in doc['failed'])
    failed = f'\n\nWhat went wrong:\n{failed}' if failed else ''
    folder = 'stress' + ('' if where == compare.HOME else '/' + where)
    elsewhere = ''.join(f'\nThe same on {compare.WHERE[o]}: [{name}]({name}).' for o in others for name in [compare.page_name(o, 'stress')])
    return f"""# Stress scenes{'' if where == compare.HOME else f': {compare.WHERE[where]}'}

Big machines, blasts, floods and crowds on Flint and other servers. This page is written
by [`tools/benchmarks/stress.py`](../tools/benchmarks/stress.py); the numbers behind it, with memory and data sent, are in
[`{folder}/`]({folder}). How the servers do with many players is on the [benchmark page]({compare.page_name(where)}).{elsewhere}

Measured on {doc['date']}, Minecraft {doc['minecraft']}, {doc['rounds']} {'round' if doc['rounds'] == 1 else 'rounds (the tables show the median)'}:

{versions}

A server keeps up with the game as long as a tick takes less than 50 ms. The best of each row that
kept up is bold.

{chr(10).join(p + chr(10) for p in parts)}
## Did they all do the same work?

Two kinds of proof: machines are run tick by tick and their blocks compared with vanilla's after
each of 64 ticks, and what is left at the end of a scene is counted. Blasts and mobs have chance
in them, so small differences there are normal.

{work_done(doc)}{failed}

## How it is measured

- Every scene is built by commands on a superflat world around the spawn point, while the game is
  frozen, and ten players in creative mode hover 45 blocks over it.
- Lasting scenes run for {WARM_S} seconds and are then measured for {SAMPLE_S}. A blast or a flood is done
  once to warm up, and measured from its first tick the second time.
- Times per tick come from each server's own `tick query`, CPU from the system.
- One server runs all scenes in a row, so Java has compiled most of what it needs. All servers use
  their default settings. Paper's leave out some of the work for mobs far from players and set
  off at most 100 TNT a tick, which spreads a big blast out.
- "Work not done": the check above found less than half of what vanilla got done.
- **Not here:** Folia and Canvas have no `tick` command to freeze and step the game with, and Minestom
  has no redstone, mobs or blasts of its own.
- **Same machine:** {doc['machine']}{', ' + doc['system'] if 'system' in doc else ''}, {compare.WHERE[where]}.
  Players and server share it.

To run it yourself: `tools/benchmarks/compare.py setup`, then `tools/benchmarks/stress.py check`, `run` and `report`.
"""

def write_pages():
    docs = {w: found[0] for w in compare.WHERE if (found := compare.results_of(w, 'stress'))}
    for w, doc in docs.items():
        with open(os.path.join(REPO, 'docs', compare.page_name(w, 'stress')), 'w') as f:
            f.write(page(doc, w, [o for o in docs if o != w]))

def report(work, servers, rounds, where):
    doc = collect(work, servers, rounds, where)
    with open(os.path.join(compare.folder_of(where, 'stress'), doc['date'] + '.json'), 'w') as f:
        json.dump(doc, f, indent=1)
        f.write('\n')
    write_pages()
    better, scenes = lost(doc)
    print(f'Flint is the best in {scenes - len(better)} of {scenes} scenes.' + ''.join(f"\n- {title}: {', '.join(who)}" for title, who in better))


def main():
    a = sys.argv[1:]
    if not a or a[0] not in ('run', 'check', 'report', 'page', 'list') or len(a) % 2 == 0:
        sys.exit(__doc__)
    opts = {'--work': os.path.expanduser('~/flint-bench'), '--servers': ','.join(SERVERS), '--scenes': ','.join(SCENES), '--rounds': '3', '--minutes': '0', '--machine': compare.HOME}
    for k, v in zip(a[1::2], a[2::2]):
        if k not in opts:
            sys.exit(__doc__)
        opts[k] = v
    work, servers, scenes = os.path.abspath(opts['--work']), opts['--servers'].split(','), opts['--scenes'].split(',')
    if opts['--machine'] not in compare.WHERE:
        sys.exit(f"--machine is one of {', '.join(compare.WHERE)} (WHERE in compare.py has them)")
    if a[0] in ('run', 'check'):
        compare.use_port(work, '')
        with open(os.path.join(work, 'servers.json')) as f:
            known = json.load(f)
        servers = [s for s in servers if s in known]
    if a[0] == 'run':
        if not shutil.which('ss'):
            sys.exit('needs `ss` (Ubuntu: apt-get install iproute2)')
        run(work, servers, scenes, int(opts['--rounds']), float(opts['--minutes']))
    elif a[0] == 'check':
        check(work, servers, scenes)
    elif a[0] == 'report':
        report(work, servers, int(opts['--rounds']), opts['--machine'])
    elif a[0] == 'page':
        write_pages()
    else:
        for n, s in SCENES.items():
            print(f'{n:12} {s.title}')

if __name__ == '__main__':
    main()
