#!/usr/bin/env python3
# Scripted Java 26.4.1 test of horses and their kin against a creative-mode server on a flat
# world (Flint, or vanilla for comparison): a rider with a calm horse tames it; saddles and
# armour go on by a click and shears take them off; the client steers a saddled horse
# (MOVE_VEHICLE) and is put back when it goes through a wall; the jump key rears it up; the
# inventory key opens its screen (MOUNT_SCREEN_OPEN) and shift-clicks fill and empty it;
# sneaking sets the rider down beside it; a donkey takes a chest and keeps what is put in;
# food heals, calms and breeds; a dispenser saddles a horse; a skeleton trap springs; and
# llamas carry chests by their strength, wear carpets, walk in caravans, spit back at whoever
# hurts them and carry no one while a trader leads them.
#
# The server needs RCON (the bot sets up mobs and reads entity data through it):
#   python3 tools/horse_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
# VANILLA_REGISTRIES (vanilla's registries.json) names the sounds a vanilla server sends.
import json, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Rider'
ITEM = {'saddle': 972, 'iron_horse_armor': 1432, 'chest': 416, 'shears': 1279, 'wheat': 1089,
        'golden_carrot': 1408, 'diamond': 1035, 'white_carpet': 597, 'lead': 1437}
HORSE, DONKEY, SKELETON_HORSE, SKELETON, ITEM_ENTITY, LLAMA_SPIT = 68, 37, 121, 120, 74, 82
SET_PASSENGERS, CB_MOVE_VEHICLE, SET_DATA, MOUNT_SCREEN = 110, 59, 102, 43
SB_MOVE_VEHICLE, SB_INTERACT, SB_PLAYER_COMMAND = 34, 26, 42
HORSE_FLAGS, TAME, STANDING = 18, 2, 32
javabot.setup(HOST, PORT, OUT, ITEM)
REG = os.environ.get('VANILLA_REGISTRIES', '/tmp/gen/generated/reports/registries.json')
if os.path.exists(REG):
    javabot.SOUNDS.update({v['protocol_id']: k for k, v in json.load(open(REG))['minecraft:sound_event']['entries'].items()})


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b'\0\0'
        self.s.sendall(struct.pack('<iii', len(body) + 8, self.id, kind) + body)
        n = struct.unpack('<i', self._read(4))[0]
        return self._read(n)[8:-2].decode(errors='replace')

    def _read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b


rcon = Rcon(RPORT, RPASS)
kinds = {}        # entity id -> entity type
rides = []        # (vehicle, [passengers]) in arrival order
pushed_back = []  # positions the server sent for our mount
flags = {}        # entity id -> every value its horse flags had
screens = []      # (window, columns, mount)
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); ty, j = javabot.rvi(d, j + 16)
            kinds[eid] = ty
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            rides.append((v, ps))
        elif pid == CB_MOVE_VEHICLE:
            pushed_back.append(list(struct.unpack('>ddd', d[:24])))
        elif pid == MOUNT_SCREEN:
            w, j = javabot.rvi(d, 0); c, j = javabot.rvi(d, j)
            self.window = w
            screens.append((w, c, struct.unpack('>i', d[j:j + 4])[0]))
        elif pid == SET_DATA:
            eid, j = javabot.rvi(d, 0)
            while j < len(d) and d[j] != 0xff:
                idx = d[j]; ty, j = javabot.rvi(d, j + 1)
                if ty == 0:
                    if idx == HORSE_FLAGS: flags.setdefault(eid, []).append(d[j])
                    j += 1
                elif ty == 8: j += 1
                elif ty == 3: j += 4
                elif ty == 1 or ty >= 20: _, j = javabot.rvi(d, j)
                else: break
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
rcon.cmd(f'gamemode creative {NAME}')
rcon.cmd('difficulty easy')
for rule in ['spawn_mobs', 'advance_weather', 'minecraft:spawn_mobs']:
    rcon.cmd(f'gamerule {rule} false')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 4} {y} {z - 12} {x + 24} {y + 6} {z + 12} air')
rcon.cmd('kill @e[type=!player]')
a.pump(0.5)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def near(p, q, eps=1e-6):
    return p is not None and len(p) >= 3 and all(abs(p[i] - q[i]) < eps for i in range(3))


def summon(kind, px, pz, tag, nbt=''):
    """Summons a mob at (px, y, pz) standing on the ground; returns its entity id."""
    before = set(kinds)
    rcon.cmd(f'summon {kind} {px} {y} {pz} {{Tags:["{tag}"],OnGround:1b,Rotation:[0f,0f]{"," if nbt else ""}{nbt}}}')
    a.pump(0.4)
    new = [e for e in kinds if e not in before and kinds[e] != ITEM_ENTITY]
    return new[0] if new else -1


def stand(px, pz):
    a.move(px, y, pz); a.pump(0.15)


def hold(item, n=1):
    a.creative(36, item, n) if item else a.send(57, struct.pack('>h', 36) + vi(0))
    a.pump(0.15)


def interact(eid, sneaking=False):
    a.send(SB_INTERACT, vi(eid) + vi(0) + b'\x00' + (b'\x01' if sneaking else b'\x00')); a.pump(0.4)


def get_off():
    a.pos = None
    a.sneak(True); a.send(13); a.pump(0.4)
    a.sneak(False); a.send(13); a.pump(0.2)


def steer(pos, yaw=0.0):
    a.send(SB_MOVE_VEHICLE, struct.pack('>dddffB', pos[0], pos[1], pos[2], yaw, 0.0, 1))
    a.send(13)


def worn(tag):
    """(saddle, body armour) as the server saves them."""
    e = data(f'@e[tag={tag},limit=1]', 'equipment') or ''
    ids = [re.search(slot + r': \{[^}]*?id: "minecraft:(\w+)"', e) for slot in ('saddle', 'body')]
    return tuple(i.group(1) if i else None for i in ids)


def heard(name, since):
    return ('sound', name) in a.events[since:] or ('sound', 'minecraft:' + name) in a.events[since:]


SADDLE = 'equipment:{saddle:{id:"minecraft:saddle",count:1}}'

# ---- Taming: a wild horse with full temper gives in to the rider that sits it out.
wild = summon('horse', x + 2.5, z + 0.5, 'wild', 'Temper:100')
stand(x + 0.5, z + 0.5); hold(None)
interact(wild)
ok &= expect((wild, [a.id]) in rides, f'an empty hand gets on a wild horse: {rides}')
for _ in range(60):
    a.pump(0.5)
    if flags.get(wild, [0])[-1] & TAME: break
ok &= expect(flags.get(wild, [0])[-1] & TAME and data('@e[tag=wild,limit=1]', 'Tame') == '1b', f'riding it out tames it: {flags.get(wild)}')
ok &= expect((data('@e[tag=wild,limit=1]', 'Owner') or '') == (data(NAME, 'UUID') or 'x'), 'its owner is the rider')
get_off()
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Saddle and armour by a click, off with shears.
h = summon('horse', x + 2.5, z + 0.5, 'h', 'NoAI:1b,Tame:1b')
stand(x + 0.5, z + 0.5)
n = len(a.events)
hold('saddle'); interact(h)
ok &= expect(worn('h') == ('saddle', None) and heard('entity.horse.saddle', n), f'a saddle goes on by a click: {worn("h")}')
hold('iron_horse_armor'); interact(h)
ok &= expect(worn('h') == ('saddle', 'iron_horse_armor'), f'horse armour goes on by a click: {worn("h")}')
armor = rcon.cmd('attribute @e[tag=h,limit=1] minecraft:armor get')
ok &= expect(nums(armor)[-1:] == [5.0], f'iron horse armour gives 5 armour: {armor}')
hold('shears'); interact(h)
first = worn('h')
interact(h)
ok &= expect(first == ('saddle', None) and worn('h') == (None, None), f'shears take off the armour, then the saddle: {first} {worn("h")}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Riding: seat, steering, a refused move, rearing up, the screen, getting off.
h = summon('horse', x + 2.5, z + 0.5, 'h', 'Tame:1b,' + SADDLE)
stand(x + 0.5, z + 0.5); hold(None)
interact(h)
ok &= expect(rides[-1] == (h, [a.id]), f'an empty hand gets on: {rides[-1]}')
at = nums(data('@e[tag=h,limit=1]', 'Pos'))
sat = nums(data(NAME, 'Pos'))
ok &= expect(near(sat, [at[0], at[1] + 1.44375 - 0.6, at[2]], 1e-3), f'the rider sits on its back: {sat} on {at}')
for i in range(1, 11):
    steer([at[0], y, at[2] + 0.4 * i]); a.pump(0.05)
a.pump(0.3)
got = nums(data('@e[tag=h,limit=1]', 'Pos'))
ok &= expect(near(got, [at[0], y, at[2] + 4.0]), f'the server follows the steering client: {got}')
at = got
rcon.cmd(f'fill {x - 2} {y} {int(at[2] // 1) + 3} {x + 6} {y + 3} {int(at[2] // 1) + 3} stone'); a.pump(0.3)
pushed_back.clear()
steer([at[0], y, at[2] + 3.0]); a.pump(0.4)
got = nums(data('@e[tag=h,limit=1]', 'Pos'))
ok &= expect(len(pushed_back) == 1 and near(pushed_back[0], at) and near(got, at), f'a move into a wall is refused: {pushed_back} {got}')
rcon.cmd(f'fill {x - 2} {y} {int(at[2] // 1) + 3} {x + 6} {y + 3} {int(at[2] // 1) + 3} air')
n, before = len(a.events), len(flags.get(h, []))
a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(3) + vi(100)); a.pump(0.3)
up = [f & STANDING != 0 for f in flags.get(h, [])[before:]]
a.pump(1.5)
down = [f & STANDING != 0 for f in flags.get(h, [])[before:]]
ok &= expect(up == [True] and down == [True, False], f'a jump rears it up for a second: {up} {down}')
n = len(screens)
a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(5) + vi(0)); a.pump(0.4)
opened = screens[n:]
size = [e[2] for e in a.events if e[0] == 'set_content' and e[1] == a.window]
ok &= expect(len(opened) == 1 and opened[0][1:] == (0, h) and size[-1:] == [38], f'the inventory key opens its screen: {opened} {size}')
ok &= expect(a.slot(0) == (ITEM['saddle'], 1), f'which shows the saddle: {a.slot(0)}')
a.creative(9, 'iron_horse_armor', 1); a.pump(0.3)
a.click(2, 0, 1); a.pump(0.3)
ok &= expect(worn('h') == ('saddle', 'iron_horse_armor'), f'a shift-click puts armour on: {worn("h")}')
a.click(1, 0, 1); a.pump(0.3)
ok &= expect(worn('h') == ('saddle', None), f'and another takes it off: {worn("h")}')
a.close(); a.pump(0.2)
at = nums(data('@e[tag=h,limit=1]', 'Pos')); turn = nums(data('@e[tag=h,limit=1]', 'Rotation'))
get_off()
side = (1.396484375 + 0.6 + 1e-5) / 2
ok &= expect(rides[-1] == (h, []) and turn[0] == 0.0 and near(a.pos, [at[0] - side, y, at[2]], 1e-4), f'sneaking sets the rider down at its right side: {a.pos} beside {at} {turn}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A donkey's chest.
d = summon('donkey', x + 2.5, z + 0.5, 'd', 'NoAI:1b,Tame:1b')
stand(x + 0.5, z + 0.5)
hold('chest'); interact(d)
ok &= expect(data('@e[tag=d,limit=1]', 'ChestedHorse') == '1b', 'a chest goes onto a tame donkey')
hold('diamond', 3)
n = len(screens)
a.sneak(True); a.send(13); a.pump(0.2)
interact(d, True)
a.sneak(False); a.send(13); a.pump(0.2)
ok &= expect([s[1:] for s in screens[n:]] == [(5, d)], f'sneak-clicking opens it with five columns: {screens[n:]}')
a.click(17 + 27, 0, 1); a.pump(0.3)
a.close(); a.pump(0.2)
items = data('@e[tag=d,limit=1]', 'Items') or ''
ok &= expect('diamond' in items and 'Slot: 0b' in items and 'count: 3' in items, f'the chest keeps what is put in: {items}')
hold('iron_horse_armor'); interact(d)
ok &= expect(worn('d') == (None, None), f'donkeys wear no armour: {worn("d")}')
get_off() if rides[-1] == (d, [a.id]) else None
stand(x - 3.5, z + 0.5)  # out of reach of the drops
rcon.cmd('kill @e[tag=d]'); a.pump(1.5)
dropped = rcon.cmd('execute as @e[type=item] run data get entity @s Item.id')
ok &= expect('minecraft:chest' in dropped and 'minecraft:diamond' in dropped, f'a dead donkey drops its chest and what was in it: {dropped}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Food: it heals, calms and breeds.
w = summon('horse', x + 2.5, z + 0.5, 'w', 'NoAI:1b,Health:5f')
stand(x + 0.5, z + 0.5)
hold('wheat', 2); interact(w)
got = (nums(data('@e[tag=w,limit=1]', 'Health')), nums(data('@e[tag=w,limit=1]', 'Temper')))
ok &= expect(got == ([7.0], [3.0]), f'wheat heals two points and calms by three: {got}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)
pair = [summon('horse', x + 2.5, z + 0.5 + 2 * i, f'p{i}', 'Tame:1b') for i in range(2)]
rcon.cmd(f'fill {x + 1} {y} {z - 1} {x + 5} {y + 1} {z + 4} oak_fence outline')
stand(x + 0.5, z + 1.5)
mark = set(kinds)
hold('golden_carrot', 2)
for p in pair:
    interact(p)
for _ in range(30):
    a.pump(0.5)
    foals = [e for e in kinds if e not in mark and kinds[e] == HORSE]
    if foals: break
ok &= expect(len(foals) == 1, f'two horses fed golden carrots have a foal: {foals}')
rcon.cmd(f'fill {x + 1} {y} {z - 1} {x + 5} {y + 1} {z + 4} air')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A dispenser saddles a tame horse, not a wild one.
for tame in (0, 1):
    summon('horse', x + 4.5, z + 0.5, 's', f'NoAI:1b,Tame:{tame}b')
    rcon.cmd(f'setblock {x + 3} {y} {z + 0} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:saddle",count:1}}]}}')
    rcon.cmd(f'setblock {x + 3} {y + 1} {z + 0} redstone_block'); a.pump(0.6)
    ok &= expect(worn('s') == (('saddle' if tame else None), None), f'a dispenser {"saddles a tame horse" if tame else "leaves a wild horse alone"}: {worn("s")}')
    rcon.cmd(f'fill {x + 3} {y} {z} {x + 3} {y + 1} {z} air')
    rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Llamas: a chest as big as the llama is strong, a carpet, a ride without steering.
l = summon('llama', x + 2.5, z + 0.5, 'l', 'NoAI:1b,Tame:1b,Strength:4')
stand(x + 0.5, z + 0.5)
hold('chest'); interact(l)
hold('white_carpet'); interact(l)
ok &= expect(data('@e[tag=l,limit=1]', 'ChestedHorse') == '1b' and worn('l') == (None, 'white_carpet'), f'a llama takes a chest and a carpet: {worn("l")}')
hold('diamond', 3)
n = len(screens)
a.sneak(True); a.send(13); a.pump(0.2)
interact(l, True)
a.sneak(False); a.send(13); a.pump(0.2)
size = [e[2] for e in a.events if e[0] == 'set_content' and e[1] == a.window]
ok &= expect([s[1:] for s in screens[n:]] == [(4, l)] and size[-1:] == [2 + 12 + 36], f'its chest has a column for each point of strength: {screens[n:]} {size}')
ok &= expect(a.slot(1) == (ITEM['white_carpet'], 1), f'its screen shows the carpet: {a.slot(1)}')
a.click(14 + 27, 0, 1); a.pump(0.3)
a.close(); a.pump(0.2)
items = data('@e[tag=l,limit=1]', 'Items') or ''
ok &= expect('diamond' in items and 'Slot: 0b' in items, f'the chest keeps what is put in: {items}')
hold('saddle'); interact(l)
ok &= expect(worn('l') == (None, 'white_carpet'), f'llamas wear no saddle: {worn("l")}')
if rides[-1] != (l, [a.id]):
    hold(None); interact(l)
ok &= expect(rides[-1] == (l, [a.id]), f'a llama is ridden without a saddle: {rides[-1]}')
at, sat = nums(data('@e[tag=l,limit=1]', 'Pos')), nums(data(NAME, 'Pos'))
ok &= expect(near(sat, [at[0], at[1] + 1.37 - 0.6, at[2]], 1e-3), f'the rider sits on its back (a rider is saved at its mount\'s x and z): {sat} on {at}')
get_off()
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A caravan: llamas follow the one that is led.
rcon.cmd('time set noon')
stand(x + 0.5, z + 0.5); hold('lead')
first = summon('llama', x + 2.5, z + 0.5, 'c0', 'Tame:1b')
interact(first)
for i in (1, 2):
    summon('llama', x + 2.5 + 2 * i, z + 0.5, f'c{i}', 'Tame:1b')
a.pump(4.0)
for i in range(40):
    stand(x + 0.5, z + 0.5 + 0.25 * i)
a.pump(6.0)
line = [nums(data(f'@e[tag=c{i},limit=1]', 'Pos')) for i in range(3)]
gaps = [round(((p[0] - q[0]) ** 2 + (p[2] - q[2]) ** 2) ** 0.5, 2) for p, q in zip(line, line[1:])]
ok &= expect(all(g < 5 for g in gaps) and line[2][2] > z + 2.5, f'two llamas walk behind the led one: {line} gaps {gaps}')
stand(x + 0.5, z + 0.5)
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A trader's llama: no rides while the trader leads it.
rcon.cmd(f'summon wandering_trader {x + 4.5} {y} {z + 0.5} {{Tags:["tr"],NoAI:1b,OnGround:1b}}'); a.pump(0.4)
tl = summon('trader_llama', x + 2.5, z + 0.5, 'tl', 'NoAI:1b,Tame:1b')
rcon.cmd('execute as @e[tag=tl] run data modify entity @s leash.UUID set from entity @e[tag=tr,limit=1] UUID'); a.pump(0.6)
hold(None)
n = len(rides)
interact(tl)
held = (tl, [a.id]) not in rides[n:]
rcon.cmd('kill @e[tag=tr]'); a.pump(0.6)
hold(None)  # the lead may have been picked up
interact(tl)
ok &= expect(held and rides[-1] == (tl, [a.id]), f'a trader llama carries a player only when its trader lets go: {held} {rides[n:]}')
get_off()
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- Spitting back.
rcon.cmd(f'gamemode survival {NAME}')
rcon.cmd(f'effect give {NAME} resistance infinite 1 true')
s = summon('llama', x + 5.5, z + 0.5, 's')
stand(x + 0.5, z + 0.5)
mark = set(kinds)
hp = nums(data(NAME, 'Health'))[0]
rcon.cmd(f'damage @e[tag=s,limit=1] 1 minecraft:player_attack by {NAME}')
a.pump(6.0)
spat = [e for e in kinds if e not in mark and kinds[e] == LLAMA_SPIT]
ok &= expect(len(spat) == 1, f'a hurt llama spits once: {spat}')
rcon.cmd(f'gamemode creative {NAME}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

# ---- A skeleton trap: lightning, and four riders.
rcon.cmd('time set midnight')
mark = set(kinds)
summon('skeleton_horse', x + 14.5, z + 0.5, 't', 'SkeletonTrap:1b')
stand(x + 5.5, z + 0.5); a.pump(2.0)
new = [e for e in kinds if e not in mark]
horses, bones = [e for e in new if kinds[e] == SKELETON_HORSE], [e for e in new if kinds[e] == SKELETON]
ridden = sorted(v for v, ps in dict((v, ps) for v, ps in rides).items() if v in horses and len(ps) == 1 and ps[0] in bones)
ok &= expect(len(horses) == 4 and len(bones) == 4 and ridden == sorted(horses), f'a skeleton trap springs into four horsemen: {len(horses)} horses, {len(bones)} skeletons, {len(ridden)} ridden')
gear = rcon.cmd('execute as @e[type=skeleton] run data get entity @s equipment')
ok &= expect(gear.count('iron_helmet') == 4 and gear.count('minecraft:bow') == 4 and gear.count('minecraft:enchantments') >= 4, f'with enchanted helmets and bows: {gear[:300]}')
rcon.cmd('kill @e[type=!player]'); a.pump(0.4)

print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
