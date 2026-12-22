# Java bed and respawn anchor test: one bot on a flat creative world. It places a bed and
# clicks it by day (spawn set, "you can only sleep at night"), sleeps through the night
# (pose, sleeping position, night skip, waking up beside the bed), gets out of bed itself
# (Leave Bed), blows itself up with a bed in the Nether in survival and respawns at the
# overworld bed, then charges a respawn anchor in the Nether with glowstone, sets its spawn
# there, dies and respawns next to it, using up the charge. Prints PASS/FAIL lines.
#
#   python3 tools/bed_bot.py host port outdir console_file
import sys, os, time, struct, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import vi, rvi, expect

host, port, out, console = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ITEM = {'red_bed': 1257, 'glowstone': 457, 'respawn_anchor': 1575}
javabot.setup(host, port, out, ITEM)
BLOCKS = json.load(open(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json')))
STATE = {}
for name, b in BLOCKS.items():
    for s in b['states']:
        STATE[s['id']] = (name.split(':')[1], s.get('properties', {}))

# Sound events by protocol id (the server sends registered sounds by id).
SOUND = {v['protocol_id']: k.split(':')[1] for k, v in json.load(open(os.environ.get('VANILLA_REGISTRIES', '/tmp/gen/out/reports/registries.json')))['minecraft:sound_event']['entries'].items()}

def say(cmd):
    with open(console, 'a') as f:
        f.write(cmd + '\n')

class Bot(javabot.Client):
    def __init__(self, name):
        super().__init__(name, f'{out}/{name}')
        self.respawns = []

    def on_packet(self, pid, data):
        playing = self.state == 'play'
        super().on_packet(pid, data)
        if not playing:
            return
        if pid == 125:    # system chat: component, overlay
            self.events.append(('chat', data[:-1], data[-1]))
        elif pid == 3:    # animate
            eid, j = rvi(data, 0)
            self.events.append(('animate', eid, data[j]))
        elif pid == 102:  # set entity data
            eid, j = rvi(data, 0)
            vals = {}
            while j < len(data) and data[j] != 0xff:
                key = data[j]; ty, j = rvi(data, j + 1)
                if ty == 20:
                    v, j = rvi(data, j)
                elif ty == 11:
                    present = data[j]; j += 1
                    v = None
                    if present:
                        v = javabot.unpos(struct.unpack('>q', data[j:j + 8])[0]); j += 8
                elif ty in (0, 8):
                    v = data[j]; j += 1
                elif ty == 1:
                    v, j = rvi(data, j)
                elif ty == 3:
                    v = struct.unpack('>f', data[j:j + 4])[0]; j += 4
                else:
                    break
                vals[key] = v
            self.events.append(('entity_data', eid, vals))
        elif pid == 116:  # set time: game time, clocks (id, total, partial, rate)
            n, j = rvi(data, 8)
            clocks = []
            for _ in range(n):
                cid, j = rvi(data, j); tot, j = rvi(data, j); j += 8
                clocks.append((cid, tot))
            self.events.append(('time', clocks))
        elif pid == 85:   # respawn
            ty, j = rvi(data, 0); ln, j = rvi(data, j)
            dim = data[j:j + ln].decode(); j += ln
            self.respawns.append(dim)
            # Game mode, the one before (0: none), flat, then where the player died last.
            _, j = rvi(data, j); _, j = rvi(data, j)
            death, j = None, j + 1
            if data[j]:
                ln, j = rvi(data, j + 1)
                at = struct.unpack('>q', data[j + ln:j + ln + 8])[0]
                death = (data[j:j + ln].decode(), (at >> 38, (at & 0xfff ^ 0x800) - 0x800, (at >> 12 & 0x3ffffff ^ 0x2000000) - 0x2000000))
            self.events.append(('respawn', dim, death))
        elif pid == 120:  # sound: holder (id + 1, or 0 and a name)
            h, _ = rvi(data, 0)
            if h:
                self.events.append(('sound', SOUND.get(h - 1, '?')))
        elif pid == 70:   # player combat kill
            self.events.append(('death', data))

    def wait_for(self, test, secs):
        start = len(self.events)
        end = time.time() + secs
        while time.time() < end:
            self.pump(0.05)
            for e in self.events[start:]:
                if test(e):
                    return e
        return None

    def said(self, key, overlay=None):
        return [e for e in self.events if e[0] == 'chat' and key.encode() in e[1] and (overlay is None or e[2] == overlay)]

    def heard(self, name):
        return [e for e in self.events if e[0] == 'sound' and e[1].removeprefix('minecraft:') == name]

    def block(self, pos):
        ups = [e[2] for e in self.events if e[0] == 'block_update' and e[1] == pos]
        return STATE.get(ups[-1]) if ups else None

def join(name):
    c = Bot(name)
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.5)
    return c

ok = True
b = join('Sleeper')
x, y, z = int(b.pos[0] // 1), int(b.pos[1] // 1), int(b.pos[2] // 1)
home = list(b.pos)
BX, BZ = x + 2, z

def pose(e):
    return e[0] == 'entity_data' and e[1] == b.id and 6 in e[2]

# ---- a bed, placed facing south: foot where clicked, head one block further ----
b.look(0.0, 0.0); b.pump(0.1)
b.events.clear()
b.place('red_bed', BX, y, BZ)
foot, head = b.block((BX, y, BZ)), b.block((BX, y, BZ + 1))
ok &= expect(bool(foot) and foot[0] == 'red_bed' and foot[1]['part'] == 'foot' and foot[1]['facing'] == 'south' and head and head[1]['part'] == 'head',
             f'a red bed was placed (foot {foot}, head {head})')
b.creative(36, 'red_bed', 0); b.pump(0.1)

# ---- by day: the spawn point is set, but no sleeping ----
b.events.clear()
b.use_on(BX, y, BZ); b.pump(0.4)
ok &= expect(len(b.said('block.minecraft.set_spawn', 0)) == 1, 'clicking the bed by day sets the spawn point ("Respawn point set")')
ok &= expect(len(b.said('block.minecraft.bed.no_sleep', 1)) == 1, 'and says "You can sleep only at night" above the hotbar')
ok &= expect(not any(pose(e) for e in b.events), 'without lying down')
b.events.clear()
b.use_on(BX, y, BZ + 1); b.pump(0.3)
ok &= expect(not b.said('block.minecraft.set_spawn'), 'the same spawn point again says nothing new')

# ---- at night: lie down, sleep through it, wake up in the morning ----
say('time set midnight')
b.pump(0.5)
b.events.clear()
b.use_on(BX, y, BZ); b.pump(0.4)
e = next((e for e in b.events if pose(e)), None)
ok &= expect(e is not None and e[2][6] == 2 and e[2].get(14) == (BX, y, BZ + 1), f'at night the player lies down: pose sleeping, sleeping at the head ({e})')
ok &= expect(bool(b.pos) and abs(b.pos[0] - (BX + 0.5)) < 0.01 and abs(b.pos[2] - (BZ + 1.5)) < 0.01 and abs(b.pos[1] - (y + 0.6875)) < 0.01, f'moved onto the bed ({b.pos})')
ok &= expect(len(b.said('sleep.skipping_night', 1)) >= 1, '"Sleeping through this night" is announced')
b.move(BX + 3.5, y, BZ + 3.5); b.pump(0.3)
ok &= expect(bool(b.pos) and abs(b.pos[2] - (BZ + 1.5)) < 0.01, f'trying to walk away while asleep puts the player back ({b.pos})')
t0 = time.time()
w = b.wait_for(lambda e: e[0] == 'animate' and e[1] == b.id and e[2] == 0, 8)
took = time.time() - t0
ok &= expect(w is not None and 4.0 < took + 0.7 < 6.5, f'after about 5 seconds the player wakes up (wake animation after {took + 0.7:.1f} s)')
b.pump(0.5)
times = [c for e in b.events if e[0] == 'time' for c in e[1]]
ok &= expect(any(tot % 24000 < 40 and tot >= 24000 for _, tot in times), f'and it is morning: the clock jumped to the next day ({times[-3:]})')
e = [e for e in b.events if pose(e)]
ok &= expect(bool(e) and e[-1][2][6] == 0 and e[-1][2].get(14, 'gone') is None, f'standing again, with no sleeping position ({e[-1:]})')
ok &= expect(bool(b.pos) and abs(b.pos[1] - y) < 0.01 and max(abs(b.pos[0] - (BX + 0.5)), abs(b.pos[2] - (BZ + 1))) < 2.6, f'beside the bed ({b.pos})')

# ---- Leave Bed (the client's button) ----
say('time set midnight')
b.pump(0.5)
b.use_on(BX, y, BZ); b.pump(0.5)
b.events.clear()
b.send(42, vi(b.id) + vi(0) + vi(0))   # player command: stop sleeping
w = b.wait_for(lambda e: e[0] == 'animate' and e[1] == b.id and e[2] == 0, 1.5)
b.pump(0.3)
ok &= expect(w is not None, 'Leave Bed gets the player up at once')
times = [c for e in b.events if e[0] == 'time' for c in e[1]]
ok &= expect(not any(tot % 24000 < 1000 for _, tot in times), f'and the night goes on ({times[-2:]})')

# ---- a bed in the Nether explodes; respawn at the overworld bed ----
say('execute in minecraft:the_nether run tp Sleeper 0.5 141 0.5')
r = b.wait_for(lambda e: e[0] == 'respawn', 6)
ok &= expect(r is not None and r[1] == 'minecraft:the_nether', f'in the Nether ({r})')
b.pump(2.5)   # the chunks around the player generate
say('execute in minecraft:the_nether run fill -4 140 -4 4 140 4 minecraft:stone')
say('execute in minecraft:the_nether run tp Sleeper 0.5 141 0.5')
b.pump(1.0)
b.look(0.0, 0.0); b.pump(0.1)
b.place('red_bed', 2, 141, 0)
b.creative(36, 'red_bed', 0); b.pump(0.1)
say('difficulty normal')   # on easy (the default) the blast leaves the player at 1 heart, as in vanilla
say('gamemode survival Sleeper')
b.pump(3.5)   # past spawn invulnerability
b.events.clear()
b.use_on(2, 141, 0); b.pump(0.6)
d = next((e for e in b.events if e[0] == 'death'), None)
ok &= expect(d is not None and b'badRespawnPoint' in d[1], f'the Nether bed blows up and kills the player: "[Intentional Game Design]" ({d and d[1][-60:]})')
ok &= expect(bool(b.block((2, 141, 0))) and b.block((2, 141, 0))[0] in ('air', 'fire'), f'the bed is gone ({b.block((2, 141, 0))})')
b.send(12, vi(0))   # client command: respawn
r = b.wait_for(lambda e: e[0] == 'respawn', 6)
b.pump(0.6)
ok &= expect(r is not None and r[1] == 'minecraft:overworld', f'the player respawns in the overworld ({r})')
ok &= expect(bool(b.pos) and abs(b.pos[1] - y) < 0.01 and max(abs(b.pos[0] - (BX + 0.5)), abs(b.pos[2] - (BZ + 1))) < 2.6, f'beside the bed ({b.pos})')
say('gamemode creative Sleeper')
b.pump(0.5)

# ---- a respawn anchor in the Nether ----
AX = 20
# (on a fresh floor away from the crater)
say('execute in minecraft:the_nether run tp Sleeper 18.5 141 -2.5')
r = b.wait_for(lambda e: e[0] == 'respawn', 6)
b.pump(2.5)
say('execute in minecraft:the_nether run fill 14 140 -6 24 140 2 minecraft:stone')
b.pump(0.5)
b.events.clear()
b.place('respawn_anchor', AX, 141, -2)
ok &= expect(b.block((AX, 141, -2)) == ('respawn_anchor', {'charges': '0'}), f'an empty respawn anchor ({b.block((AX, 141, -2))})')
b.creative(36, 'glowstone', 1); b.pump(0.1)
b.events.clear()
b.use_on(AX, 141, -2); b.pump(0.4)
ok &= expect(b.block((AX, 141, -2)) == ('respawn_anchor', {'charges': '1'}), f'glowstone charges it ({b.block((AX, 141, -2))})')
ok &= expect(len(b.heard('block.respawn_anchor.charge')) == 1, 'with the charge sound')
ok &= expect(not b.said('block.minecraft.set_spawn'), 'charging does not set the spawn point')
b.creative(36, 'glowstone', 0); b.pump(0.1)
b.events.clear()
b.use_on(AX, 141, -2); b.pump(0.4)
ok &= expect(len(b.said('block.minecraft.set_spawn', 0)) == 1, 'an empty hand on the charged anchor sets the spawn point')
ok &= expect(len(b.heard('block.respawn_anchor.set_spawn')) == 1, 'with the set-spawn sound')
b.events.clear()
say('kill Sleeper')
d = b.wait_for(lambda e: e[0] == 'death', 3)
b.send(12, vi(0))
r = b.wait_for(lambda e: e[0] == 'respawn', 6)
b.pump(0.6)
ok &= expect(r is not None and r[1] == 'minecraft:the_nether', f'after dying the player respawns in the Nether ({r})')
ok &= expect(r is not None and r[2] is not None and r[2][0] == 'minecraft:the_nether' and r[2][1][1] == 141, f'and its recovery compass points to where it died ({r})')
ok &= expect(bool(b.pos) and abs(b.pos[1] - 141) < 1.01 and max(abs(b.pos[0] - (AX + 0.5)), abs(b.pos[2] + 1.5)) < 1.6, f'next to the anchor ({b.pos})')
ok &= expect(b.block((AX, 141, -2)) == ('respawn_anchor', {'charges': '0'}), f'which used up its charge ({b.block((AX, 141, -2))})')
ok &= expect(len(b.heard('block.respawn_anchor.deplete')) == 1, 'with the deplete sound')
print('ALL PASS' if ok else 'SOME FAILED')
