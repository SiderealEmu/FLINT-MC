# Scripted Java 26.4.1 test of mob spawners against a creative-mode Flint on a flat world:
# a spawner set up by /setblock shows its mob (block entity data without the potentials
# list), waits out its delay, then makes pigs around itself with flames (level event 2004),
# the block event that restarts clients' countdown and a puff on each pig (entity event
# 20); it stops at six pigs nearby. A spawn egg changes the mob without hatching, and
# /data merge on the block is picked up by the working spawner.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming SpawnerOp:
#   python3 tools/spawner_bot.py ops > <server folder>/ops.json
#   VANILLA_BLOCKS=/tmp/gen/out/reports/blocks.json python3 tools/spawner_bot.py <host> <port> <out-dir>
# tools/bedrock_tests/bspawner.js watches the same run from a Bedrock client (start it first).
import sys, os, json, struct, hashlib, uuid, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import st, expect, rvi

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

if sys.argv[1] == 'ops':
    print(json.dumps([{'uuid': offline_uuid('SpawnerOp'), 'name': 'SpawnerOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
REPORTS = os.path.dirname(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json'))
REG = json.load(open(os.path.join(REPORTS, 'registries.json')))
PACKETS = json.load(open(os.path.join(REPORTS, 'packets.json')))['play']['clientbound']
ITEM = {k.split(':')[1]: v['protocol_id'] for k, v in REG['minecraft:item']['entries'].items()}
ident = lambda reg, name: REG['minecraft:' + reg]['entries']['minecraft:' + name]['protocol_id']
ADD, ENTITY_EVENT = PACKETS['minecraft:add_entity']['protocol_id'], PACKETS['minecraft:entity_event']['protocol_id']
PIG, COW, ZOMBIE, SPAWNER_BE = ident('entity_type', 'pig'), ident('entity_type', 'cow'), ident('entity_type', 'zombie'), ident('block_entity_type', 'mob_spawner')
javabot.setup(HOST, PORT, OUT, ITEM)

class Bot(javabot.Client):
    def on_packet(self, pid, data):
        if self.state == 'play' and pid == ADD:
            eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
            self.events.append(('spawn', eid, ty, struct.unpack('>ddd', data[j:j+24]), time.time()))
        elif self.state == 'play' and pid == ENTITY_EVENT:
            self.events.append(('entity_event', struct.unpack('>i', data[:4])[0], data[4]))
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

a = Bot('SpawnerOp', f'{OUT}/SpawnerOp')
for _ in range(100):
    a.pump(0.05)
    if a.pos and a.id: break
a.pump(1.0)
# A fixed spot both editions' bots know.
BX, BZ = 40, -40
y = int(a.pos[1])
S = (BX, y, BZ)
a.run(f'tp SpawnerOp {BX + 5.5} {y} {BZ + 0.5}', 0.5)
a.run(f'tp Watcher {BX + 3.5} {y} {BZ + 4.5}', 0.3)
a.run('gamerule spawn_mobs false')
a.run('time set noon')
a.run(f'fill {BX - 8} {y} {BZ - 8} {BX + 8} {y + 5} {BZ + 8} air')
a.run('kill @e[type=!player,distance=..60]', 1.0)

def near(e):
    return abs(e[3][0] - (BX + 0.5)) <= 4.6 and abs(e[3][2] - (BZ + 0.5)) <= 4.6
def spawned(ty):
    return [e for e in a.events if e[0] == 'spawn' and e[2] == ty and near(e)]
def shown():
    return [e[3] for e in a.events if e[0] == 'block_entity' and tuple(e[1]) == S and e[2] == SPAWNER_BE]

# ---- a spawner shows its mob, waits, then makes it ----
a.events.clear()
t0 = time.time()
a.run(f'setblock {BX} {y} {BZ} spawner{{Delay:40s,MinSpawnDelay:60s,MaxSpawnDelay:60s,SpawnData:{{entity:{{id:"minecraft:pig",NoAI:1b}}}}}}', 0.5)
be = shown()
expect(bool(be) and b'minecraft:pig' in be[-1] and b'SpawnData' in be[-1], 'the spawner block entity names its mob')
expect(bool(be) and b'SpawnPotentials' not in be[-1], 'without the list of potentials (vanilla update tag)')
deadline = time.time() + 60
while time.time() < deadline and len(spawned(PIG)) < 6:
    a.pump(0.25)
pigs = spawned(PIG)
expect(len(pigs) == 6, f'pigs come until six are nearby: {len(pigs)}')
if pigs:
    first = pigs[0][4] - t0
    expect(first >= 1.6, f'not before the two second delay is over: {first:.2f}s')
    expect(all(p[3][1] == y for p in pigs), f'on the ground around the spawner: {[tuple(round(v, 2) for v in p[3]) for p in pigs[:3]]}')
flames = [e for e in a.events if e[0] == 'level_event' and e[1] == 2004 and tuple(e[2]) == S]
expect(len(flames) == len(pigs), f'flames at the spawner for each mob (level event 2004): {len(flames)}')
expect(any(e[0] == 'block_event' and tuple(e[1]) == S and e[2] == 1 for e in a.events), 'block event 1 restarts the countdown clients show')
a.pump(0.5)
puffs = {e[1] for e in a.events if e[0] == 'entity_event' and e[2] == 20}
expect({p[1] for p in pigs} <= puffs, f'each new pig puffs (entity event 20): {len(puffs)}')
a.pump(8.0)
expect(len(spawned(PIG)) == 6, f'six of a kind is the limit: {len(spawned(PIG))}')

# ---- a spawn egg changes the mob ----
a.run('kill @e[type=pig]', 0.5)
a.events.clear()
a.creative(36, 'zombie_spawn_egg', 1); a.pump(0.2)
a.use_on(BX, y, BZ, 1); a.pump(0.8)
be = shown()
expect(bool(be) and b'minecraft:zombie' in be[-1], 'a spawn egg used on the spawner sets its mob')
expect(not spawned(ZOMBIE), 'and does not hatch beside it')

# ---- /data on the block reaches the working spawner ----
a.events.clear()
a.run(f'data merge block {BX} {y} {BZ} {{Delay:10s,SpawnData:{{entity:{{id:"minecraft:cow",NoAI:1b}}}}}}', 0.5)
be = shown()
expect(bool(be) and b'minecraft:cow' in be[-1], 'the changed block entity is sent again')
deadline = time.time() + 40
while time.time() < deadline and not spawned(COW):
    a.pump(0.25)
expect(bool(spawned(COW)), 'and the spawner makes the new mob')

a.run(f'setblock {BX} {y} {BZ} air')
a.run('kill @e[type=!player,distance=..60]')
a.pump(2.0)
print('done')
