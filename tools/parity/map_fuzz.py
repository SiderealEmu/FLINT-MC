#!/usr/bin/env python3
"""Maps on a vanilla server and on Flint: random land, two players who carry the same map, banners,
item frames and markers of its own; what the map shows each of them has to be the same.

  python3 tools/parity/map_fuzz.py VANILLA:RCON FLINT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [seed]

REPORTS is what `java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports` wrote. Both
worlds are flat with the same seed. The maps are written into both worlds' folders under fresh numbers.
CASES=4,7 plays only these seeds, SHOW=1 prints what is on the map. Round 0 lays out every block there is.
"""
import gzip
import json
import os
import random
import struct
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
import java_diff
from java_diff import rvl, text
from vanilla_run import Rcon

DATA_VERSION = 5141
OVER = '''grass_block sand stone water lava oak_leaves glass white_wool red_wool snow_block snow[layers=1] ice short_grass
dandelion torch rail oak_slab[waterlogged=true] oak_slab[type=top,waterlogged=true] oak_stairs[half=top,waterlogged=true] kelp seagrass
barrier light redstone_wire iron_bars white_carpet cobweb lily_pad scaffolding[waterlogged=true] bubble_column vine[up=true] tripwire
cave_air structure_void netherrack end_stone wheat[age=7] melon_stem oak_door flower_pot redstone_block gold_block glow_lichen[down=true]
tinted_glass honey_block powder_snow mangrove_roots[waterlogged=true] chest[waterlogged=true] sea_pickle bamboo sugar_cane azalea'''.split()
COLOURS = 'white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black'.split()
MARKS = '''player frame red_marker blue_marker target_x target_point player_off_map player_off_limits mansion monument banner_white
banner_red red_x village_desert village_plains jungle_temple swamp_hut trial_chambers'''.split()


def tag(v):
    """(kind, payload) of a value as saved NBT."""
    if isinstance(v, bool): return 1, bytes([v])
    if isinstance(v, int): return 3, struct.pack('>i', v)
    if isinstance(v, str): return 8, struct.pack('>H', len(v)) + v.encode()
    if isinstance(v, bytes): return 7, struct.pack('>i', len(v)) + v
    if isinstance(v, dict): return 10, b''.join(bytes([tag(x)[0]]) + struct.pack('>H', len(k)) + k.encode() + tag(x)[1] for k, x in v.items()) + b'\0'
    raise TypeError(v)


class Bot(java_diff.Bot):
    """Remembers the map as a client does."""
    def on_packet(self, pid, d):
        if self.state == 'play' and self.names.get(pid) == 'map_item_data':
            n, j = rvl(d, 0)
            m = self.__dict__.setdefault('maps', {}).setdefault(n, {'colours': bytearray(16384), 'marks': []})
            m['scale'], m['locked'] = d[j], d[j + 1]
            j += 2
            if d[j]:
                n, j = rvl(d, j + 1)
                m['marks'] = []
                for _ in range(n):
                    kind, j = rvl(d, j)
                    x, y, rot = struct.unpack('>bbB', d[j:j + 3])
                    name, j = text(d, j + 4) if d[j + 3] else ('', j + 4)
                    m['marks'].append((self.kinds['map_decoration_type'].get(kind, kind), x, y, rot, name))
            else: j += 1
            if d[j]:
                w, h, x0, y0 = d[j:j + 4]
                n, j = rvl(d, j + 4)
                for y in range(h): m['colours'][(y0 + y) * 128 + x0:(y0 + y) * 128 + x0 + w] = d[j + y * w:j + y * w + w]
            return
        super().on_packet(pid, d)


class Side:
    def __init__(self, ports, password, world):
        port, rcon = map(int, ports.split(':'))
        self.world = world
        self.cmd = Rcon(rcon, password).cmd
        for c in ('tick unfreeze', 'tick rate 20', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule respawn_radius 0', 'gamerule fire_spread_radius_around_player 0', 'time set 6000',
                  'gamerule advance_time false', 'gamerule block_drops false'): self.cmd(c)
        javabot.HOST, javabot.PORT = '127.0.0.1', port
        self.bots = [Bot(f'M{k}') for k in range(2)]
        for b in self.bots:
            b.sock.settimeout(0.002)
            self.pump(0.4)

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            for b in self.bots: b.pump(0.004)

    def ticks(self, n):
        """Lets exactly n ticks pass, so that both draw as many columns."""
        self.cmd(f'tick step {n}')
        self.pump(n / 20 + .25)

    def play(self, c):
        folder = f'{self.world}/data/minecraft/maps'
        os.makedirs(folder, exist_ok=True)
        with gzip.open(f'{folder}/{c["id"]}.dat', 'wb') as f:
            f.write(b'\x0a\0\0' + tag({'data': c['data'], 'DataVersion': DATA_VERSION})[1])
        for b in self.bots: b.maps = {}
        self.cmd('tick unfreeze')
        for s in c['go']: self.cmd(s)
        self.pump(2.5)
        self.cmd('kill @e[type=!player]')
        for s in c['build']:
            said = self.cmd(s)
            if '<--' in said or 'not loaded' in said or 'nknown' in said: print(s, '->', said[:200])
        self.pump(.3)
        self.cmd('tick freeze')
        self.pump(.2)
        for s in c['hold']: self.cmd(s)
        out = []
        for step in [[]] + c['later']:
            for s in step:
                if s[0] == 'click':
                    b = self.bots[s[1]]
                    b.use_on(*s[2:])
                else: self.cmd(s)
            self.pump(.15)
            # (Sixteen until all is drawn, ten more until a framed map is told to those who do not hold it.)
            self.ticks(28)
            # (In the Nether markers spin by the world's age, which is not the same on both.)
            spin = 'nether' in c['data']['dimension']
            out.append([(bytes(m['colours']), sorted([x[:3] + (0 if spin else x[3], x[4]) for x in m['marks']], key=str), m.get('scale'), m.get('locked')) for m in [b.maps.get(c['id'], {'colours': b'', 'marks': []}) for b in self.bots]])
        for k in range(2): self.cmd(f'clear M{k}')
        return out


def case(seed, blocks, first):
    r = random.Random(f'map {seed}')
    scale = 0 if seed == 0 else r.choice([0, 0, 0, 1, 1, 2, 3, 4])
    dim = 'overworld' if seed == 0 else r.choice(['overworld'] * 6 + ['the_nether', 'the_end'])
    size = 128 << scale
    # (Each round on land nobody used before.)
    gx = (30000 + (first + seed) * 2048) // size
    cx, cz = gx * size + size // 2 - 64, size // 2 - 64
    at = [cx + r.randint(-40, 40), cz + r.randint(-40, 40)] if seed else [cx, cz]
    edge = r.random()
    if seed and edge < .25: at[0] = cx + r.choice([-1, 1]) * (size // 2 + r.randint(-20, 30))
    elif seed and edge < .35: at[1] = cz + r.choice([-1, 1]) * size * r.randint(1, 4)
    n = first + seed
    data = {'dimension': f'minecraft:{dim}', 'xCenter': cx, 'zCenter': cz, 'colors': bytes(16384), 'trackingPosition': r.random() < .85, 'unlimitedTracking': r.random() < .3, 'locked': r.random() < .08 and seed > 0}
    # (A byte.)
    data['scale'] = Byte(scale)
    top = {'overworld': -60, 'the_nether': 90, 'the_end': 80}[dim]
    x0, z0 = at
    here = f'execute in minecraft:{dim} run '
    second = r.choice(['same', 'same', 'near', 'far', 'other world'])
    go = [f'gamemode spectator M{k}' for k in range(2)] + [here + f'tp M0 {x0} {top + 30} {z0} {r.randrange(360)} 0']
    if second == 'other world': go.append(f'execute in minecraft:{"the_nether" if dim != "the_nether" else "overworld"} run tp M1 {x0} 100 {z0} {r.randrange(360)} 0')
    else:
        d = {'same': 5, 'near': 60, 'far': 40 * size}[second]
        go.append(here + f'tp M1 {x0 + r.randint(-d, d)} {top + 30} {z0 + r.randint(-d, d)} {r.randrange(360)} 0')
    build = []
    if seed == 0:
        for i, b in enumerate(blocks):
            x, z = cx - 50 + i % 34 * 3, cz - 60 + i // 34 * 3
            build.append(f'fill {x} {top} {z} {x + 1} {top} {z + 1} {b} strict')
    else:
        for _ in range(110):
            w, h, d = r.choice([0, 1, 2, 5, 12]), r.choice([0, 0, 0, 1, 4, 9]), r.choice([0, 1, 2, 5, 12])
            x, y, z = x0 + r.randint(-60, 48), top + r.choice([0, 0, 1, 2, 5, 9, 14]), z0 + r.randint(-60, 48)
            build.append(here + f'fill {x} {y} {z} {x + w} {y + h} {z + d} {r.choice(OVER)} strict')
    banners = []
    for i in range(r.choice([0, 1, 2, 4]) if seed else 0):
        x, z = x0 + r.randint(-20, 20), z0 + r.randint(-20, 20)
        name = r.choice(['', '', '{CustomName:"Home"}', '{CustomName:{text:"Base",color:"red"}}'])
        build += [here + f'setblock {x} {top + 15} {z} stone', here + f'setblock {x} {top + 16} {z} {r.choice(COLOURS)}_banner[rotation={r.randrange(16)}]{name}']
        banners.append((x, top + 16, z))
    marks = {f'm{i}': f'{{type:"{r.choice(MARKS)}",x:{cx + r.randint(-size, size)}d,z:{cz + r.randint(-size // 2, size // 2)}d,rotation:{r.choice([0, 45, 90, 180, 200, 359, -30])}f}}' for i in range(r.choice([0, 0, 1, 3]) if seed else 0)}
    held = f'filled_map[map_id={n}{",map_decorations={" + ",".join(k + ":" + v for k, v in marks.items()) + "}" if marks else ""}]'
    hold = [f'item replace entity M0 {r.choice(["weapon.mainhand", "weapon.mainhand", "weapon.offhand"])} with {held}',
            f'item replace entity M1 {r.choice(["weapon.mainhand", "weapon.offhand", "hotbar.8", "inventory.3"])} with filled_map[map_id={n}]' if r.random() < .8 else 'time query gametime']
    if r.random() < .2: hold.append(f'item replace entity M{r.randrange(2)} armor.head with carved_pumpkin')
    if r.random() < .3 and seed:
        for i in range(r.choice([1, 2])):
            x, z = x0 + r.randint(-20, 20), z0 + r.randint(-20, 20)
            build.append(here + f'setblock {x} {top + 20} {z} stone')
            f = r.randrange(6)
            dx, dy, dz = [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)][f]
            hold.append(here + f'summon item_frame {x + dx} {top + 20 + dy} {z + dz} {{Facing:{f}b,Fixed:1b,Item:{{id:"filled_map",components:{{map_id:{n}}}}}}}')
    later = []
    for _ in range(3 if seed else 0):
        rest = []
        for _ in range(r.choice([1, 2, 3])):
            s = []
            what = r.choice(['fill', 'fill', 'move', 'move1', 'banner', 'gone', 'pumpkin', 'drop', 'frames', 'hand'])
            if what == 'fill': s.append(here + f'fill {x0 + r.randint(-30, 0)} {top + 3} {z0 + r.randint(-30, 0)} {x0 + r.randint(1, 30)} {top + 3} {z0 + r.randint(1, 30)} {r.choice(OVER)} strict')
            if what in ('move', 'move1'): s.append(f'execute as M{int(what == "move1")} at @s run tp @s ~{r.randint(-20, 20)} ~ ~{r.randint(-20, 20)} {r.randrange(360)} 0')
            if what == 'banner' and banners:
                b = r.choice(banners)
                s += [here + f'tp M0 {b[0] + .5} {b[1]} {b[2] + 2.5} 180 20', 'gamemode creative M0', ('click', 0, *b), 'gamemode spectator M0']
            if what == 'gone' and banners: s.append(here + 'setblock {} {} {} {}'.format(*r.choice(banners), r.choice(['air', 'red_banner', 'stone'])))
            if what == 'pumpkin': s.append(f'item replace entity M{r.randrange(2)} armor.head with {r.choice(["carved_pumpkin", "air"])}')
            if what == 'drop': s.append(f'clear M{r.randrange(2)} filled_map')
            if what == 'hand': s.append(f'item replace entity M{r.randrange(2)} weapon.mainhand with {held}')
            if what == 'frames': s.append('kill @e[type=item_frame]')
            # (Players draw on while the game is frozen, and how many ticks lie between two commands is chance: whoever
            # goes somewhere has seen everything there was to see before, and whoever loses the map does so before the land changes.)
            if what in ('move', 'move1', 'banner', 'frames'): later.append(s)
            else: rest += s
        later.append(sorted(rest, key=lambda x: not x[0:5] == 'clear'))
    later = [s for s in later if s]
    return {'id': n, 'data': data, 'go': go, 'build': build, 'hold': hold, 'later': later, 'about': f'{dim}, scale {scale}, centre {cx} {cz}, M0 at {at}, M1 {second}'}


class Byte(int):
    pass


whole = tag


def tag(v):
    return (1, struct.pack('>b', v)) if isinstance(v, Byte) else whole(v)


def main():
    vanilla, flint, password, reports, vworld, fworld, *rest = sys.argv[1:]
    rounds, start = int(rest[0]) if rest else 8, int(rest[1]) if len(rest) > 1 else 0
    packets = json.load(open(f'{reports}/packets.json'))['play']
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    blocks = [b.removeprefix('minecraft:') for b in json.load(open(f'{reports}/blocks.json'))]
    # (Numbers no round before this one used, by the clock.)
    first = int(time.time()) // 7 % 10000
    pool = ThreadPoolExecutor(2)
    sides = [Side(vanilla, password, vworld), Side(flint, password, fworld)]
    bad = 0
    seeds = [int(c) for c in os.environ.get('CASES', '').split(',') if c] or range(start, start + rounds)
    try:
        for seed in seeds:
            c = case(seed, blocks, first)
            a, b = pool.map(lambda s: s.play(c), sides)
            said = []
            for step, (v, f) in enumerate(zip(a, b)):
                for k in range(2):
                    dots = [i for i in range(16384) if v[k][0][i:i + 1] != f[k][0][i:i + 1]]
                    if dots:
                        i = dots[0]
                        size = 1 << c['data']['scale']
                        where = [f'({c["data"]["xCenter"] + (j % 128 - 64) * size} {c["data"]["zCenter"] + (j // 128 - 64) * size}): {v[k][0][j:j + 1].hex()} not {f[k][0][j:j + 1].hex()}' for j in dots[:6]]
                        said.append(f'  step {step} M{k}: {len(dots)} dots differ, {where}')
                    if v[k][1:] != f[k][1:]: said.append(f'  step {step} M{k}: vanilla {v[k][1:]}\n             flint   {f[k][1:]}')
                    if 'SHOW' in os.environ: print(f'  {step} M{k}', sum(map(bool, v[k][0])), 'dots drawn', v[k][1:])
            if said:
                bad += 1
                print(f'{seed}: {c["about"]}, map {c["id"]} {({k: int(x) for k, x in c["data"].items() if isinstance(x, bool)})}\n   {c["hold"]}\n   {c["later"]}')
                print(*said[:8], sep='\n')
    finally:
        for s in sides: s.cmd('tick unfreeze')
    print(f'{len(list(seeds))} rounds, {bad} differ')


if __name__ == '__main__':
    main()
