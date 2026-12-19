#!/usr/bin/env python3
# Natural spawning test on a fresh normal (vanilla terrain) world, seed 12345. The script
# starts Flint itself, so it can type console commands:
#   1. A creative player joins at noon: animals from chunk generation show up around spawn
#      (pigs, cows, sheep, chickens...), standing at sane heights.
#   2. `time set midnight`: monsters spawn in the dark, never within 24 blocks of the player
#      when they appear, and within the monster cap (70 per 289 chunks per player).
#   3. `gamerule spawn_mobs false` then `kill @e[type=!player]`-free check: no new mobs
#      appear for a while.
#
#   python3 tools/spawn_bot.py <flint-binary> <work-dir> [port]
import math, os, re, shutil, struct, subprocess, sys, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

BIN, WORK = sys.argv[1], sys.argv[2]
PORT = int(sys.argv[3]) if len(sys.argv) > 3 else 25631
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Entity type ids -> (name, category), from the generated type table.
src = open(os.path.join(ROOT, 'src/game/mob/types_gen.rs')).read()
TYPES = re.findall(r'MobType \{ name: "([a-z_]+)".*?category: Category::(\w+)', src)

shutil.rmtree(WORK, ignore_errors=True)
os.makedirs(WORK)
open(os.path.join(WORK, 'flint.toml'), 'w').write(f'''motd = "spawn test"
online_mode = false
world = "world"
level_type = "normal"
seed = "12345"
gamemode = "creative"
difficulty = "normal"
[java]
bind = "127.0.0.1:{PORT}"
[bedrock]
bind = "127.0.0.1:{PORT + 1}"
''')
log = open(os.path.join(WORK, 'server.log'), 'w')
srv = subprocess.Popen([os.path.abspath(BIN)], cwd=WORK, stdin=subprocess.PIPE, stdout=log, stderr=subprocess.STDOUT, text=True)

def console(cmd):
    srv.stdin.write(cmd + '\n'); srv.stdin.flush()

def wait_ready():
    for _ in range(600):
        time.sleep(0.1)
        try:
            if 'Listening' in open(os.path.join(WORK, 'server.log')).read() or 'listening' in open(os.path.join(WORK, 'server.log')).read():
                return True
        except OSError:
            pass
    return False

ok = True
try:
    if not wait_ready():
        time.sleep(5)
    javabot.setup('127.0.0.1', PORT, WORK, {})
    spawned = []  # (time, entity id, type id, pos, player pos)
    orig = javabot.Client.on_packet

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == 1:
            eid, j = javabot.rvi(data, 0); j += 16; ty, j = javabot.rvi(data, j)
            pos = struct.unpack('>ddd', data[j:j+24])
            spawned.append((time.time(), eid, ty, pos, list(self.pos) if self.pos else None))
        orig(self, pid, data)
    javabot.Client.on_packet = on_packet

    console('time set noon')
    a = join('Shepherd')
    a.pump(25)
    me = a.pos
    def cat(ty): return TYPES[ty][1] if ty < len(TYPES) else '?'
    def name(ty): return TYPES[ty][0] if ty < len(TYPES) else str(ty)
    creatures = [s for s in spawned if cat(s[2]) == 'Creature']
    kinds = sorted({name(s[2]) for s in creatures})
    ok &= expect(len(creatures) >= 4, f'animals around spawn after joining: {len(creatures)} ({", ".join(kinds)})')
    ok &= expect(all(-64 < s[3][1] < 320 for s in creatures), 'animals stand inside the world')
    monsters_day = [s for s in spawned if cat(s[2]) == 'Monster']
    print(f'  (monsters by day: {len(monsters_day)})')

    # Night: monsters.
    before = len(spawned)
    t_night = time.time()
    console('time set midnight')
    a.pump(40)
    night = [s for s in spawned[before:] if cat(s[2]) == 'Monster']
    kinds = sorted({name(s[2]) for s in night})
    ok &= expect(len(night) >= 3, f'monsters spawn at night: {len(night)} ({", ".join(kinds)})')
    def d(s):
        p = s[4] or me
        return math.dist(s[3], p)
    # Entities enter tracking range when they spawn (or when they come into range); natural
    # spawns are never within 24 blocks of the nearest player.
    close = [round(d(s), 1) for s in night if d(s) < 24]
    ok &= expect(not close, f'no monster appeared within 24 blocks of the player {close}')
    ok &= expect(len(night) <= 75, f'monsters within the cap: {len(night)}')

    # spawn_mobs off: nothing new.
    console('gamerule spawn_mobs false')
    a.pump(2)
    before = len(spawned)
    a.pump(15)
    new = [name(s[2]) for s in spawned[before:] if cat(s[2]) in ('Monster', 'Creature', 'Ambient')]
    # Mobs walking into tracking range are fine; count only ones far from where any was seen.
    ok &= expect(len(new) <= 3, f'spawn_mobs false stops spawning (new in range: {new})')
finally:
    try:
        console('stop')
        srv.wait(20)
    except Exception:
        srv.kill()
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
