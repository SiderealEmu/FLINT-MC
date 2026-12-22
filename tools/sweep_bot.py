# Every item and every block, tried the same way on a real vanilla server and on Flint, to find
# what is missing: a few robot players place or use each item, and click, unsupport, power, wet,
# hit and break each block, use tools on it, and record what the server says happened (blocks, block data, sounds,
# level events, things spawned, what is left in the hand). The two records are then compared.
#
#   python3 tools/sweep_bot.py ops > <server folder>/ops.json              (both servers)
#   python3 tools/sweep_bot.py run HOST PORT out.json [modes] [name,name]  (once per server)
#   python3 tools/sweep_bot.py diff vanilla.json flint.json
#
# `@file` as the modes runs the cases in a file, one a line, such as `place stone`; the first word
# of every case that differs is what `diff` prints, so its output cut down to those lines will do.
#
# Both servers: offline, flat world, spawn protection off. Needs vanilla's reports, see
# interactbot.py. Things decided by chance differ from run to run: `run` a second time on the
# vanilla server and give that file to diff as a third argument, to leave them out.
import sys, os, json, time, struct, socket, threading, re
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import interactbot, javabot
from interactbot import Bot, STATE, ITEM, ITEM_NAME, BLOCK_ENTITY, ENTITY, SOUND, rvi, st, vi, unpos, pos_long, nbt, plain

BOTS = 16
ENTITY_NAME = {v: k for k, v in ENTITY.items()}
BLOCKS = sorted({n for n, _ in STATE.values()} - {'air', 'cave_air', 'void_air'})
ITEMS = sorted(set(ITEM) - {'air'})
BLOCK_ITEMS = sorted(set(ITEMS) & set(BLOCKS))
Y = 120     # high above the flat ground, so nothing else is near
SCREEN = {v['protocol_id']: k.split(':')[1] for k, v in interactbot._reg['minecraft:menu']['entries'].items()}

# What is done, and how long it is watched for (seconds).
ITEM_MODES = {'place': 0.35, 'grass': 0.35, 'water': 0.35, 'side': 0.35, 'air': 0.35}
BLOCK_MODES = {'click': 0.35, 'unsupport': 0.5, 'power': 0.5, 'wet': 0.6, 'arrow': 0.7, 'drop': 0.7, 'break': 0.4}
# Placed where something is already there: under a block, high on a wall, beside redstone, in
# water, beside the same block, on the same block.
PUT_MODES = {'under': 0.35, 'upper': 0.35, 'powered': 0.4, 'soak': 0.4, 'pair': 0.35, 'stack': 0.35}
BLOCK_MODES.update({'unpower': 0.5, 'cap': 0.4})
# Every block clicked with a tool.
TOOL_MODES = {'axe': 'diamond_axe', 'shovel': 'diamond_shovel', 'hoe': 'diamond_hoe', 'shears': 'shears', 'bone_meal': 'bone_meal',
              'lighter': 'flint_and_steel', 'honeycomb': 'honeycomb', 'bucket': 'bucket', 'water_bucket': 'water_bucket', 'bottle': 'glass_bottle'}
MODES = {**ITEM_MODES, **BLOCK_MODES, **PUT_MODES, **{m: 0.35 for m in TOOL_MODES}}

class Sweeper(Bot):
    def __init__(self, i):
        self.i = i; self.x = 64 * i + 8; self.z = 8
        self.world = {}; self.log = []; self.lines = []; self.eids = {}; self.marks = 0
        super().__init__(f'Sweep{i}', '/tmp/cap')

    def pump(self, secs, until=None):
        end = time.time() + secs
        while time.time() < end:
            if until and until(): return True
            self.sock.settimeout(max(0.001, min(0.05, end - time.time())))
            try:
                d = self.sock.recv(1 << 18)
                if not d: raise EOFError
                self.buf += d
            except socket.timeout:
                continue
            for pid, data in self.frames():
                self.on_packet(pid, data)
        return False

    def rel(self, p): return (p[0] - self.x, p[1] - Y, p[2] - self.z)
    def near(self, r, d=8): return all(abs(v) <= d for v in r)

    def on_packet(self, pid, data):
        if pid in (47, 50) and self.state == 'play': return
        n = len(self.events)
        super().on_packet(pid, data)
        if self.state != 'play': return
        for e in self.events[n:]:
            if e[0] == 'block_update':
                r = self.rel(e[1])
                if self.near(r): self.world[r] = e[2]
            elif e[0] == 'level_event':
                r = self.rel(e[2])
                if self.near(r):
                    d = e[3]
                    if e[1] == 2001: d = name(d)
                    self.log.append(f'event {e[1]} {r} {d}')
            elif e[0] == 'block_event':
                r = self.rel(e[1])
                if self.near(r): self.log.append(f'block event {r} {e[2]} {e[3]}')
            elif e[0] == 'open_screen': self.log.append('screen ' + SCREEN.get(e[2], str(e[2])))
            elif e[0] == 'bar': self.log.append('bar ' + e[1])
            elif e[0] == 'open_book': self.log.append('book')
            elif e[0] == 'sign_editor': self.log.append('sign editor')
        del self.events[:]
        if pid == 120:
            if self.sounds:
                s, src, at, vol, _ = self.sounds.pop()
                if self.near(self.rel(at)): self.log.append(f'sound {s.split(":")[-1]} src{src} vol{vol}')
        elif pid == 119:
            h, j = rvi(data, 0)
            if h:
                src, j = rvi(data, j); eid, j = rvi(data, j)
                self.log.append(f'sound on entity {SOUND.get(h - 1)}')
            else:
                # Written out by name: a sound the registry does not have.
                n, j = rvi(data, j); self.log.append(f'sound on entity {data[j:j + n].decode()}')
        elif pid == 1:
            eid, j = rvi(data, 0); ty, j = rvi(data, j + 16)
            r = self.rel(struct.unpack('>ddd', data[j:j+24]))
            if self.near(r): self.log.append('entity ' + ENTITY_NAME.get(ty, str(ty)))
        elif pid == 23: self.log.append('cooldown')
        elif pid == 125:
            t = plain(nbt(data)[0])
            if t.startswith('mark'): self.marks = int(t[4:])
            elif not t.startswith(('chat.type.admin', 'multiplayer.player')): self.lines.append(t)

    def cmds(self, *cs):
        """Runs the commands and waits until the server has answered the last."""
        n = self.sent = getattr(self, 'sent', 0) + 1
        for c in cs: self.send(7, st(c))
        self.send(7, st(f'tellraw @s "mark{n}"'))
        if not self.pump(10, lambda: self.marks >= n): print(self.name, 'no answer to', cs)

    def at(self, x, y, z): return f'{self.x + x} {Y + y} {self.z + z}'

    def start(self):
        for _ in range(200):
            self.pump(0.05)
            if self.pos and self.id: break
        self.cmds(f'tp @s {self.x + 0.5} {Y} {self.z + 3.5} 180 45', 'gamemode creative')
        self.pump(3)
        self.cmds('effect give @s resistance infinite 255 true', 'effect give @s fire_resistance infinite 0 true',
                  'effect give @s water_breathing infinite 0 true', 'attribute @s block_break_speed base set 1024',
                  'attribute @s knockback_resistance base set 1', 'attribute @s explosion_knockback_resistance base set 1')

    def case(self, mode, what):
        x, z = self.x, self.z
        floor = 'grass_block' if mode == 'grass' else 'stone'
        self.cmds('gamemode survival', f'tp @s {x + 0.5} {Y} {z + 2.5} 180 60', 'clear @s',
                  # Out of the way first: a mob goes on lying there for a second after it dies.
                  f'execute as @e[type=!player,x={x},y={Y},z={z},distance=..24] at @s run tp @s ~ ~-100 ~',
                  f'kill @e[type=!player,x={x},y={Y - 100},z={z},distance=..48]',
                  f'fill {self.at(-7, -4, -7)} {self.at(7, 7, 7)} air strict',
                  f'fill {self.at(-3, -1, -3)} {self.at(3, -1, 3)} {floor} strict',
                  f'kill @e[type=item,x={x},y={Y},z={z},distance=..24]', 'effect clear @s hunger')
        if mode in ITEM_MODES:
            if mode == 'water': self.cmds(f'setblock {self.at(0, -1, 0)} water strict')
            if mode == 'side': self.cmds(f'setblock {self.at(0, 0, 0)} stone strict')
            self.cmds(f'item replace entity @s weapon.mainhand with {what} 2')
        elif mode in PUT_MODES:
            if mode == 'under': self.cmds(f'setblock {self.at(0, 1, 0)} stone strict')
            if mode == 'upper': self.cmds(f'setblock {self.at(0, 0, 0)} stone strict')
            if mode == 'powered': self.cmds(f'setblock {self.at(1, 0, 0)} redstone_block strict')
            if mode == 'soak': self.cmds(f'fill {self.at(-1, 0, -1)} {self.at(1, 0, 1)} glass strict', f'setblock {self.at(0, 0, 0)} water strict')
            if mode == 'pair': self.cmds(f'setblock {self.at(1, 0, 0)} {what} strict')
            if mode == 'stack': self.cmds(f'setblock {self.at(0, 0, 0)} {what} strict')
            self.cmds(f'item replace entity @s weapon.mainhand with {what} 2')
        else:
            if mode == 'unpower': self.cmds(f'setblock {self.at(1, 0, 0)} redstone_block strict')
            self.cmds(f'setblock {self.at(0, 0, 0)} {what} strict')
            if mode in TOOL_MODES: self.cmds(f'item replace entity @s weapon.mainhand with {TOOL_MODES[mode]}')
            if mode == 'break': self.cmds('item replace entity @s weapon.mainhand with netherite_pickaxe')
        if self.window: self.close()
        self.pump(0.06)
        before = {r: s for r, s in self.world.items()}
        self.log.clear(); self.lines.clear()
        t = (x, Y - 1, z)
        if mode in ('place', 'grass', 'powered', 'soak', 'pair'): self.click(t, 1, (0.5, 1.0, 0.5))
        elif mode == 'under': self.click((x, Y + 1, z), 0, (0.5, 0.0, 0.5))
        elif mode == 'upper': self.click((x, Y, z), 3, (0.5, 0.9, 1.0))
        elif mode == 'stack': self.click((x, Y, z), 1, (0.5, 0.5, 0.5))
        elif mode in TOOL_MODES: self.click((x, Y, z), 3, (0.5, 0.5, 1.0))
        elif mode == 'unpower': self.send(7, st(f'setblock {self.at(1, 0, 0)} air'))
        elif mode == 'cap': self.send(7, st(f'setblock {self.at(0, 1, 0)} snow_block'))
        elif mode == 'side': self.click((x, Y, z), 3, (0.5, 0.5, 1.0))
        elif mode == 'water': self.look_at(x + 0.5, Y - 0.2, z + 0.5); self.use_item(*self.rot)
        elif mode == 'air': self.look(180.0, -60.0); self.use_item(180.0, -60.0)
        elif mode == 'click': self.click((x, Y, z), 3, (0.5, 0.5, 1.0))
        elif mode == 'unsupport': self.send(7, st(f'setblock {self.at(0, -1, 0)} air'))
        elif mode == 'power': self.send(7, st(f'setblock {self.at(1, 0, 0)} redstone_block'))
        elif mode == 'wet': self.send(7, st(f'setblock {self.at(1, 0, 0)} water'))
        elif mode == 'arrow': self.send(7, st(f'summon arrow {x + 0.5} {Y + 2.5} {z + 0.5} {{Motion:[0d,-1d,0d]}}'))
        elif mode == 'drop': self.send(7, st(f'summon pig {x + 0.5} {Y + 1.6} {z + 0.5} {{Silent:1b}}'))
        elif mode == 'break': self.dig_seq += 1; self.send(41, vi(0) + pos_long(x, Y, z) + bytes([1]) + vi(self.dig_seq))
        self.pump(MODES[mode])
        log = list(self.log)
        changed = {str(r): name(s) for r, s in sorted(self.world.items()) if before.get(r, 0) != s}
        self.lines.clear()
        ask = [f'execute as @e[type=item,x={x},y={Y},z={z},distance=..12] run data get entity @s Item']
        if mode in ITEM_MODES or mode in PUT_MODES or mode in TOOL_MODES: ask += ['data get entity @s SelectedItem']
        for r in changed: ask.append('data get block %s' % self.at(*eval(r)))
        self.cmds(*ask)
        if self.window: self.close()
        out = {'blocks': changed}
        for l in log:
            k, _, v = l.partition(' '); out.setdefault(k, []).append(v)
        for k in out:
            if k != 'blocks': out[k] = sorted(set(out[k]) if k == 'block' else out[k])
        lines = sorted(tidy(l) for l in self.lines if 'not a block entity' not in l and 'block.invalid' not in l and 'entity.invalid' not in l and 'nothing.found' not in l and 'get.unknown' not in l)
        if lines: out['data'] = lines
        return out

def tidy(l):
    m = re.match(r'commands\.data\.(block|entity)\.query (.*?) ([{\["].*)$', l)
    if not m: return l
    try: v = interactbot.snbt(m[3])
    except Exception: return m[1] + ' ' + m[3]
    who = '' if m[1] == 'block' else re.sub(r'Sweep\d+', 'player', m[2]) + ' '
    if isinstance(v, dict):
        for k in ('x', 'z', 'UUID'): v.pop(k, None)
    return who + json.dumps(v, sort_keys=True)

def name(state):
    n, p = STATE.get(state, (str(state), {}))
    return n + ('[' + ','.join(f'{k}={v}' for k, v in sorted(p.items())) + ']' if p else '')

def ops():
    print(json.dumps([{'uuid': interactbot.offline_uuid(f'Sweep{i}'), 'name': f'Sweep{i}', 'level': 4, 'bypassesPlayerLimit': False} for i in range(BOTS)]))

def run(host, port, out, modes='', names=''):
    javabot.setup(host, int(port), '/tmp/cap', ITEM)
    modes = modes.split(',') if modes else list(MODES)
    only = set(names.split(',')) if names else None
    todo = [(m, w) for m in modes if m in MODES for w in (ITEMS if m in ITEM_MODES else BLOCK_ITEMS if m in PUT_MODES else BLOCKS) if not only or w in only]
    if modes[0].startswith('@'):    # a file of cases, one a line: `place stone`
        todo = [tuple(l.split()) for l in open(modes[0][1:]) if l.strip()]
    todo.reverse()
    total = len(todo); got = {}; lock = threading.Lock(); t0 = time.time()
    def work(i):
        b = Sweeper(i); b.start()
        if i == 0:
            b.cmds('gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule advance_time false', 'gamerule advance_weather false',
                   'gamerule fire_spread_radius_around_player 0', 'gamerule send_command_feedback true', 'difficulty easy', 'time set 6000', 'weather clear')
        b.case('place', 'stone')    # the first one can come before the server is ready for it
        while True:
            with lock:
                if not todo: return
                m, w = todo.pop()
                if len(todo) % 1000 == 0: print(f'{len(todo)} left after {time.time() - t0:.0f}s', flush=True)
            for turn in range(3):
                try:
                    r = b.case(m, w); break
                except (EOFError, OSError) as e:
                    print(b.name, 'was cut off at', m, w, repr(e), flush=True)
                    r = {'cut off': True}; time.sleep(1); b = Sweeper(i); b.start()
            with lock: got[f'{m} {w}'] = r
    ts = [threading.Thread(target=work, args=(i,)) for i in range(min(BOTS, total))]
    for t in ts: t.start(); time.sleep(0.1)
    for t in ts: t.join()
    json.dump(got, open(out, 'w'), indent=0, sort_keys=True)
    print(f'{len(got)} of {total} cases in {time.time() - t0:.0f}s')

def diff(a, b, again=None):
    a, b = json.load(open(a)), json.load(open(b)); c = json.load(open(again)) if again else a
    bad = 0; same = 0
    for case in sorted(a):
        if case not in b: continue
        lines = []
        for k in sorted(set(a[case]) | set(b[case])):
            x, y, w = a[case].get(k), b[case].get(k), c.get(case, {}).get(k)
            if x != y and y != w and x == w: lines += [f'   {k}: vanilla {json.dumps(x)}', f'   {k}: flint   {json.dumps(y)}']
        if lines: bad += 1; print(case); print('\n'.join(lines))
        else: same += 1
    print(f'{same} the same, {bad} differ')

if __name__ == '__main__':
    if sys.argv[1] == 'ops': ops()
    elif sys.argv[1] == 'run': run(*sys.argv[2:7])
    else: diff(*sys.argv[2:5])
