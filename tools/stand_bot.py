#!/usr/bin/env python3
# Scripted Java 26.4.1 test of armor stands against a creative-mode server on a flat world
# (Flint, or vanilla for comparison): the item stands one up on the clicked block, turned
# to the nearest eighth facing the player, and not where something already stands; its
# switches and poses reach the client; a held item goes onto the part it is made for and
# an empty hand takes what the clicked height wears (boots, leggings, chestplate, helmet);
# stacks give one, hands need arms, markers and locked slots refuse; a survival hit only
# wobbles it and a second one right after breaks it into its named item and what it wore,
# a creative hit removes it with nothing dropped, an adventure player cannot; an arrow
# breaks it at once; dispensers stand one up and dress it.
#
# The server needs RCON (the bot sets up blocks and reads entity data through it):
#   python3 tools/stand_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, math, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Stander'
ARMOR_STAND = 5
SET_ENTITY_DATA, ENTITY_EVENT, SET_EQUIPMENT = 102, 35, 105
SB_INTERACT, SB_ATTACK = 26, 1
DOWN, UP = 0, 1
BLOCKS, NEUTRAL = 4, 6
javabot.setup(HOST, PORT, OUT, {})
# Vanilla names its sounds by registry id: the names come from its registries report.
REG = os.environ.get('VANILLA_REGISTRIES', '/tmp/gen/out/reports/registries.json')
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
born = {}        # entity id -> the position it appeared at
synced = {}      # entity id -> the entity data packets it got
wobbles = []     # entity ids that got entity event 32 (the hit wobble)
dressed = []     # entity ids whose equipment was sent
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            born[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == SET_ENTITY_DATA:
            eid, j = javabot.rvi(d, 0)
            synced.setdefault(eid, []).append(d[j:])
        elif pid == ENTITY_EVENT:
            if d[4] == 32: wobbles.append(struct.unpack('>i', d[:4])[0])
        elif pid == SET_EQUIPMENT:
            dressed.append(javabot.rvi(d, 0)[0])
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
a.send(54, struct.pack('>h', 0))   # the first hotbar slot in hand, whatever an earlier run left
rcon.cmd(f'clear {NAME}')
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode creative {NAME}')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 8} {y} {z - 10} {x + 8} {y + 7} {z + 10} air')
rcon.cmd(f'fill {x - 8} {y - 1} {z - 10} {x + 8} {y - 1} {z + 10} grass_block')
rcon.cmd('gamerule spawn_mobs false')
rcon.cmd('kill @e[type=!player]')
a.pump(0.3)
rcon.cmd('kill @e[type=item]')
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def stands(since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ARMOR_STAND]


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


def lpvec3(vx, vy, vz):
    """A click point the way 26.x packs it (`LpVec3`)."""
    m = max(abs(vx), abs(vy), abs(vz))
    if m < 3.051944088384301e-5:
        return b'\x00'
    scale = math.ceil(m)
    partial = (scale & 3) != scale
    pack = lambda v: int(math.floor((v / scale * 0.5 + 0.5) * 32766.0 + 0.5))
    buf = ((scale & 3) | 4 if partial else scale) | pack(vx) << 3 | pack(vy) << 18 | pack(vz) << 33
    out = bytes([buf & 0xff, (buf >> 8) & 0xff]) + struct.pack('>I', (buf >> 16) & 0xffffffff)
    return out + (vi(scale >> 2) if partial else b'')


def click(eid, height):
    """Right click a stand at a height above its feet."""
    a.send(SB_INTERACT, vi(eid) + vi(0) + lpvec3(0.0, height, 0.0) + b'\x00'); a.pump(0.4)


def attack(eid, times=1):
    for _ in range(times):
        a.send(SB_ATTACK, vi(eid))
    a.pump(0.5)


def near(p, q, eps=1e-6):
    return p is not None and len(p) >= 3 and all(abs(p[i] - q[i]) < eps for i in range(3))


def hold(item):
    rcon.cmd(f'item replace entity {NAME} weapon.mainhand with {item}'); a.pump(0.2)


def held():
    """What the player holds: (name, count), or ('air', 0)."""
    name = data(NAME, 'SelectedItem.id')
    if name is None:
        return ('air', 0)
    return (name.strip('"').replace('minecraft:', ''), int(nums(data(NAME, 'SelectedItem.count'))[0]))


def at(px, py, pz):
    return f'@e[type=armor_stand,x={px},y={py},z={pz},distance=..0.8,limit=1,sort=nearest]'


def wears(sel, part):
    return (data(sel, f'equipment.{part}.id') or 'air').strip('"').replace('minecraft:', '')


def summon(px, pz, nbt='{}', py=None):
    """Summon a stand; returns (entity id, selector)."""
    mark = len(a.events)
    py = y if py is None else py
    rcon.cmd(f'summon armor_stand {px} {py} {pz} {nbt}'); a.pump(0.4)
    new = stands(mark)
    return (new[0] if new else -1, at(px, py, pz))


def heard(name, since, source=None):
    return any(s[0].replace('minecraft:', '') == name and (source is None or s[1] == source) for s in a.sounds[since:])


def items(name, extra=''):
    return 'no entity' not in rcon.cmd(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{name}"{extra}}}}}]').lower() and \
        'failed' not in rcon.cmd(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{name}"{extra}}}}}]').lower()


def clean():
    rcon.cmd('kill @e[type=armor_stand]'); rcon.cmd('kill @e[type=item]'); rcon.cmd(f'clear {NAME}'); a.pump(0.3)


# ---- The item stands one up, turned to the nearest eighth facing the player.
a.look(100.0, 0.0); a.send(13); a.pump(0.2)
hold('armor_stand 2')
mark, n = len(a.events), len(a.sounds)
a.use_on(x + 2, y - 1, z, UP); a.pump(0.5)
new = stands(mark)
s = new[0] if new else -1
sel = at(x + 2.5, y, z + 0.5)
ok &= expect(len(new) == 1 and near(born.get(s), [x + 2.5, y, z + 0.5]), f'the item stands an armor stand on the clicked block: {[born.get(e) for e in new]}')
rot = nums(data(sel, 'Rotation'))
ok &= expect(rot == [-90.0, 0.0], f'it is turned to the nearest eighth facing the player (looking 100 gives -90): {rot}')
place = [s_ for s_ in a.sounds[n:] if s_[0].replace('minecraft:', '') == 'entity.armor_stand.place']
ok &= expect(bool(place) and place[0][1] == BLOCKS and place[0][3:] == (0.75, 0.8), f'placing it is heard as a block sound, volume 0.75, pitch 0.8: {place}')
ok &= expect(held() == ('armor_stand', 2), f'a creative player keeps the item: {held()}')
mark = len(a.events)
a.use_on(x + 2, y - 1, z, UP); a.pump(0.5)
ok &= expect(stands(mark) == [], 'no second stand where one stands')
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
a.look(-22.0, 0.0); a.send(13); a.pump(0.2)
mark = len(a.events)
a.use_on(x + 2, y - 1, z + 2, UP); a.pump(0.5)
rot = nums(data(at(x + 2.5, y, z + 2.5), 'Rotation'))
ok &= expect(len(stands(mark)) == 1 and rot == [180.0, 0.0] and held() == ('armor_stand', 1), f'a survival player uses one up (looking -22 gives 180): {rot} {held()}')
rcon.cmd(f'gamemode creative {NAME}'); a.pump(0.2)
clean()

# ---- A named item with entity data.
hold('armor_stand[custom_name="Stan",entity_data={id:"minecraft:armor_stand",Small:1b,ShowArms:1b}]')
mark = len(a.events)
a.use_on(x + 2, y - 1, z, UP); a.pump(0.5)
sel = at(x + 2.5, y, z + 0.5)
ok &= expect(len(stands(mark)) == 1 and data(sel, 'Small') == '1b' and data(sel, 'ShowArms') == '1b' and 'Stan' in (data(sel, 'CustomName') or ''),
             f'the item\'s name and entity data go to the stand: {data(sel, "Small")} {data(sel, "ShowArms")} {data(sel, "CustomName")}')
clean()

# ---- Switches and poses reach the client.
s, sel = summon(x + 2.5, z + 0.5, '{Small:1b,ShowArms:1b,NoBasePlate:1b,Pose:{Head:[10f,20f,30f]}}')
packets = b''.join(synced.get(s, []))
ok &= expect(b'\x0f\x00\x0d' in packets, f'the client flags (small, arms, no base plate) are sent: {packets.hex()}')
ok &= expect(b'\x10' in packets and struct.pack('>fff', 10.0, 20.0, 30.0) in packets, 'the head pose is sent')
ok &= expect(data(sel, 'Pose.Head') is not None and data(sel, 'Pose.LeftArm') is None, f'only poses that were changed are saved: {data(sel, "Pose")}')
rcon.cmd(f'data merge entity {sel} {{Pose:{{Body:[0f,45f,0f]}}}}'); a.pump(0.4)
packets = b''.join(synced.get(s, []))
ok &= expect(struct.pack('>fff', 0.0, 45.0, 0.0) in packets, 'a changed pose is sent on')
clean()

# ---- Dressing a stand: creative hands out a copy, survival trades.
s, sel = summon(x + 2.5, z + 0.5)
hold('iron_helmet')
n, d0 = len(a.sounds), len(dressed)
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'iron_helmet' and held() == ('iron_helmet', 1), f'a creative player puts a copy of the held helmet on: {wears(sel, "head")} {held()}')
equip = [s_ for s_ in a.sounds[n:] if s_[0].replace('minecraft:', '') == 'item.armor.equip_iron']
ok &= expect(bool(equip) and equip[0][1] == NEUTRAL, f'putting armor on is heard: {equip} {[s_[0] for s_ in a.sounds[n:]]}')
ok &= expect(s in dressed[d0:], 'the client is shown what the stand wears')
rcon.cmd(f'gamemode survival {NAME}'); rcon.cmd(f'clear {NAME}'); a.pump(0.3)
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'air' and held() == ('iron_helmet', 1), f'an empty hand takes the helmet: {wears(sel, "head")} {held()}')
hold('carved_pumpkin 3')
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'carved_pumpkin' and held() == ('carved_pumpkin', 2), f'one of a stack goes on: {wears(sel, "head")} {held()}')
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'carved_pumpkin' and held() == ('carved_pumpkin', 2), f'a stack does not trade with a full slot: {held()}')
hold('diamond_helmet')
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'diamond_helmet' and held() == ('carved_pumpkin', 1), f'a single item trades places: {wears(sel, "head")} {held()}')
hold('iron_sword')
click(s, 1.0)
ok &= expect(wears(sel, 'mainhand') == 'air' and held() == ('iron_sword', 1), f'a stand without arms takes nothing in its hands: {held()}')
clean()
s, sel = summon(x + 2.5, z + 0.5, '{ShowArms:1b}')
hold('iron_sword')
click(s, 1.0)
ok &= expect(wears(sel, 'mainhand') == 'iron_sword' and held() == ('air', 0), f'one with arms holds a sword: {wears(sel, "mainhand")} {held()}')
hold('shield')
click(s, 1.0)
ok &= expect(wears(sel, 'offhand') == 'shield' and held() == ('air', 0), f'and a shield in the other hand: {wears(sel, "offhand")} {held()}')
clean()

# ---- The clicked height picks the part.
ARMOR = 'equipment:{head:{id:"iron_helmet"},chest:{id:"iron_chestplate"},legs:{id:"iron_leggings"},feet:{id:"iron_boots"}}'
s, sel = summon(x + 2.5, z + 0.5, '{' + ARMOR + '}')
got = []
for height in (0.3, 0.7, 1.2, 1.7):
    rcon.cmd(f'clear {NAME}'); a.pump(0.2)
    click(s, height)
    got.append(held()[0])
ok &= expect(got == ['iron_boots', 'iron_leggings', 'iron_chestplate', 'iron_helmet'], f'an empty hand takes what the clicked height wears: {got}')
clean()
s, sel = summon(x + 2.5, z + 0.5, '{Small:1b,' + ARMOR + '}')
got = []
for height in (0.5, 0.4, 0.7, 0.9):
    rcon.cmd(f'clear {NAME}'); a.pump(0.2)
    click(s, height)
    got.append(held()[0])
ok &= expect(got == ['iron_leggings', 'iron_boots', 'iron_chestplate', 'iron_helmet'], f'on a small stand the heights are halved: {got}')
clean()

# ---- Locked slots and markers refuse.
s, sel = summon(x + 2.5, z + 0.5, '{DisabledSlots:4096,equipment:{head:{id:"iron_helmet"}}}')
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'iron_helmet' and held() == ('air', 0), f'a locked helmet cannot be taken: {held()}')
clean()
s, sel = summon(x + 2.5, z + 0.5, '{DisabledSlots:1048576}')
hold('iron_helmet')
click(s, 1.7)
ok &= expect(wears(sel, 'head') == 'air' and held() == ('iron_helmet', 1), f'a locked head takes no helmet: {wears(sel, "head")}')
clean()
s, sel = summon(x + 2.5, z + 0.5, '{Marker:1b}', y + 2)
hold('iron_helmet')
click(s, 0.0)
attack(s, 2)
a.pump(1.0)
pos = nums(data(sel, 'Pos'))
ok &= expect(wears(sel, 'head') == 'air' and not gone(s) and near(pos, [x + 2.5, y + 2, z + 0.5]), f'a marker hangs in the air and takes neither clicks nor hits: {pos}')
clean()

# ---- Falling.
s, _ = summon(x + 2.5, z + 0.5, '{}', y + 3)
a.pump(1.5)
sel = at(x + 2.5, y, z + 0.5)
pos = nums(data(sel, 'Pos'))
ok &= expect(near(pos, [x + 2.5, y, z + 0.5]) and data(sel, 'OnGround') == '1b', f'a stand falls to the ground: {pos}')
clean()

# ---- Hits: a wobble, then broken by a second hit right after (three blocks away, so the
# drops stay out of the player's reach).
s, sel = summon(x + 3.5, z + 0.5, '{CustomName:"Stan",equipment:{head:{id:"iron_helmet"}}}')
w0 = len(wobbles)
attack(s)
ok &= expect(wobbles[w0:] == [s] and not gone(s), f'a survival hit only makes it wobble: {wobbles[w0:]}')
a.pump(0.5)
attack(s)
ok &= expect(wobbles[w0:] == [s, s] and not gone(s), f'a hit a second later is a first hit again: {wobbles[w0:]}')
a.pump(0.5)
n = len(a.sounds)
attack(s, 2)
ok &= expect(gone(s) and heard('entity.armor_stand.break', n), f'two hits in a row break it: {gone(s)}')
ok &= expect(items('armor_stand') and items('iron_helmet'), 'its item and what it wore drop')
name = data('@e[type=item,nbt={Item:{id:"minecraft:armor_stand"}},limit=1]', 'Item.components."minecraft:custom_name"')
ok &= expect(name is not None and 'Stan' in name, f'the item keeps the stand\'s name: {name}')
clean()
s, sel = summon(x + 2.5, z + 0.5, '{equipment:{head:{id:"iron_helmet"}}}')
rcon.cmd(f'gamemode adventure {NAME}'); a.pump(0.3)
w0 = len(wobbles)
attack(s, 2)
ok &= expect(not gone(s) and wobbles[w0:] == [], 'an adventure player cannot hit it')
rcon.cmd(f'gamemode creative {NAME}'); a.pump(0.3)
n = len(a.sounds)
attack(s)
ok &= expect(gone(s) and heard('entity.armor_stand.break', n), 'a creative hit removes it at once')
a.pump(0.3)
ok &= expect(not items('armor_stand') and not items('iron_helmet'), 'and nothing drops')
clean()

# ---- An arrow breaks it at once.
s, sel = summon(x + 2.5, z + 3.5)
rcon.cmd(f'summon arrow {x + 0.5} {y + 1.2} {z + 3.5} {{Motion:[1.5d,0.0d,0.0d]}}'); a.pump(1.0)
ok &= expect(gone(s) and items('armor_stand'), f'an arrow breaks a stand into its item: {gone(s)}')
rcon.cmd('kill @e[type=arrow]')
clean()

# ---- Dispensers stand one up and dress it.
dx, dz = x - 3, z + 2
rcon.cmd(f'setblock {dx} {y} {dz} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:armor_stand",count:1}}]}}')
mark, n = len(a.events), len(a.sounds)
rcon.cmd(f'setblock {dx} {y + 1} {dz} redstone_block'); a.pump(0.8)
new = stands(mark)
s = new[0] if new else -1
sel = at(dx + 1.5, y, dz + 0.5)
rot = nums(data(sel, 'Rotation'))
ok &= expect(len(new) == 1 and near(born.get(s), [dx + 1.5, y, dz + 0.5]) and rot == [270.0, 0.0], f'a dispenser stands one up in front, facing its way: {born.get(s)} {rot}')
ok &= expect(heard('entity.armor_stand.place', n), 'heard like a placed one')
rcon.cmd(f'setblock {dx} {y + 1} {dz} air'); a.pump(0.3)
rcon.cmd(f'item replace block {dx} {y} {dz} container.0 with iron_chestplate'); a.pump(0.2)
rcon.cmd(f'setblock {dx} {y + 1} {dz} redstone_block'); a.pump(0.8)
left = rcon.cmd(f'data get block {dx} {y} {dz} Items')
ok &= expect(wears(sel, 'chest') == 'iron_chestplate' and 'iron_chestplate' not in left, f'a dispenser puts armor on a stand in front of it: {wears(sel, "chest")} {left}')
rcon.cmd(f'setblock {dx} {y + 1} {dz} air'); rcon.cmd(f'setblock {dx} {y} {dz} air')
clean()
if os.environ.get('STAND_DEBUG'):
    print('sounds', [s_[:2] for s_ in a.sounds])
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
