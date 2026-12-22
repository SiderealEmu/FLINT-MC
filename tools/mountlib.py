# What the bots that ride animals share (horse_bot.py, mount_bot.py, ghast_bot.py): a creative-mode player
# on a flat 26.4.1 server, RCON to set mobs up and read their data, and the packets of
# riding. Importing it joins the server named on the command line:
#   <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Rider'
ITEM = {'carrot_on_a_stick': 994, 'warped_fungus_on_a_stick': 995, 'fishing_rod': 1210, 'cactus': 429,
        'saddle': 972, 'iron_horse_armor': 1432, 'chest': 416, 'shears': 1279, 'wheat': 1089,
        'golden_carrot': 1408, 'diamond': 1035, 'white_carpet': 597, 'lead': 1437, 'rabbit_foot': 1428,
        'snowball': 1155, 'white_harness': 973}
HORSE, DONKEY, SKELETON_HORSE, SKELETON, ITEM_ENTITY, LLAMA_SPIT = 68, 37, 121, 120, 74, 82
SET_PASSENGERS, CB_MOVE_VEHICLE, SET_DATA, MOUNT_SCREEN = 110, 59, 102, 43
SB_MOVE_VEHICLE, SB_INTERACT, SB_PLAYER_COMMAND = 34, 26, 42
HORSE_FLAGS, DASH, TAME, STANDING = 18, 19, 2, 32
JUMP, FORWARD = 3, 1  # a player command; a bit of PLAYER_INPUT
javabot.setup(HOST, PORT, OUT, ITEM)
REG = os.environ.get('VANILLA_REGISTRIES', '/tmp/gen/generated/reports/registries.json')
VANILLA = os.path.exists(REG)
if VANILLA:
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
dashes = {}       # entity id -> every value a camel's dash flag had
bools = {}        # (entity id, data index) -> every value it had, for yes-or-no data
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
                elif ty == 8:
                    bools.setdefault((eid, idx), []).append(d[j] != 0)
                    if idx == DASH: dashes.setdefault(eid, []).append(d[j] != 0)
                    j += 1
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


def keys(bits):
    a.send(43, bytes([bits])); a.send(13)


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
