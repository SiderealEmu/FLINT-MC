# Java test of worlds taller than vanilla's: a bot in a superflat world with the pack of
# tools/parity/world_packs.py's "tall" case (the overworld from -128 to 896, fl:deep from -512
# to 512, fl:layers from -2032 to 2032) looks at both ends of them. Prints what commands say and
# a checksum of chunks as they are sent, so that the output on Flint and on a vanilla server can
# be compared with `diff`; the chunks themselves are in <out-dir>.
#
#   python3 tools/tallworld_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import hashlib, os, struct, sys
sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), 'parity'))
import javabot
from vanilla_run import Rcon

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
rcon = Rcon(RPORT, sys.argv[5] if len(sys.argv) > 5 else 'parity')
javabot.setup(HOST, PORT, OUT, {})
NAME = 'Climber'

class Bot(javabot.Client):
    chunks = None
    def on_packet(self, pid, d):
        play = self.state == 'play'
        super().on_packet(pid, d)
        if play and pid == 47:
            self.chunks[struct.unpack('>ii', d[:8])] = d[8:]

def run(*cmds):
    for cmd in cmds: print('  >', cmd, '->', rcon.cmd(cmd))

def go(c, what, dim, at, *cmds):
    """Away, `cmds`, and there: the chunks that are sent then."""
    print('==', what)
    rcon.cmd(f'execute in the_nether run tp {NAME} 8.5 100 8.5'); c.pump(1.0)
    run(*cmds)
    c.chunks = {}
    run(f'execute in {dim} run tp {NAME} %g %g %g' % at)
    near = [(0, 0), (1, 0), (-1, -1)]
    for _ in range(100):
        c.pump(0.2)
        if all(p in c.chunks for p in near): break
    c.pump(1.0)
    print('   at', ' '.join('%.2f' % v for v in c.pos))
    for p in near:
        b = c.chunks.get(p, b'')
        open(f'{OUT}/{what.replace(" ", "_")}_{p[0]}_{p[1]}.bin', 'wb').write(b)
        print(f'   chunk {p}: {len(b)} bytes, {hashlib.sha1(b).hexdigest()[:16]}')

os.makedirs(OUT, exist_ok=True)
for cmd in ['gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule advance_time false', 'time set 6000', 'weather clear', f'op {NAME}']: rcon.cmd(cmd)
c = Bot(NAME, f'{OUT}/log'); c.chunks = {}
for _ in range(100):
    c.pump(0.05)
    if c.pos and c.id: break
rcon.cmd(f'gamemode creative {NAME}'); c.pump(1.5)

go(c, 'the overworld', 'overworld', (8.5, 400, 8.5))
go(c, 'its two ends', 'overworld', (8.5, 400, 8.5), 'execute in overworld run forceload add 0 0', 'setblock 8 895 8 glowstone', 'setblock 8 -127 8 glowstone', 'setblock 3 700 3 stone',
   'setblock 8 896 8 stone', 'setblock 8 -129 8 stone', 'fill 2 320 2 5 340 5 glass', 'fill 2 890 2 5 896 5 glass')
go(c, 'layers', 'fl:layers', (8.5, 1000, 8.5))
L = 'execute in fl:layers run '
go(c, 'layers changed', 'fl:layers', (8.5, 1000, 8.5), L + 'forceload add 0 0', L + 'setblock 8 2031 8 glowstone', L + 'setblock 8 -2032 8 glowstone', L + 'setblock 8 -2031 8 air', L + 'setblock 3 969 3 air',
   L + 'setblock 8 2032 8 stone', L + 'setblock 8 -2033 8 stone', L + 'fill 0 968 0 15 969 15 water', L + 'setblock 5 500 5 chest{Items:[{Slot:3b,id:"stone",count:5}]}', L + 'data get block 5 500 5 Items')
run(L + 'execute if block 8 2031 8 glowstone', L + 'execute if block 8 -2032 8 glowstone', L + 'execute if blocks 0 968 0 15 969 15 0 968 0 all',
    L + 'execute positioned 8 0 8 positioned over world_surface run setblock ~ ~ ~ gold_block', L + 'execute if block 8 2032 8 air', L + 'execute positioned 3 0 3 positioned over ocean_floor run setblock ~ ~ ~ gold_block', L + 'execute if block 3 969 3 gold_block', L + 'execute if block 3 968 3 gold_block',
    L + 'fillbiome 0 2000 0 15 2031 15 desert', L + 'execute if biome 4 2010 4 desert', L + 'execute if biome 4 1990 4 plains', L + 'execute if biome 4 5000 4 desert')
print('== the top and the bottom')
run(L + f'tp {NAME} 8.5 2032 8.5'); c.pump(1.0); print('   at', ' '.join('%.2f' % v for v in c.pos))
run(L + 'summon armor_stand 4.5 2040 4.5 {Tags:[a],NoGravity:1b}', L + 'summon armor_stand 4.5 -2090 4.5 {Tags:[b],NoGravity:1b}', L + 'summon armor_stand 4.5 -2110 4.5 {Tags:[c],NoGravity:1b}'); c.pump(1.5)
run('execute as @e[type=armor_stand] run data get entity @s Tags', 'kill @e[type=armor_stand]')
go(c, 'deep', 'fl:deep', (8.5, 511, 8.5), 'execute in fl:deep run seed', 'execute in fl:deep run forceload query')
rcon.cmd('execute in fl:layers run forceload remove all'); rcon.cmd('forceload remove all')
c.sock.close()
