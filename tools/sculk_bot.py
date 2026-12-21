# Scripted Java 26.4.1 test of sculk against a creative-mode Flint on a flat world: a sculk
# sensor hears the player walk (it turns active with a signal that depends on the distance,
# clicks, a vibration particle flies to it, then it cools down), ignores sneaking, hears a
# block being placed; a calibrated sensor only listens for the frequency its back input
# sets; a sculk shrieker shrieks under the player's feet (level event 3007, a warning sound,
# darkness) and its fourth warning brings a warden; a sculk catalyst blooms when a mob
# dies beside it and sculk grows where it died (level event 3006).
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming SculkOp:
#   python3 tools/sculk_bot.py ops > <server folder>/ops.json
#   VANILLA_BLOCKS=/tmp/gen/out/reports/blocks.json python3 tools/sculk_bot.py <host> <port> <out-dir> [quick]
# "quick" skips the half minute it takes to get four shrieker warnings.
# tools/bedrock_tests/bsculk.js watches the same run from a Bedrock client (start it first).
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
    print(json.dumps([{'uuid': offline_uuid('SculkOp'), 'name': 'SculkOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
QUICK = len(sys.argv) > 4 and sys.argv[4] == 'quick'
REPORTS = os.path.dirname(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json'))
REG = json.load(open(os.path.join(REPORTS, 'registries.json')))
PACKETS = json.load(open(os.path.join(REPORTS, 'packets.json')))['play']['clientbound']
ITEM = {k.split(':')[1]: v['protocol_id'] for k, v in REG['minecraft:item']['entries'].items()}
ident = lambda reg, name: REG['minecraft:' + reg]['entries']['minecraft:' + name]['protocol_id']
STATE = {}
for name, b in json.load(open(os.path.join(REPORTS, 'blocks.json'))).items():
    for s in b['states']:
        STATE[s['id']] = (name.split(':')[1], s.get('properties', {}))
PARTICLES, EFFECT = PACKETS['minecraft:level_particles']['protocol_id'], PACKETS['minecraft:update_mob_effect']['protocol_id']
SECTION_BLOCKS = PACKETS['minecraft:section_blocks_update']['protocol_id']
VIBRATION, WARDEN, DARKNESS = ident('particle_type', 'vibration'), ident('entity_type', 'warden'), ident('mob_effect', 'darkness')
javabot.setup(HOST, PORT, OUT, ITEM)
javabot.SOUNDS.update({v['protocol_id']: k for k, v in REG['minecraft:sound_event']['entries'].items()})

class Bot(javabot.Client):
    def on_packet(self, pid, data):
        if self.state == 'play' and pid == PARTICLES:
            # The particle and its options come first, then the two flags and the position.
            ty, j = rvi(data, 0)
            if ty == VIBRATION:
                kind, j = rvi(data, j)
                dest = javabot.unpos(struct.unpack('>q', data[j:j+8])[0]) if kind == 0 else None
                ticks, j = rvi(data, j + 8) if kind == 0 else (None, j)
                x, y, z = struct.unpack('>ddd', data[j+2:j+26])
                self.events.append(('vibration', (x, y, z), dest, ticks))
        elif self.state == 'play' and pid == EFFECT:
            eid, j = rvi(data, 0); eff, j = rvi(data, j)
            self.events.append(('effect', eid, eff))
        elif self.state == 'play' and pid == SECTION_BLOCKS:
            # Vanilla packs two or more changes in one chunk section in a tick into this.
            sec = struct.unpack('>q', data[:8])[0]
            signed = lambda v, bits: (v & (1 << bits) - 1) - ((v >> bits - 1 & 1) << bits)
            sx, sz, sy = signed(sec >> 42, 22), signed(sec >> 20, 22), signed(sec, 20)
            n, j = rvi(data, 8)
            for _ in range(n):
                v, shift = 0, 0
                while True:
                    b = data[j]; j += 1
                    v |= (b & 0x7f) << shift; shift += 7
                    if not b & 0x80: break
                self.events.append(('block_update', (sx * 16 + (v >> 8 & 15), sy * 16 + (v & 15), sz * 16 + (v >> 4 & 15)), v >> 12))
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

    def walk(self, to, secs=0.05):
        """Walk in a straight line, a fifth of a block per client tick."""
        x0, y0, z0 = self.pos
        n = max(1, int(max(abs(to[0] - x0), abs(to[2] - z0)) / 0.2))
        for i in range(1, n + 1):
            self.move(x0 + (to[0] - x0) * i / n, to[1], z0 + (to[2] - z0) * i / n)
            self.pump(secs)

    def updates(self, pos):
        return [STATE.get(e[2]) for e in self.events if e[0] == 'block_update' and tuple(e[1]) == tuple(pos)]

a = Bot('SculkOp', f'{OUT}/SculkOp')
for _ in range(100):
    a.pump(0.05)
    if a.pos and a.id: break
a.pump(1.0)
# A fixed spot both editions' bots know.
BX, BZ = 40, 40
y = int(a.pos[1])
a.run(f'tp SculkOp {BX + 6.5} {y} {BZ + 0.5}', 0.5)
a.run(f'tp Watcher {BX + 3.5} {y} {BZ + 4.5}', 0.3)
a.run(f'fill {BX - 8} {y} {BZ - 8} {BX + 12} {y + 5} {BZ + 8} air')
a.run(f'kill @e[type=!player,distance=..40]')
S = (BX, y, BZ)
a.run(f'setblock {BX} {y} {BZ} sculk_sensor', 0.5)

def phases(pos=S):
    return [(s[1].get('sculk_sensor_phase'), s[1].get('power')) for s in a.updates(pos) if s and 'sculk_sensor' in s[0]]

# ---- a sensor hears walking ----
a.events.clear(); a.sounds.clear()
a.walk((BX + 3.5, y, BZ + 0.5)); a.pump(1.0)
ph = phases()
act = [p for p in ph if p[0] == 'active']
expect(bool(act) and int(act[0][1]) > 0, f'the sensor turns active with a signal when the player walks by: {ph}')
vib = [e for e in a.events if e[0] == 'vibration']
expect(bool(vib) and vib[0][2] == S and vib[0][3] is not None and 1 <= vib[0][3] <= 8, f'a vibration particle flies to the sensor: {vib[:2]}')
clicks = [s for s in a.sounds if s[0] == 'minecraft:block.sculk_sensor.clicking']
expect(bool(clicks), f'the sensor clicks: {[s[0] for s in a.sounds][:6]}')
if act and vib:
    # 15 - floor(15 / 8 * distance), from where the step was heard.
    d = sum((vib[0][1][i] - (S[i] + 0.5)) ** 2 for i in range(3)) ** 0.5
    want = max(1, 15 - int(15 / 8 * d))
    expect(int(act[0][1]) == want, f'the signal follows the distance: {act[0][1]} for {d:.2f} blocks (vanilla {want})')
a.pump(2.2)
ph = phases()
expect(('cooldown', '0') in ph and ph[-1][0] == 'inactive', f'it cools down and goes quiet again: {ph}')
stops = [s for s in a.sounds if s[0] == 'minecraft:block.sculk_sensor.clicking_stop']
expect(bool(stops), 'the clicking stops with its own sound')

# ---- sneaking is not heard ----
a.events.clear()
a.sneak(True); a.pump(0.2)
a.walk((BX + 5.5, y, BZ + 0.5)); a.pump(1.0)
expect(not [p for p in phases() if p[0] == 'active'], f'sneaking past is not heard: {phases()}')
a.sneak(False); a.pump(2.5)

# ---- placing a block is heard ----
a.events.clear()
a.place('stone', BX + 4, y, BZ + 1); a.pump(1.0)
ph = phases()
expect(bool([p for p in ph if p[0] == 'active']), f'placing a block is heard: {ph}')
a.pump(2.5)
# Wool is not.
a.events.clear()
a.place('white_wool', BX + 4, y, BZ - 1); a.pump(1.0)
expect(not [p for p in phases() if p[0] == 'active'], f'placing wool is not: {phases()}')
a.pump(1.0)

# ---- a calibrated sensor listens for one frequency ----
# Facing west, its back input comes from the east: a redstone torch's 15 there would be
# explosions only, so walking is ignored; without an input it hears everything.
C = (BX, y, BZ + 5)
a.run(f'setblock {BX} {y} {BZ} air')
a.run(f'setblock {C[0]} {C[1]} {C[2]} calibrated_sculk_sensor[facing=west]')
a.run(f'setblock {C[0] + 1} {C[1]} {C[2]} redstone_block', 0.5)
a.events.clear()
a.run(f'tp SculkOp {BX + 5.5} {y} {BZ + 5.5}', 0.5)
a.walk((BX + 3.5, y, BZ + 5.5)); a.pump(1.0)
expect(not [p for p in phases(C) if p[0] == 'active'], f'a calibrated sensor set to 15 ignores steps: {phases(C)}')
a.run(f'setblock {C[0] + 1} {C[1]} {C[2]} air', 0.5)
a.events.clear()
a.walk((BX + 5.5, y, BZ + 5.5)); a.pump(1.0)
ph = phases(C)
expect(bool([p for p in ph if p[0] == 'active']), f'without an input it hears them: {ph}')
a.run(f'setblock {C[0]} {C[1]} {C[2]} air', 1.5)

# ---- a shrieker warns, then calls a warden ----
# Darkness is for survival players only (the Bedrock watcher stands within its 40 blocks).
K = (BX + 4, y, BZ - 4)
a.run('gamemode survival @a', 0.3)
a.run(f'setblock {K[0]} {K[1]} {K[2]} sculk_shrieker[can_summon=true]', 0.5)
a.events.clear(); a.sounds.clear()
# A shrieker is half a block high: stand on top of it.
a.run(f'tp SculkOp {K[0] + 0.5} {y + 0.5} {K[2] + 0.5}', 0.6)
a.move(K[0] + 0.5, y + 0.5, K[2] + 0.5); a.pump(1.5)
def shrieks():
    return [s for s in a.updates(K) if s and s[0] == 'sculk_shrieker' and s[1].get('shrieking') == 'true']
expect(len(shrieks()) == 1, f'the shrieker shrieks under the player: {a.updates(K)}')
expect(any(e[0] == 'level_event' and e[1] == 3007 and tuple(e[2]) == K for e in a.events), 'level event 3007 at the shrieker')
a.pump(4.5)
warn = [s for s in a.sounds if s[0].startswith('minecraft:entity.warden.nearby_close')]
expect(bool(warn), f'a warden answers from nearby: {[s[0] for s in a.sounds][:8]}')
expect(any(e[0] == 'effect' and e[1] == a.id and e[2] == DARKNESS for e in a.events), 'the player gets darkness')
quiet = [s for s in a.updates(K) if s and s[0] == 'sculk_shrieker']
expect(bool(quiet) and quiet[-1][1].get('shrieking') == 'false', 'the shrieker falls silent after its shriek')
if not QUICK:
    # Warnings are 10 seconds apart; the fourth one brings the warden.
    deadline = time.time() + 45
    while time.time() < deadline and not any(e[0] == 'add_entity' and e[2] == WARDEN for e in a.events):
        a.move(K[0] + 0.5, y + 0.5, K[2] + 0.5); a.pump(0.5)
    expect(len(shrieks()) == 4, f'four warnings: {len(shrieks())}')
    expect(any(e[0] == 'add_entity' and e[2] == WARDEN for e in a.events), 'the fourth warning brings a warden')
    names = [s[0].split('.')[-1] for s in a.sounds if s[0].startswith('minecraft:entity.warden.')]
    expect(names[:3] == ['nearby_close', 'nearby_closer', 'nearby_closest'], f'the warnings come closer: {names}')
a.run(f'setblock {K[0]} {K[1]} {K[2]} air')
a.run('kill @e[type=warden]')
a.run('gamemode creative @a', 0.3)

# ---- a catalyst blooms and sculk grows ----
T = (BX, y, BZ - 4)
a.run(f'tp SculkOp {BX + 3.5} {y} {BZ - 3.5}', 0.5)
a.run(f'setblock {T[0]} {T[1]} {T[2]} sculk_catalyst', 0.5)
a.events.clear(); a.sounds.clear()
a.run(f'summon zombie {T[0] + 2.5} {y} {T[2] + 0.5} {{NoAI:1b}}', 0.5)
a.run(f'kill @e[type=zombie,distance=..12]', 1.0)
bloom = [s for s in a.updates(T) if s and s[0] == 'sculk_catalyst']
expect(bool(bloom) and bloom[0][1].get('bloom') == 'true', f'the catalyst blooms when a mob dies beside it: {bloom}')
expect(any(s[0] == 'minecraft:block.sculk_catalyst.bloom' for s in a.sounds), 'with its sound')
a.pump(8.0)
grown = sorted({STATE[e[2]][0] for e in a.events if e[0] == 'block_update' and STATE.get(e[2], ('',))[0] in ('sculk', 'sculk_vein')})
expect(bool(grown), f'sculk grows where it died: {grown}')
expect(any(e[0] == 'level_event' and e[1] == 3006 for e in a.events), 'with charge particles (level event 3006)')
bloom = [s for s in a.updates(T) if s and s[0] == 'sculk_catalyst']
expect(bool(bloom) and bloom[-1][1].get('bloom') == 'false', 'the bloom fades')
orbs = [e for e in a.events if e[0] == 'add_entity' and e[2] == ident('entity_type', 'experience_orb')]
expect(not orbs, 'the catalyst took the experience (no orbs)')

# ---- a sensor for the Bedrock watcher (tools/bedrock_tests/bsculk.js) to walk past ----
a.run(f'setblock {T[0]} {T[1]} {T[2]} air')
a.run(f'tp SculkOp {BX + 8.5} {y} {BZ - 6.5}', 0.3)
a.run(f'tp Watcher {BX + 5.5} {y} {BZ + 12.5}', 0.3)
a.run(f'setblock {BX} {y} {BZ + 12} sculk_sensor', 0.3)
a.pump(9.0)
print('done')
