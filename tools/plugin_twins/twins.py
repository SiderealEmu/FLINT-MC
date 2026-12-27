#!/usr/bin/env python3
"""Do plugins hear the same of a Java player and of a Bedrock player? Both do the same things (`acts.py`), one after the
other, each on a new flat world of a server of its own, and a plugin that hears every event there is (`ear.js`, made from
plugin-sdk/wit/flint.wit) writes down what it is told. What differs is printed, act by act.

  python3 tools/plugin_twins/twins.py target/release/flint --hands tools/bedrock_diff/bedrock_diff --reports REPORTS [names of acts]

REPORTS: the folder with registries.json of vanilla's data generator. `expected.txt` says what may differ, and why."""
import argparse, collections, glob, json, os, re, shutil, struct, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from javabot import pos_long, st, vi
from acts import ACTS

ME = 'Twin'
# Events that are not about what a player does, come all the time, or are asked for by name.
DEAF = {'on-login', 'on-timer', 'on-word', 'on-ask', 'on-complete', 'on-move', 'on-chunk-load', 'on-chunk-unload', 'on-chunks-ready', 'on-sounds',
        'on-console-command', 'on-weather-change', 'on-game-rule', 'on-ready', 'on-target', 'on-statistics'}
EAR = '''const hear = name => (...args) => { server.log('info', '#E ' + name + ' ' + JSON.stringify(args, (_, v) => typeof v === 'bigint' ? String(v) : v)) }
export default plugin({
  ...Object.fromEntries(%s.map(name => [name, hear(name)])),
  commands: { ear: { opLevel: 4, run({ args }) { server.log('info', '#A ' + args.join(' ')) } } },
})
'''


class Server:
    def __init__(self, a, where, events):
        self.dir = where
        for old in ('world', 'plugins'):
            shutil.rmtree(f'{where}/{old}', ignore_errors=True)
        os.makedirs(where + '/plugins')
        with open(where + '/plugins/ear.js', 'w') as f:
            f.write(EAR % json.dumps([re.sub('-(.)', lambda m: m[1].upper(), e) for e in events]))
        with open(where + '/flint.toml', 'w') as f:
            f.write(f'online_mode = false\nfit_to_machine = false\nlevel_type = "flat"\nspawn_protection = 0\n[java]\nbind = "127.0.0.1:{a.java}"\n'
                    f'[bedrock]\nbind = "127.0.0.1:{a.bedrock}"\nlan_visibility = false\n')
        self.log = where + '/flint.log'
        self.run = subprocess.Popen([os.path.abspath(a.flint), 'flint.toml'], cwd=where, stdin=subprocess.PIPE, stdout=open(self.log, 'w'), stderr=subprocess.STDOUT, text=True)
        self.wait('Flint ready')
        for line in ('gamerule spawn_mobs false', 'gamerule advance_time false', 'gamerule advance_weather false', 'gamerule random_tick_speed 0', 'time set noon',
                     'gamerule respawn_radius 0', 'setworldspawn 8 -60 8', 'gamerule show_death_messages false', 'gamerule natural_health_regeneration false'):
            self.say(line)

    def text(self):
        return open(self.log, errors='replace').read()

    def wait(self, what, secs=30):
        end = time.time() + secs
        while not re.search(what, self.text()):
            if time.time() > end or self.run.poll() is not None:
                sys.exit(f'{what} does not come:\n' + self.text()[-3000:])
            time.sleep(0.05)

    def say(self, line):
        self.run.stdin.write(line + '\n')
        self.run.stdin.flush()

    def end(self):
        self.say('stop')
        self.run.wait(30)


class Java:
    """The Java half: a client of tools/javabot.py that walks and falls on flat ground."""
    SLOTS = {'chest': {'chest': 0, 'bag': 27 - 9, 'hotbar': 54}, 'own': {'made': 0, 'grid': 1, 'helmet': 5, 'bag': 0, 'hotbar': 36, 'offhand': 45},
             'furnace': {'smelts': 0, 'fuel': 0, 'smelted': 0, 'bag': 3 - 9, 'hotbar': 30}, 'anvil': {'anvil': 0, 'anvil more': 1, 'made': 2, 'bag': 3 - 9, 'hotbar': 30},
             'table': {'made': 0, 'grid': 1, 'bag': 10 - 9, 'hotbar': 37}}

    def __init__(self, a, server):
        registries = json.load(open(f'{a.reports}/registries.json'))
        ids = lambda name: {k.split(':')[1]: v['protocol_id'] for k, v in registries[f'minecraft:{name}']['entries'].items()}
        self.kinds = ids('entity_type')
        shutil.rmtree(server.dir + '/seen', ignore_errors=True)
        javabot.setup('127.0.0.1', a.java, server.dir + '/seen', ids('item'))
        self.c = javabot.join(ME)
        self.keys, self.fall, self.sprints, self.screen, self.due = {}, 0.0, False, 'own', time.time()

    def order(self, do, **o):
        c, ticks = self.c, o.get('ticks', 1)
        at = pos_long(*o['at']) if 'at' in o else b''
        def seq(): c.dig_seq += 1; return vi(c.dig_seq)
        def swing(): c.send(46)
        def use(hand=0): c.send(67, vi(hand) + seq() + struct.pack('>ff', *c.rot))
        def click(hand=0): c.send(66, vi(hand) + at + vi(o.get('face', 1)) + struct.pack('>fff', *o.get('spot', (0.5, 1, 0.5))) + b'\0\0' + seq())
        def action(n, at=pos_long(0, 0, 0), face=0): c.send(41, vi(n) + at + bytes([face]) + (seq() if n < 4 else vi(0)))
        def one():
            found = [e[1] for e in c.events if e[0] == 'add_entity' and e[2] == self.kinds[o['who']]]
            if not found: raise RuntimeError(f'no {o["who"]} to be seen')
            return vi(found[-1])
        if do == 'look':
            c.look(o['yaw'], o['pitch'])
        elif do == 'keys':
            if bool(o.get('sprint')) != self.sprints:
                self.sprints = not self.sprints
                c.send(42, vi(c.id) + vi(1 if self.sprints else 2))
            bits = [('forward', 1), ('jump', 16), ('sneak', 32), ('sprint', 64)]
            c.send(43, bytes([sum(b for k, b in bits if o.get(k))]))
            self.keys = o
        elif do == 'dig':
            action(0, at, o.get('face', 1)); swing(); self.tick(1)
            for _ in range(ticks): swing(); self.tick(1)
            if ticks: action(3, at, o.get('face', 1)); swing(); self.tick(1)
            return
        elif do == 'hit':
            action(0, at, o.get('face', 1)); swing(); self.tick(1); action(2, at, o.get('face', 1))
        elif do == 'click':
            # As Minecraft.startUseItem: what the block does not take goes on to the item, and then to the other hand.
            click()
            if o.get('passes'):
                if o.get('item'): use()
                click(1)
        elif do in ('use', 'hold'):
            use()
        elif do in ('raise shield', 'lower shield'):
            use() if do == 'raise shield' else action(6)
        elif do == 'release':
            action(6)
        elif do == 'eat':
            use(); self.tick(34)
        elif do == 'attack':
            c.send(1, one()); swing()
        elif do == 'interact':
            c.send(26, one() + vi(0) + b'\0' + (b'\1' if self.keys.get('sneak') else b'\0'))
            if o.get('passes') and o.get('item'): use()
        elif do == 'miss':
            swing()
        elif do == 'select':
            c.send(54, struct.pack('>h', o['slot']))
        elif do == 'drop':
            action(4 if o['count'] > 1 else 5)
        elif do == 'chat':
            c.send(9, st(o['text']) + struct.pack('>qq', int(time.time() * 1000), 0) + b'\x00' + vi(0) + bytes(3) + b'\x00')
        elif do == 'command':
            c.send(7, st(o['text']))
        elif do == 'respawn':
            c.send(12, vi(0))
        elif do == 'leave':
            c.send(43, bytes([32])); self.tick(2); c.send(43, bytes([0]))
        elif do == 'get up':
            c.send(42, vi(c.id) + vi(0))
        elif do == 'pick':
            c.send(36, at + (b'\1' if o.get('jump') else b'\0'))
        elif do == 'pick entity':
            c.send(37, one() + b'\0')
        elif do == 'glide':
            c.send(42, vi(c.id) + vi(6))
        elif do == 'fly':
            c.send(40, b'\2'); self.fall = None
        elif do == 'stop flying':
            c.send(40, b'\0'); self.fall = 0.0
        elif do == 'sign':
            c.send(62, at + b''.join(st(l) for l in (o['text'].split('\n') + [''] * 4)[:4]) + b'\1')
        elif do == 'book':
            c.send(24, vi(0) + vi(1) + st(o['text']) + b'\0'); self.page = o['text']
        elif do == 'sign book':
            c.send(24, vi(0) + vi(1) + st(self.page) + b'\1' + st(o['text']))
        elif do == 'inventory':
            self.screen = 'own'
        elif do == 'screen':
            self.screen = o['text']
        elif do == 'move':
            box, slot = (o['from'], o.get('slot', 0)) if o['to'] == 'cursor' else (o['to'], o.get('into', 0))
            c.click(self.SLOTS[self.screen][box] + (0 if box in ('made', 'helmet') else slot - (28 if box == 'grid' and self.screen == 'own' else 32 if box == 'grid' else 0)), o.get('button', 0))
        elif do == 'close':
            c.close(); self.screen = 'own'
        elif do != 'wait':
            raise RuntimeError(f'what is {do}?')
        self.tick(ticks)

    def tick(self, n):
        for _ in range(n):
            c = self.c
            if c.pos and self.fall is not None:
                x, y, z = c.pos
                floor = -60.0
                on = y <= floor + 1e-6
                if on and self.keys.get('jump'): self.fall, on = 0.42, False
                elif on: self.fall = 0.0
                if self.keys.get('forward'): z += 0.28 if self.sprints else 0.065 if self.keys.get('sneak') else 0.215
                if not on:
                    y += self.fall
                    self.fall = (self.fall - 0.08) * 0.98
                    if y < floor: y, self.fall = floor, 0.0
                if [x, y, z] != c.pos:
                    c.pos = [x, y, z]
                    c.send(30, struct.pack('>dddB', x, y, z, 1 if y <= floor else 0))
            c.send(13)
            self.due = max(self.due + 0.05, time.time() - 0.1)
            c.pump(max(0.001, self.due - time.time()))

    def arrive(self, pos):
        self.fall, self.keys, self.sprints, self.screen = 0.0, {}, False, 'own'
        self.tick(4)

    def end(self):
        self.c.sock.close()


class Bedrock:
    """The Bedrock half: `bedrock_diff hands -deeds`."""
    def __init__(self, a, server):
        self.run = subprocess.Popen([a.hands, 'hands', '-deeds', '-url', f'http://127.0.0.1:{a.bedrock}', '-name', ME], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        if (said := self.run.stdout.readline().strip()) != 'here':
            sys.exit(said + '\n' + server.text()[-3000:])

    def order(self, do, **o):
        for java in ('passes', 'item', 'button'): o.pop(java, None)
        if do == 'screen': return
        if do == 'keys': o = {k: float(v) if k == 'forward' else v for k, v in o.items()}
        self.run.stdin.write(json.dumps({'do': do, 'face': 1, 'spot': [0.5, 1, 0.5], **o}) + '\n')
        self.run.stdin.flush()
        said = self.run.stdout.readline().strip()
        if said != 'done': raise RuntimeError(said or 'gone')

    def arrive(self, pos):
        self.order('keys'); self.order('wait', ticks=4)

    def end(self):
        self.run.stdin.close(); self.run.wait(10)


def play(kind, a, acts, events):
    """Has a player do the acts on a server of its own, and says what went wrong in which."""
    server = Server(a, f'{a.dir}/{kind.__name__.lower()}', events)
    problems = {}
    try:
        player = kind(a, server)
        server.say(f'op {ME}')
        time.sleep(0.5)
        for name, before, steps in acts:
            for line in (f'gamemode survival {ME}', f'execute as {ME} at @s run tp @s 8.5 -60 8.5 0 0', 'tp @e[type=!player] 8 -30 60', 'kill @e[type=!player]', f'clear {ME}', f'effect clear {ME}', f'xp set {ME} 0 levels',
                         f'xp set {ME} 0 points', f'xp set {ME} 0 levels', 'fill 0 -60 0 20 -45 20 air', 'fill 0 -61 0 20 -61 20 grass_block', 'fill 0 -63 0 20 -62 20 dirt', 'kill @e[type=!player]', f'effect give {ME} instant_health 1 5 true',
                         f'effect give {ME} saturation 1 5 true', 'time set noon'):
                server.say(line)
            player.order('select', slot=0)
            player.arrive(None)
            for line in before: server.say(line)
            player.order('wait', ticks=8)
            server.say(f'ear begin {name}')
            player.order('wait', ticks=2)
            try:
                for do, o in steps:
                    player.order(do, **o)
            except (RuntimeError, OSError) as e:
                problems[name] = str(e)
            player.order('wait', ticks=10)
            server.say(f'ear end {name}')
            player.order('wait', ticks=2)
        player.end()
        time.sleep(0.5)
    finally:
        server.end() if server.run.poll() is None else None
    return problems


def heard_by(kind, folder):
    """What the ear heard in each act: {act: [line, ...]}."""
    heard, now = {}, None
    log = f'{folder}/{kind.__name__.lower()}/flint.log'
    for line in open(log, errors='replace') if os.path.exists(log) else ():
        if m := re.search(r'#A (begin|end) (.*?)(\x1b.*)?$', line):
            now = m[2] if m[1] == 'begin' else None
            if now: heard[now] = []
        elif now and (m := re.search(r'#E (\w+) (.*?)(\x1b\[0m)?$', line)):
            heard[now].append(m[1] + ' ' + plain(json.loads(m[2])))
        elif now and ' ERROR]' in line:
            heard[now].append(line)
    return heard


def plain(v):
    """An event's words without what is another each time: numbers of entities, UUIDs, places to the last digit."""
    def walk(v):
        if isinstance(v, dict):
            if v.get('name') == ME and 'uuid' in v: return 'ME'
            if 'kind' in v and 'uuid' in v: return v['kind'].replace('minecraft:', '') + (f'({v["name"]})' if v.get('name') else '')
            return {k: round(x, -2) if k == 'duration' else walk(x) for k, x in v.items() if x not in (None, []) and k not in ('uuid', 'yaw', 'pitch')}
        if isinstance(v, list): return [walk(x) for x in v]
        if isinstance(v, float): return round(v, 1)
        return v
    return json.dumps(walk(v), ensure_ascii=False).replace('"', '').replace('minecraft:', '')


def expected():
    """What of expected.txt says why only one of them tells an event: {act: ({Java's}, {Bedrock's})}."""
    known = {}
    for line in open(os.path.join(HERE, 'expected.txt')):
        if (line := line.strip()) and line[0] != '#':
            act, told = line.split(':')
            told = [x.split() for x in told.split(',')]
            known[act] = tuple({name for who, name in told if who == side} for side in ('Java', 'Bedrock'))
    return known


def compare(j, b, problems, all_of_it, known):
    """Whether these are different, and what to say of it."""
    more, less = collections.Counter(j) - collections.Counter(b), collections.Counter(b) - collections.Counter(j)
    more, less = ({l: n for l, n in told.items() if l.split()[0] not in may} for told, may in zip((more, less), known))
    said = [f'  {who} had a problem: {what}' for who, what in problems.items()]
    said += [f'  Java only     {n}x {l[:300]}' for l, n in more.items()] + [f'  Bedrock only  {n}x {l[:300]}' for l, n in less.items()]
    if not said and not any(known) and j != b: said = ['  another order:', *(f'    Java    {l[:200]}' for l in j), *(f'    Bedrock {l[:200]}' for l in b)]
    return bool(said), said + [f'  both          {l[:300]}' for l in j if all_of_it and l not in more]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('flint')
    p.add_argument('acts', nargs='*')
    p.add_argument('--hands', default=os.path.join(HERE, '../bedrock_diff/bedrock_diff'))
    p.add_argument('--reports', required=True)
    p.add_argument('--dir', default='/tmp/flint_plugin_twins')
    p.add_argument('--java', type=int, default=25591)
    p.add_argument('--bedrock', type=int, default=19191)
    p.add_argument('--parts', type=int, default=3, help='how many pairs of servers share the acts')
    p.add_argument('--rounds', type=int, default=3, help='how often what differs is done again')
    p.add_argument('--look', action='store_true', help='play nothing, look at what was heard last')
    p.add_argument('-v', action='store_true', help='print all that was heard')
    a = p.parse_args()
    wit = open(os.path.join(HERE, '../../plugin-sdk/wit/flint.wit')).read()
    wit = wit[wit.index('interface events {'):]
    events = [e for e in re.findall(r'^ {4,8}(on-[a-z0-9-]+): func\(', wit[:wit.index('\n}') if '\n}' in wit else None], re.M) if e not in DEAF]
    acts = [x for x in ACTS if not a.acts or any(w in x[0] for w in a.acts)]
    known = expected()
    if unknown := known.keys() - {x[0] for x in ACTS}: sys.exit(f'expected.txt has acts that are not there: {unknown}')
    left, told = acts, {}
    # (Dice fall, and things fly: what is heard alike once counts as alike.)
    for _ in range(1 if a.look else a.rounds):
        parts = [left[i::a.parts] for i in range(min(a.parts, len(left)))]
        got = {}
        def one(kind, i):
            here = argparse.Namespace(**{**vars(a), 'dir': f'{a.dir}/{i}', 'java': a.java + 2 * i + (kind is Bedrock), 'bedrock': a.bedrock + 8 * i + 4 * (kind is Bedrock)})
            got[kind, i] = play(kind, here, parts[i], events)
        threads = [threading.Thread(target=one, args=(kind, i)) for kind in (Java, Bedrock) for i in range(len(parts))]
        if not a.look:
            for log in glob.glob(f'{a.dir}/*/*/flint.log'): os.remove(log)
            for t in threads: t.start()
            for t in threads: t.join()
            if len(got) < len(threads): sys.exit('one of them did not come to the end')
        java, bedrock = ({k: v for i in range(a.parts) for k, v in heard_by(kind, f'{a.dir}/{i}').items()} for kind in (Java, Bedrock))
        for name in [x[0] for x in left if not a.look or x[0] in java]:
            problems = {kind.__name__: p[name] for (kind, _), p in got.items() if name in p}
            told[name] = compare(java.get(name, ['never came']), bedrock.get(name, ['never came']), problems, a.v, known.get(name, (set(), set())))
        left = [x for x in left if told.get(x[0], [False])[0]]
        if not left: break
    for name, (differs, lines) in told.items():
        if lines: print(f'{"DIFFERS" if differs else "same"} {name}', *lines, sep='\n')
    differ = sum(d for d, _ in told.values())
    print(f'{len(acts) - differ} of {len(acts)} acts are heard alike')
    sys.exit(differ > 0)


if __name__ == '__main__':
    main()
