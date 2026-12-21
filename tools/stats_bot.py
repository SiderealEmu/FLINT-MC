# Scripted Java 26.4.1 test of player statistics against a creative-mode server on a flat
# world. The bot asks for its statistics the way the Statistics screen does (client command
# 1, answered by award_stats with whatever changed) and plays in survival in between: time
# passes, it sneaks, walks, sprints, jumps, falls five blocks, mines a stone with a pickaxe,
# picks the drop up, throws the pickaxe away, places a block, crafts planks, opens a chest,
# throws a snowball, uses a spawn egg, flint and steel and a bucket, kills a pig and dies.
# Two scoreboard objectives with statistic criteria follow along. At the end it leaves and
# joins again: everything is sent once more, with one more leave_game.
#
# The server runs in offline mode on a flat world, with ops.json naming the bot:
#   python3 tools/stats_bot.py ops > <server folder>/ops.json
#   VANILLA_BLOCKS=/tmp/gen/out/reports/blocks.json python3 tools/stats_bot.py <host> <port> <out-dir>
# The bot passes on a real vanilla 26.4.1 server too.
import sys, os, json, struct, hashlib, uuid, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import st, vi, expect, rvi, pos_long

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

NAME = 'StatOp'
if sys.argv[1] == 'ops':
    print(json.dumps([{'uuid': offline_uuid(NAME), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
REPORTS = os.path.dirname(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json'))
REG = json.load(open(os.path.join(REPORTS, 'registries.json')))
PACKETS = json.load(open(os.path.join(REPORTS, 'packets.json')))['play']
CB = {k.split(':')[1]: v['protocol_id'] for k, v in PACKETS['clientbound'].items()}
SB = {k.split(':')[1]: v['protocol_id'] for k, v in PACKETS['serverbound'].items()}
ITEM = {k.split(':')[1]: v['protocol_id'] for k, v in REG['minecraft:item']['entries'].items()}
ident = lambda reg, name: REG['minecraft:' + reg]['entries']['minecraft:' + name]['protocol_id']
# A statistic is (type, value): the value is a block, an item, an entity type or a custom stat.
VALUES = {'mined': 'block', 'crafted': 'item', 'used': 'item', 'broken': 'item', 'picked_up': 'item', 'dropped': 'item',
          'killed': 'entity_type', 'killed_by': 'entity_type', 'custom': 'custom_stat'}
key = lambda ty, name: (ident('stat_type', ty), ident(VALUES[ty], name))
PIG = ident('entity_type', 'pig')
javabot.setup(HOST, PORT, OUT, ITEM)

def string(d, j):
    n, j = rvi(d, j)
    return d[j:j+n].decode(), j + n

class Bot(javabot.Client):
    def __init__(self, name, out):
        self.stats, self.answers, self.scores = {}, [], {}
        super().__init__(name, out)

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == CB['award_stats']:
            n, j = rvi(data, 0); got = {}
            for _ in range(n):
                ty, j = rvi(data, j); v, j = rvi(data, j); c, j = rvi(data, j)
                got[(ty, v)] = c
            self.stats.update(got); self.answers.append(got)
        elif self.state == 'play' and pid == CB['set_score']:
            owner, j = string(data, 0); objective, j = string(data, j); value, j = rvi(data, j)
            self.scores[(owner, objective)] = value
        elif self.state == 'play' and pid == CB['add_entity']:
            eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
            self.events.append(('spawn', eid, ty))
        super().on_packet(pid, data)

    def request(self):
        """Ask for the statistics (the Statistics screen); returns what the answer held."""
        n = len(self.answers)
        self.send(SB['client_command'], vi(1))
        for _ in range(60):
            self.pump(0.05)
            if len(self.answers) > n: break
        return self.answers[-1] if len(self.answers) > n else None

    def get(self, ty, name):
        return self.stats.get(key(ty, name), 0)

def join():
    c = Bot(NAME, f'{OUT}/{NAME}{len(os.listdir(OUT)) if os.path.isdir(OUT) else 0}')
    for _ in range(100):
        c.pump(0.05)
        if c.pos and c.id: break
    c.pump(0.6)
    return c

a = join()
ok = True
def run(cmd, secs=0.3):
    a.send(SB['chat_command'], st(cmd)); a.pump(secs)
def wait(cond, secs):
    end = time.time() + secs
    while time.time() < end and not cond():
        a.pump(0.05)
    return cond()
def where(item):
    """The inventory screen slot holding an item, if any."""
    return next((i for i in range(9, 45) if a.slot(i, 0)[0] == ITEM[item]), None)
def changed(ty, name):
    """How much a statistic grew since `mark()`."""
    return a.get(ty, name) - before.get(key(ty, name), 0)
def mark():
    global before
    before = dict(a.stats)

BX, BZ = 60, 60
y = int(a.pos[1])
X, Z = BX + 0.5, BZ + 0.5
run('gamemode creative ' + NAME)
run('effect clear ' + NAME)
run('gamerule spawn_mobs false')
run('time set noon')
run(f'tp {NAME} {X} {y} {Z}', 0.6)
run(f'fill {BX - 6} {y} {BZ - 6} {BX + 6} {y + 6} {BZ + 6} air')
# What an earlier run left lying here would be picked up: gone first, then empty pockets.
run('kill @e[type=!player,distance=..40]', 0.8)
run('clear ' + NAME, 0.5)
for o in ('st_jump', 'st_mined'):
    run('scoreboard objectives remove ' + o, 0.1)
run('scoreboard objectives add st_jump minecraft.custom:minecraft.jump')
run('scoreboard objectives add st_mined minecraft.mined:minecraft.stone')
run('scoreboard objectives setdisplay sidebar st_jump')
run('scoreboard objectives setdisplay list st_mined')
run('gamemode survival ' + NAME, 0.5)

# Everything this player has is sent on the first request after joining.
first = a.request()
ok &= expect(first is not None and a.get('custom', 'play_time') > 0, f'the first request sends the statistics: {None if first is None else len(first)} entries, play_time {a.get("custom", "play_time")}')

# The four clocks tick together.
mark(); a.pump(2.0); a.request()
clocks = [changed('custom', n) for n in ('play_time', 'total_world_time', 'time_since_death', 'time_since_rest')]
ok &= expect(25 <= clocks[0] <= 60 and len(set(clocks)) == 1, f'play time, world time, time since death and since rest count ticks together: {clocks}')

mark(); a.sneak(True); a.pump(1.0); a.sneak(False); a.pump(0.3); a.request()
ok &= expect(10 <= changed('custom', 'sneak_time') <= 30, f'sneaking for a second counts as sneak time: {changed("custom", "sneak_time")}')

# Walking, then sprinting, by the centimetre.
mark()
for i in range(1, 17):
    a.move(X + 0.25 * i, y, Z); a.pump(0.05)
a.pump(0.2); a.request()
ok &= expect((changed('custom', 'walk_one_cm'), changed('custom', 'sprint_one_cm')) == (400, 0), f'four blocks walked: {changed("custom", "walk_one_cm")} cm, sprinted {changed("custom", "sprint_one_cm")}')
mark()
a.send(SB['player_command'], vi(a.id) + vi(1) + vi(0)); a.pump(0.1)
for i in range(1, 17):
    a.move(X + 4 - 0.25 * i, y, Z); a.pump(0.05)
a.send(SB['player_command'], vi(a.id) + vi(2) + vi(0)); a.pump(0.2); a.request()
ok &= expect((changed('custom', 'walk_one_cm'), changed('custom', 'sprint_one_cm')) == (0, 400), f'four blocks sprinted back: {changed("custom", "sprint_one_cm")} cm, walked {changed("custom", "walk_one_cm")}')

# A jump: off the ground, upwards. The objective on the sidebar follows.
mark()
for dy, ground in ((0.42, False), (0.75, False), (0.42, False), (0.0, True)):
    a.move(X, y + dy, Z, ground); a.pump(0.05)
a.pump(0.3); a.request()
ok &= expect((changed('custom', 'jump'), changed('custom', 'fall_one_cm')) == (1, 0), f'one jump, no fall: {changed("custom", "jump")}, {changed("custom", "fall_one_cm")}')
ok &= expect(a.scores.get((NAME, 'st_jump')) == 1, f'the jump objective on the sidebar counts it: {a.scores}')

# A fall of five blocks: counted when it ends, and it hurts (two hearts).
mark()
run(f'tp {NAME} {X} {y + 5} {Z}', 0.5)
for i in range(1, 11):
    a.move(X, y + 5 - 0.5 * i, Z, False); a.pump(0.05)
a.move(X, y, Z, True); a.pump(0.5); a.request()
fell = (changed('custom', 'fall_one_cm'), changed('custom', 'damage_taken'))
ok &= expect(fell == (500, 20), f'a five block fall: (cm fallen, damage taken in tenths) = {fell}')

# Mining with a tool: the block, the tool's use, and the drop picked up.
mark()
run(f'setblock {BX + 1} {y} {BZ} stone')
run(f'give {NAME} iron_pickaxe')
wait(lambda: a.slot(36, 0)[0] == ITEM['iron_pickaxe'], 2.0)
a.send(SB['player_action'], vi(0) + pos_long(BX + 1, y, BZ) + bytes([4]) + vi(201)); a.pump(0.8)
a.send(SB['player_action'], vi(3) + pos_long(BX + 1, y, BZ) + bytes([4]) + vi(202)); a.pump(0.5)
# The drop hops a little way off: step where the stone was to be sure of it, then back.
for i in (1, 2, 3, 4):
    a.move(X + 0.25 * i, y, Z); a.pump(0.05)
wait(lambda: where('cobblestone'), 3.0)
for i in (3, 2, 1, 0):
    a.move(X + 0.25 * i, y, Z); a.pump(0.05)
a.request()
mined = (changed('mined', 'stone'), changed('used', 'iron_pickaxe'), changed('picked_up', 'cobblestone'))
ok &= expect(mined == (1, 1, 1), f'a stone mined with a pickaxe: (mined stone, used pickaxe, picked up cobblestone) = {mined}')
ok &= expect(a.scores.get((NAME, 'st_mined')) == 1, f'the mined-stone objective counts it: {a.scores}')

# The pickaxe is thrown away with the drop key.
mark(); a.look(0.0, 0.0); a.pump(0.1); a.drop_one(); a.pump(0.5); a.request()
dropped = (changed('dropped', 'iron_pickaxe'), changed('custom', 'drop'))
ok &= expect(dropped == (1, 1), f'the pickaxe dropped: (dropped pickaxe, drops) = {dropped}')

# A placed block is a used item.
mark()
run(f'give {NAME} stone 2')
wait(lambda: a.slot(36, 0)[0] == ITEM['stone'], 2.0)
a.use_on(BX - 1, y - 1, BZ, 1); a.pump(0.5); a.request()
ok &= expect(changed('used', 'stone') == 1, f'a stone placed: used stone {changed("used", "stone")}')

# Planks crafted in the inventory's own grid: four from a log.
mark()
run(f'give {NAME} oak_log 1')
wait(lambda: where('oak_log'), 2.0)
a.click(where('oak_log') or 38); a.pump(0.2); a.click(1); a.pump(0.3); a.click(0); a.pump(0.3); a.click(44); a.pump(0.3)
a.request()
ok &= expect(changed('crafted', 'oak_planks') == 4, f'planks crafted from a log: {changed("crafted", "oak_planks")}')

# Opening a chest.
mark()
run(f'setblock {BX + 1} {y} {BZ + 1} chest')
n = len(a.opened())
a.use_on(BX + 1, y, BZ + 1, 1); a.pump(0.5)
shown = len(a.opened()) > n
a.close(); a.pump(0.2); a.request()
ok &= expect(shown and changed('custom', 'open_chest') == 1, f'a chest opened: screen {shown}, open_chest {changed("custom", "open_chest")}')

# Items put to use in other ways: thrown, clicked onto a block, poured out and filled.
def hold(item, n=1):
    run(f'item replace entity {NAME} weapon.mainhand with {item} {n}', 0.1)
    wait(lambda: a.slot(36, 0)[0] == ITEM[item], 2.0)
mark()
hold('snowball', 4); a.use_item(0.0, 0.0); a.pump(0.4)
hold('pig_spawn_egg'); a.use_on(BX - 2, y - 1, BZ + 2, 1); a.pump(0.4)
hold('flint_and_steel'); a.use_on(BX - 3, y - 1, BZ - 3, 1); a.pump(0.4)
hold('water_bucket')
yaw, pitch = a.look_at(BX + 2.5, y, BZ - 1.5); a.pump(0.1)
a.use_item(yaw, pitch); wait(lambda: a.slot(36, 0)[0] == ITEM['bucket'], 2.0)
a.use_item(yaw, pitch); wait(lambda: a.slot(36, 0)[0] == ITEM['water_bucket'], 2.0)
a.request()
used = tuple(changed('used', n) for n in ('snowball', 'pig_spawn_egg', 'flint_and_steel', 'water_bucket', 'bucket'))
ok &= expect(used == (1, 1, 1, 1, 1), f'a snowball thrown, a spawn egg and flint and steel used on blocks, water poured out and scooped up: {used}')
run('kill @e[type=pig,distance=..20]', 0.5)

# A kill: the kind of mob, the mob kills and the damage dealt (half a heart was all it had).
mark()
n = len(a.events)
run(f'summon pig {X} {y} {BZ - 1.5} {{NoAI:1b,Health:1f}}', 0.6)
pigs = [e[1] for e in a.events[n:] if e[0] == 'spawn' and e[2] == PIG]
if pigs:
    a.send(SB['attack'], vi(pigs[0])); a.pump(1.0)
a.request()
kill = (changed('killed', 'pig'), changed('custom', 'mob_kills'), changed('custom', 'damage_dealt'), changed('custom', 'player_kills'))
ok &= expect(kill == (1, 1, 10, 0), f'a pig killed with one punch: (killed pig, mob kills, damage dealt, player kills) = {kill}, pigs {pigs}')

# Death: counted, and the time since death and since the last rest start again.
mark()
a.health = 20.0
run('kill ' + NAME, 0.2)
wait(lambda: a.health <= 0, 3.0)
a.send(SB['client_command'], vi(0)); a.pump(1.5)
a.request()
died = (changed('custom', 'deaths'), a.get('custom', 'time_since_death'), a.get('custom', 'time_since_rest'))
ok &= expect(died[0] == 1 and 0 <= died[1] < 80 and 0 <= died[2] < 80, f'a death: (deaths, time since death, time since rest) = {died}')

# Leaving and joining again: saved, read back and sent whole on the first request.
walked, left, known = a.get('custom', 'walk_one_cm'), a.get('custom', 'leave_game'), len(a.stats)
run('gamemode creative ' + NAME)
a.sock.close(); time.sleep(1.5)
a = join()
again = a.request()
back = (a.get('custom', 'walk_one_cm') - walked, a.get('custom', 'leave_game') - left, a.get('mined', 'stone') > 0)
ok &= expect(again is not None and len(again) >= known and back == (0, 1, True), f'after joining again: {None if again is None else len(again)} of {known} entries, (walked more, leaves more, mined stone kept) = {back}')
for o in ('st_jump', 'st_mined'):
    run('scoreboard objectives remove ' + o, 0.1)
run(f'fill {BX - 6} {y} {BZ - 6} {BX + 6} {y + 6} {BZ + 6} air')
run('kill @e[type=item]')
print('RESULT', 'PASS' if ok else 'FAIL')
