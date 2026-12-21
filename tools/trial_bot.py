# Scripted Java 26.4.1 test of trial spawners and vaults against a creative-mode server on a
# flat world. A trial spawner shows its mob and waits; creative players start nothing; a
# survival player in sight wakes it (level event 3013), two pigs come with flames (3011,
# 3012), and once they are dead it opens, ejects a reward (3014) and cools down. Bad Omen
# turns it ominous (3020, Trial Omen for the player), an ominous item spawner drops its item
# (3021), and after the cooldown it is calm again. A spawn egg changes its mob. A vault
# wakes for a player nearby (3015), turns a wrong item away, takes a trial key, ejects its
# loot (3017), turns the rewarded player away while another player keeps it awake, and goes
# back to sleep when everyone left (3016).
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming the two bots:
#   python3 tools/trial_bot.py ops > <server folder>/ops.json
#   VANILLA_BLOCKS=/tmp/gen/out/reports/blocks.json python3 tools/trial_bot.py <host> <port> <out-dir>
# tools/bedrock_tests/btrial.js watches the same run from a Bedrock client (start it first).
# The bot passes on a real vanilla 26.4.1 server too.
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
    print(json.dumps([{'uuid': offline_uuid(n), 'name': n, 'level': 4, 'bypassesPlayerLimit': False} for n in ('TrialOp', 'TrialMate')], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
REPORTS = os.path.dirname(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json'))
REG = json.load(open(os.path.join(REPORTS, 'registries.json')))
PACKETS = json.load(open(os.path.join(REPORTS, 'packets.json')))['play']['clientbound']
ITEM = {k.split(':')[1]: v['protocol_id'] for k, v in REG['minecraft:item']['entries'].items()}
ident = lambda reg, name: REG['minecraft:' + reg]['entries']['minecraft:' + name]['protocol_id']
STATE = {}
for name, b in json.load(open(os.path.join(REPORTS, 'blocks.json'))).items():
    for s in b['states']:
        STATE[s['id']] = (name.split(':')[1], s.get('properties', {}))
ADD, EFFECT = PACKETS['minecraft:add_entity']['protocol_id'], PACKETS['minecraft:update_mob_effect']['protocol_id']
SECTION_BLOCKS = PACKETS['minecraft:section_blocks_update']['protocol_id']
PIG, COW, ITEM_ENTITY, ITEM_SPAWNER = (ident('entity_type', n) for n in ('pig', 'cow', 'item', 'ominous_item_spawner'))
TRIAL_BE, VAULT_BE, TRIAL_OMEN = ident('block_entity_type', 'trial_spawner'), ident('block_entity_type', 'vault'), ident('mob_effect', 'trial_omen')
javabot.setup(HOST, PORT, OUT, ITEM)
javabot.SOUNDS.update({v['protocol_id']: k.split(':')[1] for k, v in REG['minecraft:sound_event']['entries'].items()})

class Bot(javabot.Client):
    def on_packet(self, pid, data):
        if self.state == 'play' and pid == ADD:
            eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
            self.events.append(('spawn', eid, ty, struct.unpack('>ddd', data[j:j+24]), time.time()))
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

a = Bot('TrialOp', f'{OUT}/TrialOp')
b = Bot('TrialMate', f'{OUT}/TrialMate')

def pump(secs):
    # Both clients have to keep answering the server.
    end = time.time() + secs
    while time.time() < end:
        a.pump(0.03); b.pump(0.03)

def run(cmd, secs=0.3):
    a.send(7, st(cmd))
    pump(secs)

def wait(cond, secs):
    end = time.time() + secs
    while time.time() < end and not cond():
        pump(0.1)
    return cond()

for _ in range(100):
    pump(0.05)
    if a.pos and a.id and b.pos and b.id: break
pump(1.0)
# Fixed spots both editions' bots know: the trial spawner, and the vault ten blocks south.
BX, BZ = 40, -40
y = int(a.pos[1])
S, V = (BX, y, BZ), (BX, y, BZ + 10)
run('gamemode creative @a')
run('effect clear @a')
run(f'tp TrialOp {BX + 3.5} {y} {BZ + 0.5}', 0.5)
run(f'tp TrialMate {BX + 0.5} {y} {BZ + 4.5}', 0.3)
run(f'tp Watcher {BX + 3.5} {y} {BZ + 4.5}', 0.3)
# Trial spawners only work while mobs may spawn (and never in peaceful).
run('gamerule spawn_mobs true')
run('time set noon')
run(f'fill {BX - 8} {y} {BZ - 8} {BX + 8} {y + 5} {BZ + 16} air')
run('kill @e[type=!player,distance=..60]', 1.0)

def states(p, since=0):
    out = []
    for e in a.events[since:]:
        if e[0] == 'block_update' and tuple(e[1]) == p and e[2] in STATE:
            out.append(STATE[e[2]])
    return out
def state(p, prop):
    s = states(p)
    return s[-1][1].get(prop) if s else None
def level_events(ev, p=None, since=0):
    return [e for e in a.events[since:] if e[0] == 'level_event' and e[1] == ev and (p is None or tuple(e[2]) == p)]
def shown(p, ty):
    return [e[3] for e in a.events if e[0] == 'block_entity' and tuple(e[1]) == p and e[2] == ty]
def near(e, p, r=4.6):
    return abs(e[3][0] - (p[0] + 0.5)) <= r and abs(e[3][2] - (p[2] + 0.5)) <= r
def spawned(ty, p=S, since=0, r=4.6):
    return [e for e in a.events[since:] if e[0] == 'spawn' and e[2] == ty and near(e, p, r)]
def rewards(p, since=0):
    # Rewards leave from just above the middle of the block's top.
    return [e for e in spawned(ITEM_ENTITY, p, since, 0.01) if p[1] + 0.9 <= e[3][1] <= p[1] + 1.3]
def sounds(name):
    return [s for s in a.sounds if s[0].split(':')[-1] == name]
# Vanilla sends these sounds by registry id and Flint by name: both end up as names here.
heard = lambda name: bool(sounds(name))

# ---- a trial spawner shows its mob and waits; creative players start nothing ----
CONFIG = ('{spawn_range:2,total_mobs:2.0f,simultaneous_mobs:2.0f,total_mobs_added_per_player:0.0f,'
          'simultaneous_mobs_added_per_player:0.0f,ticks_between_spawn:20,'
          'spawn_potentials:[{data:{entity:{id:"minecraft:pig",NoAI:1b}},weight:1}],'
          'loot_tables_to_eject:[{data:"minecraft:spawners/trial_chamber/consumables",weight:1}]}')
a.events.clear()
run(f'setblock {BX} {y} {BZ} trial_spawner{{required_player_range:8,target_cooldown_length:200,normal_config:{CONFIG},ominous_config:{CONFIG}}}', 2.5)
expect(state(S, 'trial_spawner_state') == 'waiting_for_players', f'a new trial spawner waits for players: {states(S)[-1:]}')
be = shown(S, TRIAL_BE)
expect(bool(be) and b'spawn_data' in be[-1] and b'minecraft:pig' in be[-1], 'its block entity data names the mob it shows')
expect(bool(be) and b'spawn_potentials' not in be[-1] and b'normal_config' not in be[-1], 'and nothing of its configuration (vanilla update tag)')
expect(not level_events(3013, S) and not spawned(PIG), 'two creative players in range start nothing')

# ---- a survival player in sight starts the trial ----
run('effect give TrialOp minecraft:resistance 600 4 true', 0.2)
t0 = time.time()
run('gamemode survival TrialOp', 0.1)
wait(lambda: level_events(3013, S), 3.0)
det = level_events(3013, S)
t_det = time.time()
expect(len(det) == 1 and det[0][3] == 1, f'a survival player is detected (level event 3013 with one player): {det}')
wait(lambda: state(S, 'trial_spawner_state') == 'active', 1.0)
expect(state(S, 'trial_spawner_state') == 'active', f'the spawner turns active: {states(S)[-1:]}')
wait(lambda: len(spawned(PIG)) >= 2, 20.0)
pump(3.0)
pigs = spawned(PIG)
expect(len(pigs) == 2, f'it makes its two mobs and no more: {len(pigs)}')
if pigs:
    first = pigs[0][4] - t_det
    expect(first >= 1.6, f'the first not before two seconds after the detection: {first:.2f}s')
    expect(all(p[3][1] == y and near(p, S, 2.6) for p in pigs), f'on the ground within the spawn range: {[tuple(round(v, 2) for v in p[3]) for p in pigs]}')
expect(len(level_events(3011, S)) == len(pigs), f'flames at the spawner for each mob (level event 3011): {len(level_events(3011, S))}')
at_mobs = [tuple(e[2]) for e in level_events(3012)]
expect(len(at_mobs) == len(pigs) and all(any(int(p[3][0] // 1) == m[0] and int(p[3][2] // 1) == m[2] for m in at_mobs) for p in pigs), f'and at each mob (3012): {at_mobs}')

# ---- with its mobs dead it opens, ejects the reward and cools down ----
mark = len(a.events)
t_kill = time.time()
run('kill @e[type=pig,distance=..20]', 0.1)
wait(lambda: state(S, 'trial_spawner_state') == 'ejecting_reward', 6.0)
t_open = time.time() - t_kill
seq = [s[1].get('trial_spawner_state') for s in states(S, mark)]
expect('ejecting_reward' in seq, f'with both mobs dead it opens to eject the reward: {seq}')
expect(1.5 <= t_open <= 4.0, f'two seconds after the last mob died: {t_open:.2f}s')
wait(lambda: state(S, 'trial_spawner_state') == 'cooldown', 6.0)
got = rewards(S, mark)
expect(len(got) == 1, f'one reward for the one player, out of the top: {[tuple(round(v, 3) for v in e[3]) for e in got]}')
expect(len(level_events(3014, S, mark)) == 1, f'with level event 3014: {len(level_events(3014, S, mark))}')
expect(state(S, 'trial_spawner_state') == 'cooldown', f'then it closes and cools down: {[s[1].get("trial_spawner_state") for s in states(S, mark)]}')
# (The spawn and eject sounds are part of the level events on Java.)
expect(heard('block.trial_spawner.open_shutter') and heard('block.trial_spawner.close_shutter'), f'the shutter sounds were played: {sorted({s[0] for s in a.sounds if "trial" in s[0]})}')

# ---- Bad Omen makes the trial ominous ----
mark = len(a.events)
run('effect give TrialOp minecraft:bad_omen 600 0', 0.1)
wait(lambda: state(S, 'ominous') == 'true', 3.0)
t_om = time.time()
om = level_events(3020, None, mark)
expect(state(S, 'ominous') == 'true' and state(S, 'trial_spawner_state') == 'active', f'a player with Bad Omen turns the cooling spawner ominous and active: {states(S)[-1:]}')
expect(any(tuple(e[2]) == S and e[3] == 1 for e in om) and any(tuple(e[2]) != S and e[3] == 0 for e in om), f'level event 3020 at the spawner and at the player: {[(tuple(e[2]), e[3]) for e in om]}')
expect(any(e[0] == 'effect' and e[1] == a.id and e[2] == TRIAL_OMEN for e in a.events[mark:]), 'the player gets Trial Omen for it')
wait(lambda: len(spawned(PIG, S, mark)) >= 2, 20.0)
expect(len(spawned(PIG, S, mark)) == 2, f'the ominous trial makes its mobs: {len(spawned(PIG, S, mark))}')
expect(all(e[3] == 1 for e in level_events(3011, S, mark)) and len(level_events(3011, S, mark)) == 2, f'with ominous flames (3011, data 1): {[e[3] for e in level_events(3011, S, mark)]}')
wait(lambda: spawned(ITEM_SPAWNER, S, mark, 12), 14.0)
spawners = spawned(ITEM_SPAWNER, S, mark, 12)
expect(len(spawners) >= 1, f'an ominous item spawner appears above a player or mob: {[tuple(round(v, 2) for v in e[3]) for e in spawners]}')
if spawners:
    expect(spawners[0][4] - t_om >= 7.0, f'eight seconds after the spawner turned ominous: {spawners[0][4] - t_om:.2f}s')
    wait(lambda: level_events(3021, None, mark), 9.0)
    drop = level_events(3021, None, mark)
    expect(len(drop) >= 1, f'and drops its item (level event 3021): {[(tuple(e[2]), e[3]) for e in drop]}')
    gone = [g for e in a.events[mark:] if e[0] == 'remove' for g in e[1]]
    expect(spawners[0][1] in gone, 'then it is gone')

# ---- after its cooldown the ominous spawner is calm again ----
mark = len(a.events)
run('kill @e[type=pig,distance=..20]', 0.1)
wait(lambda: state(S, 'trial_spawner_state') == 'cooldown', 10.0)
expect(len(rewards(S, mark)) == 1 and state(S, 'trial_spawner_state') == 'cooldown', f'the ominous trial pays out and cools down too: {len(rewards(S, mark))} {states(S)[-1:]}')
run('gamemode creative TrialOp', 0.1)
run('kill @e[type=!player,distance=..60]', 0.1)
wait(lambda: state(S, 'ominous') == 'false', 14.0)
expect(state(S, 'ominous') == 'false' and state(S, 'trial_spawner_state') == 'waiting_for_players', f'after the cooldown it is calm and waits again: {states(S)[-1:]}')

# ---- a spawn egg changes the mob ----
a.events.clear()
a.creative(36, 'cow_spawn_egg', 1); pump(0.2)
a.use_on(BX, y, BZ, 1); pump(1.5)
be = shown(S, TRIAL_BE)
expect(bool(be) and b'minecraft:cow' in be[-1], 'a spawn egg used on the trial spawner sets its mob')
expect(not spawned(COW), 'and does not hatch beside it')
expect(state(S, 'trial_spawner_state') in (None, 'waiting_for_players'), f'the spawner starts over and waits: {states(S)}')

# ---- a vault wakes for a player nearby ----
a.events.clear(); a.sounds.clear()
run(f'setblock {V[0]} {V[1]} {V[2]} vault', 1.5)
expect(state(V, 'vault_state') in (None, 'inactive') and not level_events(3015, V), f'a vault with nobody near stays inactive: {states(V)}')
run(f'tp TrialMate {V[0] + 0.5} {y} {V[2] + 2.5}', 0.1)
wait(lambda: state(V, 'vault_state') == 'active', 3.0)
expect(state(V, 'vault_state') == 'active', f'a player (creative too) within four blocks wakes it: {states(V)[-1:]}')
expect(len(level_events(3015, V)) == 1, f'with level event 3015: {len(level_events(3015, V))}')
pump(1.5)
be = shown(V, VAULT_BE)
expect(bool(be) and b'shared_data' in be[-1] and b'connected_players' in be[-1] and b'display_item' in be[-1], 'its block entity data has the connected players and the item it shows')
expect(bool(be) and b'server_data' not in be[-1] and b'config' not in be[-1], 'and not the server side (vanilla update tag)')

# ---- a wrong item is turned away, a trial key unlocks it ----
run(f'tp TrialOp {V[0] + 2.5} {y} {V[2] + 0.5}', 1.2)
a.creative(36, 'stick', 1); pump(0.3)
mark = len(a.events)
a.use_on(V[0], V[1], V[2], 5); pump(1.0)
expect(state(V, 'vault_state') == 'active' and not rewards(V, mark), 'a stick does not open it')
expect(heard('block.vault.insert_item_fail'), f'and the fail sound plays: {sorted({s[0] for s in a.sounds})}')
a.creative(36, 'trial_key', 1); pump(0.3)
mark = len(a.events)
t_key = time.time()
a.use_on(V[0], V[1], V[2], 5)
wait(lambda: state(V, 'vault_state') == 'ejecting', 3.0)
t_eject = time.time() - t_key
seq = [s[1].get('vault_state') for s in states(V, mark)]
seq = [s for i, s in enumerate(seq) if i == 0 or seq[i - 1] != s]
expect(seq[:2] == ['unlocking', 'ejecting'], f'a trial key unlocks it, then it ejects: {seq}')
expect(0.5 <= t_eject <= 1.6, f'after fourteen ticks of unlocking: {t_eject:.2f}s')
wait(lambda: state(V, 'vault_state') == 'active', 20.0)
t_done = time.time() - t_key
loot = rewards(V, mark)
ejects = level_events(3017, V, mark)
expect(len(loot) >= 1 and len(loot) == len(ejects), f'its loot comes out of the top, one stack at a time (level event 3017 each): {len(loot)} items, {len(ejects)} events')
if len(loot) >= 2:
    gaps = [loot[i + 1][4] - loot[i][4] for i in range(len(loot) - 1)]
    expect(all(0.7 <= g <= 1.4 for g in gaps), f'a second apart: {[round(g, 2) for g in gaps]}')
expect(state(V, 'vault_state') == 'active', f'then it closes, still active for the other player: {[s[1].get("vault_state") for s in states(V, mark)]}')
expect(all(heard(n) for n in ('block.vault.insert_item', 'block.vault.open_shutter', 'block.vault.eject_item', 'block.vault.close_shutter')),
       f'the key, shutter and eject sounds were played: {sorted({s[0] for s in a.sounds})}')

# ---- the rewarded player is turned away; the vault sleeps when the other one leaves ----
mark = len(a.events)
a.sounds.clear()
pump(1.0)
a.use_on(V[0], V[1], V[2], 5); pump(1.5)
expect(not rewards(V, mark) and state(V, 'vault_state') == 'active', 'a second key from the same player opens nothing')
expect(heard('block.vault.reject_rewarded_player'), f'and the vault says no (reject sound): {sorted({s[0] for s in a.sounds})}')
run(f'tp TrialMate {BX + 0.5} {y} {BZ + 4.5}', 0.1)
wait(lambda: state(V, 'vault_state') == 'inactive', 3.0)
expect(state(V, 'vault_state') == 'inactive' and len(level_events(3016, V, mark)) == 1, f'with only the rewarded player near it goes back to sleep (level event 3016): {states(V)[-1:]}')

run(f'setblock {V[0]} {V[1]} {V[2]} air')
run(f'setblock {BX} {y} {BZ} air')
run('kill @e[type=!player,distance=..60]')
pump(2.0)
print('done')
